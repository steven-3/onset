//! Times a dictation from release to paste, without the recognizer's own share, with the text arriving
//! as it does while someone talks: sentence by sentence at a speaker's pace, with a decode at
//! every other pause. The dictations are cases of fixtures/styles/rambling.tsv in a row.
//!
//! The engine and the language model helper are the real ones. The microphone, the recognizer,
//! the shortcut and the paste are stand-ins, so nothing on screen or in the clipboard is touched.
//!
//! Usage: `INFLECT_HOME=<scratch folder> INFLECT_MODELS_DIR=<folder with a speech model and one
//! language model> INFLECT_LLM_WORKER=<helper> release_wait [--mode clean,prompt]
//! [--words 15:10,100:5,500:2] [--pace 2.7]`: runs per length, and words per second.

use inflect_core::{
    AppContext, AudioLevel, AudioSource, DataPaths, DeliveryOutcome, DownloadProgress,
    EngineObserver, EngineStatus, FrontApp, HistoryEntry, HotkeyBinding, HotkeyEvent,
    HotkeyEventKind, HotkeyListener, InflectError, LiveText, ModeId, ModelCapabilities,
    PasteBehavior, Result, SAMPLE_RATE, SttEngine, SttOptions, SttStream, TextInjector, Transcript,
};
use inflect_engine::{Engine, EngineAdapters};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

type Callback = Box<dyn Fn(HotkeyEvent) + Send + Sync>;

/// How long the recognizer shows a pause before the speaker goes on.
const PAUSE: Duration = Duration::from_millis(500);

#[derive(Clone, Default)]
struct Speech(Arc<Mutex<LiveText>>);

impl Speech {
    fn heard(&self, text: &str, paused: bool) {
        let mut live = self.0.lock().unwrap();
        live.revision += 1;
        live.shown = Some(text.to_owned());
        live.settled = paused.then(|| text.to_owned());
    }

    fn text(&self) -> String {
        self.0.lock().unwrap().shown.clone().unwrap_or_default()
    }
}

/// A voice that lasts until the speaker has said everything. The engine keeps the microphone open
/// for a word that still sounds at release, which is no part of what is timed here.
struct Tone(Option<Instant>, usize);

static SAID_EVERYTHING: AtomicBool = AtomicBool::new(false);

impl AudioSource for Tone {
    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        *self = Self(Some(Instant::now()), 0);
        Ok(())
    }
    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        let Some(started) = self.0 else { return Ok(0) };
        let due = (started.elapsed().as_secs_f64() * f64::from(SAMPLE_RATE)) as usize;
        let from = std::mem::replace(&mut self.1, due);
        let loudness = if SAID_EVERYTHING.load(Ordering::SeqCst) {
            0.0
        } else {
            0.3
        };
        out.extend((from..due).map(|n| (n as f32 * 0.3).sin() * loudness));
        Ok(due - from)
    }
    fn stop(&mut self) -> Result<Vec<f32>> {
        self.0 = None;
        Ok(Vec::new())
    }
    fn level(&self) -> AudioLevel {
        AudioLevel::default()
    }
    fn requires_microphone_permission(&self) -> bool {
        false
    }
}

#[derive(Clone)]
struct Recognizer(Speech, bool);

fn transcript(text: String) -> Transcript {
    Transcript {
        text,
        segments: Vec::new(),
        language: None,
        audio_ms: 0,
        infer_ms: 0,
    }
}

impl SttEngine for Recognizer {
    fn load(&mut self, _model_path: &Path) -> Result<()> {
        self.1 = true;
        Ok(())
    }
    fn unload(&mut self) {
        self.1 = false;
    }
    fn is_loaded(&self) -> bool {
        self.1
    }
    fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities::default()
    }
    fn transcribe(&mut self, _audio: &[f32], _opts: &SttOptions) -> Result<Transcript> {
        Ok(transcript(self.0.text()))
    }
    fn start_stream(&mut self, _opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        Ok(Box::new(self.clone()))
    }
}

impl SttStream for Recognizer {
    fn feed(&mut self, _audio: &[f32]) -> Result<()> {
        Ok(())
    }
    fn live(&self) -> LiveText {
        self.0.0.lock().unwrap().clone()
    }
    fn finish(self: Box<Self>) -> Result<Transcript> {
        Ok(transcript(self.0.text()))
    }
}

#[derive(Clone, Default)]
struct Key(Arc<Mutex<Option<Callback>>>);

impl Key {
    fn press(&self, kind: HotkeyEventKind, at_ms: u64) {
        if let Some(callback) = self.0.lock().unwrap().as_ref() {
            callback(HotkeyEvent { kind, at_ms });
        }
    }
}

impl HotkeyListener for Key {
    fn start(&mut self, _binding: &HotkeyBinding, callback: Callback) -> Result<()> {
        *self.0.lock().unwrap() = Some(callback);
        Ok(())
    }
    fn update_binding(&mut self, _binding: &HotkeyBinding) -> Result<()> {
        Ok(())
    }
    fn stop(&mut self) -> Result<()> {
        Ok(())
    }
}

