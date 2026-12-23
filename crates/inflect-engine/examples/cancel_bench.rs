//! Times a dictation that starts right after a long recording was cancelled, against the same
//! dictation started from idle.
//!
//! A cancelled recording is kept: its words are worked out in the background and saved to
//! History. This bench checks that the work costs the next dictation nothing. Each trial records
//! `--long` (padded to 30 s), cancels it, waits `--gaps` milliseconds, then dictates `--short`
//! and releases at its end. It reports key-down to the first sample, key-down to the first
//! preview, and release to insert, and checks that every cancelled recording is saved with the
//! model's name and some words. It also reports when a pass on the cancelled recording that was
//! running at key-down gave the recognizer back.
//!
//! The speech helper, model store and stores are the real ones. Audio is replayed from the WAV
//! files at real-time pace. The text goes to an injector that only records when it was called,
//! so the clipboard is never touched, and the focused field is a plain one whatever is on screen.
//!
//! Usage: `INFLECT_HOME=<scratch folder> cancel_bench --model <id> --long <wav> --short <wav>
//! [--vocab] [--gaps 0,200,2000] [--repeats N] [--log]`. `--log` writes the engine log into
//! `INFLECT_HOME`.

use inflect_audio::read_wav_16k_mono;
use inflect_core::{
    AppContext, AudioLevel, AudioSource, DataPaths, DeliveryOutcome, DownloadProgress,
    EngineObserver, EngineStatus, FrontApp, HistoryEntry, HistoryStatus, HotkeyBinding,
    HotkeyEvent, HotkeyEventKind, HotkeyListener, InflectError, ModelCapabilities, ModelId,
    PasteBehavior, Result, SAMPLE_RATE, SttEngine, SttInterrupt, SttOptions, SttStream,
    TextInjector, Transcript, VocabEntry, VocabId, VocabSource,
};
use inflect_engine::{Engine, EngineAdapters, LogMode};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Callback = Box<dyn Fn(HotkeyEvent) + Send + Sync>;

const LONG_RECORDING_SECS: f64 = 30.0;
const SHORT_TAIL_SECS: f64 = 0.5;
const WAIT_FOR_TEXT: Duration = Duration::from_secs(60);
const WAIT_FOR_SAVE: Duration = Duration::from_secs(180);

#[derive(Default)]
struct Marks {
    pressed: Option<Instant>,
    first_sample: Option<Instant>,
    first_preview: Option<Instant>,
    released: Option<Instant>,
    inserted: Option<Instant>,
    inserted_text: String,
    /// When a pass running at key-down returned.
    recognizer_back: Option<Instant>,
    cancelled_saved: Vec<(Instant, HistoryEntry)>,
    errors: Vec<String>,
}

#[derive(Default)]
struct Shared {
    marks: Mutex<Marks>,
    changed: Condvar,
}

impl Shared {
    fn wait_until(&self, timeout: Duration, done: impl Fn(&Marks) -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        let mut marks = self.marks.lock().unwrap();
        while !done(&marks) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            marks = self.changed.wait_timeout(marks, left).unwrap().0;
        }
        true
    }

    fn update(&self, change: impl FnOnce(&mut Marks)) {
        change(&mut self.marks.lock().unwrap());
        self.changed.notify_all();
    }
}

/// The real recognizer, noting when a pass that was running at key-down returned.
struct TimedStt {
    inner: Box<dyn SttEngine>,
    shared: Arc<Shared>,
}

