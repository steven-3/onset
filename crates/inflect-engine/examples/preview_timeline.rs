//! Plays WAV files through the real dictation path and prints, as JSON lines, when each live
//! preview reached the engine observer, the delivered text, the session timings and the CPU time
//! the dictation cost. `scripts/preview/timeline.py` drives it and turns the output into metrics.
//!
//! ```text
//! preview_timeline run --mode clean [--live-words] [--model ID] [--vocab TERM] [--warmup N]
//!                      [--repeats N] WAV...
//! preview_timeline words MODEL_PATH WAV...
//! ```
//!
//! `run` reads `INFLECT_HOME`, `INFLECT_MODELS_DIR` and `INFLECT_STT_WORKER` like the app does.
//! It never touches a clipboard: delivery is a no-op that reports a clipboard copy. Its observer
//! shows live words, as the Mac app's does, so `--live-words` turns previews on.

use inflect_core::{
    AudioLevel, DataPaths, DeliveryOutcome, DownloadProgress, EngineObserver, EngineStatus,
    HistoryEntry, InflectError, ModeId, ModelId, PasteBehavior, RecordingTrigger, Result,
    SttEngine, SttOptions, TextInjector, VocabEntry, VocabId, VocabSource,
};
use inflect_engine::{Engine, EngineAdapters};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

struct NoDelivery;

impl TextInjector for NoDelivery {
    fn deliver(&self, _text: &str, _behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        Ok(DeliveryOutcome::CopiedToClipboard)
    }
}

enum Done {
    Finished(Box<HistoryEntry>),
    /// The engine is ready again. Without an entry soon after, nobody spoke.
    Ready,
    Error(InflectError),
}

struct Recorder {
    started: Instant,
    partials: Mutex<Vec<(f64, String)>>,
    recorded: AtomicBool,
    done: Mutex<Option<mpsc::Sender<Done>>>,
}

impl Recorder {
    fn ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    fn finish(&self, done: Done) {
        if let Some(tx) = self.done.lock().unwrap().take() {
            let _ = tx.send(done);
        }
    }
}

impl EngineObserver for Recorder {
    fn on_status_changed(&self, status: EngineStatus) {
        match status {
            EngineStatus::Recording { .. } => self.recorded.store(true, Ordering::SeqCst),
            EngineStatus::Ready if self.recorded.load(Ordering::SeqCst) => {
                if let Some(tx) = self.done.lock().unwrap().as_ref() {
                    let _ = tx.send(Done::Ready);
                }
            }
            _ => {}
        }
    }
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, text: String) {
        let at = self.ms();
        self.partials.lock().unwrap().push((at, text));
    }
    fn shows_live_text(&self) -> bool {
        true
    }
    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.finish(Done::Finished(Box::new(entry)));
    }
    fn on_download_progress(&self, _progress: DownloadProgress) {}
    fn on_error(&self, error: InflectError) {
        self.finish(Done::Error(error));
    }
}

#[derive(Default, Clone, Copy)]
struct Usage {
    cpu_s: f64,
    peak_footprint: u64,
}

#[cfg(target_os = "macos")]
// `libc` marks the Mach timebase as deprecated in favour of `mach2`, which this crate does not use.
#[allow(deprecated)]
fn usage_of(pid: u32) -> Option<Usage> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    let rc = unsafe {
        libc::proc_pid_rusage(
            pid as i32,
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr() as *mut libc::rusage_info_t,
        )
    };
    if rc != 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
    unsafe { libc::mach_timebase_info(&mut base) };
    let ticks = (info.ri_user_time + info.ri_system_time) as f64;
    Some(Usage {
        cpu_s: ticks * f64::from(base.numer) / f64::from(base.denom) / 1e9,
        peak_footprint: info.ri_lifetime_max_phys_footprint,
    })
}

#[cfg(not(target_os = "macos"))]
fn usage_of(_pid: u32) -> Option<Usage> {
    None
}

#[cfg(unix)]
fn load_average() -> Option<f64> {
    let mut avg = [0.0_f64; 3];
    (unsafe { libc::getloadavg(avg.as_mut_ptr(), 3) } == 3).then_some(avg[0])
}

#[cfg(not(unix))]
fn load_average() -> Option<f64> {
    None
}