struct Nowhere;

impl TextInjector for Nowhere {
    fn deliver(&self, _text: &str, _behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        Ok(DeliveryOutcome::Pasted)
    }
}

impl FrontApp for Nowhere {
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

struct Done(Mutex<mpsc::Sender<HistoryEntry>>);

impl EngineObserver for Done {
    fn on_status_changed(&self, _status: EngineStatus) {}
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, _text: String) {}
    fn on_dictation_finished(&self, entry: HistoryEntry) {
        let _ = self.0.lock().unwrap().send(entry);
    }
    fn on_download_progress(&self, _progress: DownloadProgress) {}
    fn on_error(&self, error: InflectError) {
        eprintln!("error: {error}");
    }
}

/// The sentences of the rambling set from case `skip` on, until they hold `words` words.
fn sentences(skip: usize, words: usize) -> Vec<String> {
    let set = include_str!("../../../fixtures/styles/rambling.tsv");
    let cases: Vec<&str> = set
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split('\t').nth(1))
        .collect();
    let mut out = Vec::new();
    let mut count = 0;
    for case in cases.iter().cycle().skip(skip % cases.len()) {
        for sentence in case.split_inclusive(['.', '?', '!']) {
            if count >= words {
                return out;
            }
            count += sentence.split_whitespace().count();
            out.push(sentence.trim().to_owned());
        }
    }
    out
}

fn main() {
    let (mut modes, mut lengths, mut pace) = (
        "clean,prompt".to_owned(),
        "15:10,100:5,500:2".to_owned(),
        2.7,
    );
    let mut args = std::env::args().skip(1);
    while let (Some(flag), Some(value)) = (args.next(), args.next()) {
        match flag.as_str() {
            "--mode" => modes = value,
            "--words" => lengths = value,
            "--pace" => pace = value.parse().expect("words per second"),
            _ => panic!("unknown argument {flag}"),
        }
    }

    let paths = DataPaths::resolve().expect("INFLECT_HOME");
    let (speech, key) = (Speech::default(), Key::default());
    let mut adapters = EngineAdapters::default_for_paths(&paths);
    adapters.audio = Box::new(Tone(None, 0));
    adapters.stt = Box::new(Recognizer(speech.clone(), false));
    adapters.hotkey = Box::new(key.clone());
    adapters.injector = Box::new(Nowhere);
    adapters.front_app = Box::new(Nowhere);
    let engine = Engine::with_adapters(paths, adapters).expect("engine");
    let (tx, rx) = mpsc::channel();
    engine.set_observer(Some(Arc::new(Done(Mutex::new(tx)))));
    engine.start().expect("start");

    let mut at_ms = 1_000;
    let mut dictate = |skip: usize, words: usize| -> (Duration, HistoryEntry) {
        let said = sentences(skip, words);
        speech.heard("", false);
        SAID_EVERYTHING.store(false, Ordering::SeqCst);
        at_ms += 10_000;
        key.press(HotkeyEventKind::Down, at_ms);
        let mut text = String::new();
        for (at, sentence) in said.iter().enumerate() {
            let count = sentence.split_whitespace().count() as f64;
            thread::sleep(Duration::from_secs_f64(count / pace));
            text = format!("{text} {sentence}").trim_start().to_owned();
            // The recognizer decodes the last words only once the key is up.
            let paused = at % 2 == 1 && at + 1 < said.len();
            speech.heard(&text, paused);
            if paused {
                thread::sleep(PAUSE);
                speech.heard(&text, false);
            }
        }
        at_ms += 1_000_000;
        SAID_EVERYTHING.store(true, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(150));
        let released = Instant::now();
        key.press(HotkeyEventKind::Up, at_ms);
        let entry = rx
            .recv_timeout(Duration::from_secs(60))
            .expect("the dictation ends");
        (released.elapsed(), entry)
    };

    for mode in modes.split(',') {
        let mut settings = engine.settings();
        settings.mode = ModeId::new(mode);
        settings.app_styles.enabled = false;
        engine.update_settings(settings).expect("settings");
        // Loads the model.
        dictate(0, 60);
        for length in lengths.split(',') {
            let (words, runs) = length.split_once(':').expect("words:runs");
            let (words, runs): (usize, usize) = (words.parse().unwrap(), runs.parse().unwrap());
            let mut waits = Vec::new();
            let mut outcomes = Vec::new();
            for run in 0..runs {
                thread::sleep(Duration::from_millis(500));
                let (wait, entry) = dictate(run * 5 + 1, words);
                waits.push(wait.as_millis());
                outcomes.push(entry.rewrite.map_or("none".to_owned(), |rewrite| {
                    format!("{:?}", rewrite.outcome)
                }));
            }
            let mut sorted = waits.clone();
            sorted.sort_unstable();
            println!(
                "{mode} {words} words: median {} ms, worst {} ms, each {waits:?}, rewrites {outcomes:?}",
                sorted[sorted.len() / 2],
                sorted[sorted.len() - 1],
            );
        }
    }
    engine.shutdown().expect("shutdown");
}