impl SttEngine for TimedStt {
    fn load(&mut self, model_path: &Path) -> Result<()> {
        self.inner.load(model_path)
    }
    fn unload(&mut self) {
        self.inner.unload();
    }
    fn is_loaded(&self) -> bool {
        self.inner.is_loaded()
    }
    fn capabilities(&self) -> ModelCapabilities {
        self.inner.capabilities()
    }
    fn transcribe(&mut self, audio: &[f32], opts: &SttOptions) -> Result<Transcript> {
        self.inner.transcribe(audio, opts)
    }
    fn start_stream(&mut self, opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        self.inner.start_stream(opts)
    }
    fn warm_up(&mut self, model_path: &Path) -> Result<()> {
        self.inner.warm_up(model_path)
    }
    fn worker_pid(&self) -> Option<u32> {
        self.inner.worker_pid()
    }
    fn interrupter(&self) -> Option<Arc<dyn SttInterrupt>> {
        self.inner.interrupter()
    }
    fn transcribe_unless_interrupted(
        &mut self,
        audio: &[f32],
        opts: &SttOptions,
        turn: u64,
    ) -> Result<Option<Transcript>> {
        let started = Instant::now();
        let heard = self.inner.transcribe_unless_interrupted(audio, opts, turn);
        let ended = Instant::now();
        self.shared.update(|m| {
            if m.pressed.is_some_and(|p| started < p && p < ended) {
                m.recognizer_back = Some(ended);
            }
        });
        heard
    }
}

/// Replays the current clip at real-time pace from `start`.
struct ReplayAudio {
    shared: Arc<Shared>,
    clip: Arc<Mutex<Arc<[f32]>>>,
    playing: Option<(Instant, Arc<[f32]>)>,
    cursor: usize,
}

impl ReplayAudio {
    fn due(&self) -> usize {
        self.playing.as_ref().map_or(0, |(started, samples)| {
            let elapsed = started.elapsed().as_secs_f64() * f64::from(SAMPLE_RATE);
            (elapsed as usize).min(samples.len())
        })
    }
}

impl AudioSource for ReplayAudio {
    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        let clip = self.clip.lock().unwrap().clone();
        self.playing = Some((Instant::now(), clip));
        self.cursor = 0;
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        let due = self.due();
        let Some((_, samples)) = &self.playing else {
            return Ok(0);
        };
        if due <= self.cursor {
            return Ok(0);
        }
        out.extend_from_slice(&samples[self.cursor..due]);
        let n = due - self.cursor;
        if self.cursor == 0 {
            let now = Instant::now();
            self.shared.update(|m| {
                m.first_sample.get_or_insert(now);
            });
        }
        self.cursor = due;
        Ok(n)
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        let due = self.due();
        let rest = match &self.playing {
            Some((_, samples)) if due > self.cursor => samples[self.cursor..due].to_vec(),
            _ => Vec::new(),
        };
        self.playing = None;
        self.cursor = 0;
        Ok(rest)
    }

    fn level(&self) -> AudioLevel {
        AudioLevel::default()
    }

    fn requires_microphone_permission(&self) -> bool {
        false
    }
}

struct BenchHotkey {
    slot: Arc<Mutex<Option<Callback>>>,
}

impl HotkeyListener for BenchHotkey {
    fn start(&mut self, _binding: &HotkeyBinding, callback: Callback) -> Result<()> {
        *self.slot.lock().unwrap() = Some(callback);
        Ok(())
    }

    fn update_binding(&mut self, _binding: &HotkeyBinding) -> Result<()> {
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        *self.slot.lock().unwrap() = None;
        Ok(())
    }
}

/// Records when the text would have been pasted. Touches no clipboard.
struct RecordingInjector {
    shared: Arc<Shared>,
}

impl TextInjector for RecordingInjector {
    fn deliver(&self, text: &str, _behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        let now = Instant::now();
        self.shared.update(|m| {
            m.inserted = Some(now);
            m.inserted_text = text.to_owned();
        });
        Ok(DeliveryOutcome::Pasted)
    }
}

/// A plain text field in a notes app, whatever is on screen.
struct PlainField;

impl FrontApp for PlainField {
    fn current(&self) -> Result<Option<AppContext>> {
        Ok(Some(AppContext {
            bundle_id: Some("com.apple.Notes".to_owned()),
            app_name: "Notes".to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        }))
    }
}

struct BenchObserver {
    shared: Arc<Shared>,
}