fn dictate(engine: &Engine, wav: &Path) -> Result<serde_json::Value> {
    engine.set_audio_wav(Some(wav))?;
    let (tx, rx) = mpsc::channel();
    let pid = engine.helper_pids().stt_worker;
    let helper_before = pid.and_then(usage_of).unwrap_or_default();
    let main_before = usage_of(std::process::id()).unwrap_or_default();
    let load = load_average();
    let started_unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let recorder = Arc::new(Recorder {
        started: Instant::now(),
        partials: Mutex::new(Vec::new()),
        recorded: AtomicBool::new(false),
        done: Mutex::new(Some(tx)),
    });
    engine.set_observer(Some(recorder.clone()));
    engine.begin_dictation(RecordingTrigger::Hold)?;
    let mut done = rx
        .recv_timeout(Duration::from_secs(180))
        .map_err(|_| InflectError::Stt("dictation did not finish".to_owned()))?;
    if let Done::Ready = done {
        done = rx.recv_timeout(Duration::from_secs(1)).unwrap_or(done);
    }
    let finished_ms = recorder.ms();
    engine.set_observer(None);
    let entry = match done {
        Done::Finished(entry) => entry,
        Done::Ready => {
            let partials = recorder.partials.lock().unwrap().clone();
            return Ok(json!({ "wav": wav, "partials": partials, "final_text": "" }));
        }
        Done::Error(err) => return Err(err),
    };
    let pid_after = engine.helper_pids().stt_worker;
    let helper_after = pid_after.and_then(usage_of).unwrap_or_default();
    let main_after = usage_of(std::process::id()).unwrap_or_default();
    let partials = recorder.partials.lock().unwrap().clone();
    Ok(json!({
        "wav": wav,
        "started_unix_ms": started_unix_ms,
        "partials": partials,
        "finished_ms": finished_ms,
        "final_text": entry.final_text,
        "raw_text": entry.raw_text,
        "release_to_insert_ms": entry.timings.release_to_insert_ms,
        "deliver_ms": entry.timings.deliver_ms,
        "stt_ms": entry.timings.stt_ms,
        "polish_ms": entry.timings.polish_ms,
        "main_cpu_s": main_after.cpu_s - main_before.cpu_s,
        "helper_cpu_s": (pid == pid_after).then_some(helper_after.cpu_s - helper_before.cpu_s),
        "helper_peak_footprint": helper_after.peak_footprint,
        "load": load,
    }))
}

fn run(args: &[String]) -> Result<()> {
    let mut mode = ModeId::new("clean");
    let mut model: Option<ModelId> = None;
    let mut vocab = Vec::new();
    let mut warmup = 1u32;
    let mut repeats = 1u32;
    let mut live_words = false;
    let mut wavs = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().expect("flag needs a value");
        match arg.as_str() {
            "--mode" => mode = ModeId::new(value()),
            "--model" => model = Some(ModelId::new(value())),
            "--vocab" => vocab.push(value()),
            "--warmup" => warmup = value().parse().expect("--warmup N"),
            "--repeats" => repeats = value().parse().expect("--repeats N"),
            "--live-words" => live_words = true,
            other => wavs.push(PathBuf::from(other)),
        }
    }
    let paths = DataPaths::resolve()?;
    let mut adapters = EngineAdapters::default_for_paths(&paths);
    adapters.injector = Box::new(NoDelivery);
    let engine = Engine::with_adapters(paths, adapters)?;
    for term in vocab {
        engine.create_vocab(VocabEntry {
            id: VocabId::new(term.to_lowercase()),
            term,
            heard_as: Vec::new(),
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })?;
    }
    let mut settings = engine.settings();
    settings.mode = mode.clone();
    settings.live_words = live_words;
    settings.paste = PasteBehavior {
        paste_at_cursor: false,
        restore_clipboard: false,
    };
    if model.is_some() {
        settings.speech_model = model;
    }
    engine.update_settings(settings)?;
    if let Some(first) = wavs.first() {
        for _ in 0..warmup {
            dictate(&engine, first)?;
        }
    }
    for round in 0..repeats {
        for wav in &wavs {
            let mut line = dictate(&engine, wav)?;
            line["mode"] = json!(mode.as_str());
            line["round"] = json!(round);
            println!("{line}");
        }
    }
    engine.shutdown()
}

fn words(args: &[String]) -> Result<()> {
    let (model, wavs) = args.split_first().expect("words MODEL_PATH WAV...");
    let mut stt = inflect_stt::TranscribeCppEngine::new();
    stt.load(Path::new(model))?;
    for wav in wavs {
        let audio = inflect_audio::read_wav_16k_mono(Path::new(wav))?;
        let opts = SttOptions {
            word_timings: true,
            ..SttOptions::default()
        };
        let transcript = stt.transcribe(&audio, &opts)?;
        let words: Vec<_> = transcript
            .segments
            .iter()
            .map(|s| json!([s.text, s.start_ms, s.end_ms]))
            .collect();
        println!(
            "{}",
            json!({ "wav": wav, "text": transcript.text, "words": words })
        );
    }
    stt.unload();
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.split_first() {
        Some((cmd, rest)) if cmd == "run" => run(rest),
        Some((cmd, rest)) if cmd == "words" => words(rest),
        _ => {
            eprintln!("usage: preview_timeline run|words ...");
            std::process::exit(2);
        }
    };
    if let Err(err) = result {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