impl EngineObserver for BenchObserver {
    fn on_status_changed(&self, _status: EngineStatus) {}
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, text: String) {
        if text.trim().is_empty() {
            return;
        }
        let now = Instant::now();
        self.shared.update(|m| {
            if m.pressed.is_some() {
                m.first_preview.get_or_insert(now);
            }
        });
    }
    fn on_dictation_finished(&self, _entry: HistoryEntry) {}
    fn on_dictation_saved(&self, entry: HistoryEntry) {
        if entry.status == HistoryStatus::Cancelled {
            let now = Instant::now();
            self.shared.update(|m| m.cancelled_saved.push((now, entry)));
        }
    }
    fn on_download_progress(&self, _progress: DownloadProgress) {}
    fn on_error(&self, error: InflectError) {
        let text = error.to_string();
        self.shared.update(|m| m.errors.push(text));
    }
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn padded(path: &Path, secs: f64) -> Result<Arc<[f32]>> {
    let mut samples = read_wav_16k_mono(path)?;
    let want = (secs * f64::from(SAMPLE_RATE)) as usize;
    if samples.len() < want {
        samples.resize(want, 0.0);
    }
    Ok(Arc::from(samples))
}

fn secs_of(samples: &[f32]) -> Duration {
    Duration::from_secs_f64(samples.len() as f64 / f64::from(SAMPLE_RATE))
}

fn ms(from: Option<Instant>, to: Option<Instant>) -> Option<f64> {
    Some(to?.checked_duration_since(from?)?.as_secs_f64() * 1e3)
}

struct Row {
    label: String,
    first_sample: Vec<f64>,
    first_preview: Vec<f64>,
    release_to_insert: Vec<f64>,
    recognizer_back: Vec<f64>,
    missing_preview: usize,
}

impl Row {
    fn new(label: String) -> Self {
        Self {
            label,
            first_sample: Vec::new(),
            first_preview: Vec::new(),
            release_to_insert: Vec::new(),
            recognizer_back: Vec::new(),
            missing_preview: 0,
        }
    }
}

fn median(values: &[f64]) -> String {
    if values.is_empty() {
        return "none".to_owned();
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    format!("{:.0}", sorted[sorted.len() / 2])
}

fn worst(values: &[f64]) -> String {
    values
        .iter()
        .copied()
        .reduce(f64::max)
        .map_or_else(|| "none".to_owned(), |v| format!("{v:.0}"))
}

struct Bench {
    engine: Engine,
    shared: Arc<Shared>,
    clip: Arc<Mutex<Arc<[f32]>>>,
    slot: Arc<Mutex<Option<Callback>>>,
}

impl Bench {
    fn send(&self, kind: HotkeyEventKind) {
        let guard = self.slot.lock().unwrap();
        let callback = guard.as_ref().expect("hotkey listener started");
        callback(HotkeyEvent {
            kind,
            at_ms: epoch_ms(),
        });
    }

    fn play(&self, clip: &Arc<[f32]>) {
        *self.clip.lock().unwrap() = clip.clone();
    }

    /// One dictation of `clip`, released at its end. Returns false if no text arrived.
    fn dictate(&self, clip: &Arc<[f32]>, row: Option<&mut Row>) -> bool {
        self.play(clip);
        self.shared.update(|m| {
            m.pressed = Some(Instant::now());
            m.first_sample = None;
            m.first_preview = None;
            m.released = None;
            m.inserted = None;
            m.inserted_text.clear();
            m.recognizer_back = None;
        });
        self.send(HotkeyEventKind::Down);
        thread::sleep(secs_of(clip));
        self.shared.update(|m| m.released = Some(Instant::now()));
        self.send(HotkeyEventKind::Up);
        if !self
            .shared
            .wait_until(WAIT_FOR_TEXT, |m| m.inserted.is_some())
        {
            eprintln!("cancel_bench: no text within {WAIT_FOR_TEXT:?}");
            return false;
        }
        // Previews may still be on their way through the observer thread when the text lands.
        thread::sleep(Duration::from_millis(50));
        let marks = self.shared.marks.lock().unwrap();
        if let Some(row) = row {
            let show = |v: Option<f64>| v.map_or_else(|| "none".to_owned(), |v| format!("{v:.0}"));
            let back = ms(marks.pressed, marks.recognizer_back);
            println!(
                "trial | {} | first sample {} | first preview {} | release to insert {} | recognizer back {}",
                row.label,
                show(ms(marks.pressed, marks.first_sample)),
                show(ms(marks.pressed, marks.first_preview)),
                show(ms(marks.released, marks.inserted)),
                show(back),
            );
            row.recognizer_back.extend(back);
            row.first_sample
                .extend(ms(marks.pressed, marks.first_sample));
            match ms(marks.pressed, marks.first_preview) {
                Some(v) => row.first_preview.push(v),
                None => row.missing_preview += 1,
            }
            row.release_to_insert
                .extend(ms(marks.released, marks.inserted));
        }
        !marks.inserted_text.trim().is_empty()
    }

    fn record_and_cancel(&self, clip: &Arc<[f32]>) {
        self.play(clip);
        self.shared.update(|m| m.pressed = None);
        self.send(HotkeyEventKind::Down);
        thread::sleep(secs_of(clip));
        self.send(HotkeyEventKind::Cancel);
    }
}

fn main() -> Result<()> {
    let mut model = None;
    let mut long = None;
    let mut short = None;
    let mut vocab = false;
    let mut log = LogMode::Disabled;
    let mut gaps = vec![0u64, 200, 2_000];
    let mut repeats = 3usize;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => model = args.next().map(ModelId::new),
            "--long" => long = args.next().map(PathBuf::from),
            "--short" => short = args.next().map(PathBuf::from),
            "--vocab" => vocab = true,
            "--log" => log = LogMode::File,
            "--gaps" => {
                gaps = args
                    .next()
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|v| v.parse().ok())
                    .collect();
            }
            "--repeats" => repeats = args.next().and_then(|v| v.parse().ok()).unwrap_or(repeats),
            other => return Err(InflectError::Io(format!("unknown argument: {other}"))),
        }
    }
    let (Some(model), Some(long), Some(short)) = (model, long, short) else {
        return Err(InflectError::Io(
            "pass --model <id> --long <wav> --short <wav>".to_owned(),
        ));
    };
    // The bench saves settings, vocabulary and History. Never into the user's own folder.
    if env::var_os("INFLECT_HOME").is_none_or(|home| home.is_empty()) {
        return Err(InflectError::Io(
            "set INFLECT_HOME to a scratch folder; this bench writes settings and History"
                .to_owned(),
        ));
    }

    let long = padded(&long, LONG_RECORDING_SECS)?;
    let short_secs = read_wav_16k_mono(&short)?.len() as f64 / f64::from(SAMPLE_RATE);
    let short = padded(&short, short_secs + SHORT_TAIL_SECS)?;

    let paths = DataPaths::resolve()?;
    let shared = Arc::new(Shared::default());
    let clip: Arc<Mutex<Arc<[f32]>>> = Arc::new(Mutex::new(short.clone()));
    let slot: Arc<Mutex<Option<Callback>>> = Arc::new(Mutex::new(None));
    let mut adapters = EngineAdapters::default_for_paths(&paths);
    adapters.stt = Box::new(TimedStt {
        inner: adapters.stt,
        shared: shared.clone(),
    });
    adapters.audio = Box::new(ReplayAudio {
        shared: shared.clone(),
        clip: clip.clone(),
        playing: None,
        cursor: 0,
    });
    adapters.hotkey = Box::new(BenchHotkey { slot: slot.clone() });
    adapters.injector = Box::new(RecordingInjector {
        shared: shared.clone(),
    });
    adapters.front_app = Box::new(PlainField);
    let engine = Engine::with_adapters_and_log_mode(paths, adapters, log)?;

    let mut settings = engine.settings();
    settings.warm.unload_after_idle_secs = None;
    settings.speech_model = Some(model.clone());
    engine.update_settings(settings)?;
    if vocab {
        for (term, heard) in [("Onset", "on set"), ("NoteSector", "note sector")] {
            engine.create_vocab(VocabEntry {
                id: VocabId::new(term.to_lowercase()),
                term: term.to_owned(),
                heard_as: vec![heard.to_owned()],
                source: VocabSource::Manual,
                enabled: true,
                hits: 0,
                in_names: Vec::new(),
            })?;
        }
    }
    engine.set_observer(Some(Arc::new(BenchObserver {
        shared: shared.clone(),
    })));
    engine.start()?;
    let bench = Bench {
        engine,
        shared,
        clip,
        slot,
    };

    // Two unmeasured dictations load the model and warm its first passes.
    for _ in 0..2 {
        if !bench.dictate(&bench_clip(&bench), None) {
            return Err(InflectError::Stt(
                "warm-up dictation gave no text".to_owned(),
            ));
        }
    }

    let mut rows = vec![Row::new("from idle".to_owned())];
    for _ in 0..repeats {
        let row = &mut rows[0];
        bench.dictate(&short, Some(row));
    }

    let mut cancelled = 0usize;
    let mut text_ok = true;
    let mut cancel_to_saved = Vec::new();
    for gap in &gaps {
        let mut row = Row::new(format!("{gap} ms after a cancelled 30 s"));
        for _ in 0..repeats {
            bench.record_and_cancel(&long);
            let cancelled_at = Instant::now();
            cancelled += 1;
            thread::sleep(Duration::from_millis(*gap));
            text_ok &= bench.dictate(&short, Some(&mut row));
            // Each trial starts from the same state: the cancelled recording saved, nothing queued.
            let expected = cancelled;
            if !bench
                .shared
                .wait_until(WAIT_FOR_SAVE, |m| m.cancelled_saved.len() >= expected)
            {
                eprintln!(
                    "cancel_bench: the cancelled recording was not saved within {WAIT_FOR_SAVE:?}"
                );
                break;
            }
            let saved_at = bench.shared.marks.lock().unwrap().cancelled_saved[expected - 1].0;
            cancel_to_saved.push(saved_at.duration_since(cancelled_at).as_secs_f64() * 1e3);
        }
        rows.push(row);
    }

    let marks = bench.shared.marks.lock().unwrap();
    let named = marks
        .cancelled_saved
        .iter()
        .filter(|(_, e)| e.model == model)
        .count();
    let heard = marks
        .cancelled_saved
        .iter()
        .filter(|(_, e)| e.raw_text.split_whitespace().count() >= 20)
        .count();
    println!(
        "model={model} vocab={vocab} repeats={repeats} load={}",
        load_average()
    );
    println!(
        "| start | key-down to first sample ms (median / worst) | key-down to first preview ms (median / worst) | release to insert ms (median / worst) | cancelled pass gave the recognizer back after key-down ms (median / worst, of trials it was running) |"
    );
    println!("| --- | ---: | ---: | ---: | ---: |");
    for row in &rows {
        let missing = if row.missing_preview > 0 {
            format!(" ({} without a preview)", row.missing_preview)
        } else {
            String::new()
        };
        println!(
            "| {} | {} / {} | {} / {}{missing} | {} / {} | {} / {} ({} of {}) |",
            row.label,
            median(&row.first_sample),
            worst(&row.first_sample),
            median(&row.first_preview),
            worst(&row.first_preview),
            median(&row.release_to_insert),
            worst(&row.release_to_insert),
            median(&row.recognizer_back),
            worst(&row.recognizer_back),
            row.recognizer_back.len(),
            row.release_to_insert.len(),
        );
    }
    println!(
        "cancelled={cancelled} saved={} naming_the_model={named} with_20_words_or_more={heard} new_text_ok={text_ok} cancel_to_saved_ms median={} worst={}",
        marks.cancelled_saved.len(),
        median(&cancel_to_saved),
        worst(&cancel_to_saved),
    );
    if let Some((_, entry)) = marks.cancelled_saved.last() {
        println!("last cancelled entry: {:?}", entry.raw_text);
    }
    for error in &marks.errors {
        println!("observer error: {error}");
    }
    drop(marks);
    let quit = Instant::now();
    bench.engine.set_observer(None);
    bench.engine.shutdown()?;
    println!("shutdown_ms={:.0}", quit.elapsed().as_secs_f64() * 1e3);
    Ok(())
}

fn bench_clip(bench: &Bench) -> Arc<[f32]> {
    bench.clip.lock().unwrap().clone()
}

fn load_average() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default()
}
