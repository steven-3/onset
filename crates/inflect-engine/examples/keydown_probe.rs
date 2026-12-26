//! Times the engine's key-down path: from the shortcut callback to the audio source being
//! started ("capture running") and to the observer being told the session is recording
//! ("pill told to show"). Also from the end of a dictation to the engine answering the next
//! question, which the bar asks before it confirms a paste.
//!
//! The speech helper, model store, settings and stores are the real ones. Audio is a silent
//! in-memory source so the numbers isolate the engine from microphone start-up, which this
//! probe cannot exercise. Every round ends with a cancel, so nothing is transcribed.
//!
//! Usage: `INFLECT_HOME=<scratch folder> keydown_probe [--rounds N] [--mode <id>] [--cold]`
//! `--cold` stops the helpers before every round.

use inflect_core::{
    AudioLevel, AudioSource, DataPaths, DownloadProgress, EngineObserver, EngineStatus,
    HistoryEntry, HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyListener, InflectError,
    ModeId, PermissionKind, PermissionState, Permissions, Result, SAMPLE_RATE,
};
use inflect_engine::{Engine, EngineAdapters};
use std::env;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Callback = Box<dyn Fn(HotkeyEvent) + Send + Sync>;

#[derive(Default)]
struct Marks {
    capture_started: Option<Instant>,
    recording_status: Option<Instant>,
}

struct ProbeAudio {
    marks: Arc<Mutex<Marks>>,
    started_at: Option<Instant>,
    emitted: usize,
}

impl AudioSource for ProbeAudio {
    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        let now = Instant::now();
        self.marks.lock().unwrap().capture_started = Some(now);
        self.started_at = Some(now);
        self.emitted = 0;
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        let Some(started) = self.started_at else {
            return Ok(0);
        };
        let target = (started.elapsed().as_secs_f64() * f64::from(SAMPLE_RATE)) as usize;
        let n = target.saturating_sub(self.emitted);
        out.extend(std::iter::repeat_n(0.0, n));
        self.emitted = target;
        Ok(n)
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        self.started_at = None;
        Ok(Vec::new())
    }

    fn level(&self) -> AudioLevel {
        AudioLevel::default()
    }
}

/// Asks macOS about the microphone, as the app does, and takes any answer for a yes. A probe
/// started from a terminal has no permission of its own.
struct AskedAndGranted(Box<dyn Permissions>);

impl Permissions for AskedAndGranted {
    fn check(&self, kind: PermissionKind) -> PermissionState {
        self.0.check(kind);
        PermissionState::Granted
    }

    fn request(&self, _kind: PermissionKind) -> Result<PermissionState> {
        Ok(PermissionState::Granted)
    }
}

struct ProbeHotkey {
    slot: Arc<Mutex<Option<Callback>>>,
}

impl HotkeyListener for ProbeHotkey {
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

struct ProbeObserver {
    marks: Arc<Mutex<Marks>>,
}

impl EngineObserver for ProbeObserver {
    fn on_status_changed(&self, status: EngineStatus) {
        if matches!(status, EngineStatus::Recording { .. }) {
            let mut marks = self.marks.lock().unwrap();
            if marks.recording_status.is_none() {
                marks.recording_status = Some(Instant::now());
            }
        }
    }
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, _text: String) {}
    fn on_dictation_finished(&self, _entry: HistoryEntry) {}
    fn on_download_progress(&self, _progress: DownloadProgress) {}
    fn on_error(&self, error: InflectError) {
        eprintln!("keydown_probe observer error: {error}");
    }
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn summarize(label: &str, mut values: Vec<f64>) {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n == 0 {
        println!("{label}: no samples");
        return;
    }
    let p50 = values[n / 2];
    let p95 = values[((n * 95).div_ceil(100)).clamp(1, n) - 1];
    println!(
        "{label}: n={n} p50={p50:.3} ms p95={p95:.3} ms min={:.3} ms max={:.3} ms",
        values[0],
        values[n - 1]
    );
}

fn main() -> Result<()> {
    let mut rounds = 30usize;
    let mut mode = None;
    let mut cold = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--rounds" => rounds = args.next().and_then(|v| v.parse().ok()).unwrap_or(rounds),
            "--mode" => mode = args.next().map(ModeId::new),
            "--cold" => cold = true,
            other => {
                return Err(InflectError::Io(format!("unknown argument: {other}")));
            }
        }
    }

    // The probe saves settings. Without INFLECT_HOME that would be the user's own settings file.
    if env::var_os("INFLECT_HOME").is_none_or(|home| home.is_empty()) {
        return Err(InflectError::Io(
            "set INFLECT_HOME to a scratch folder; this probe writes settings".to_owned(),
        ));
    }
    let paths = DataPaths::resolve()?;
    let marks = Arc::new(Mutex::new(Marks::default()));
    let slot: Arc<Mutex<Option<Callback>>> = Arc::new(Mutex::new(None));
    let mut adapters = EngineAdapters::default_for_paths(&paths);
    adapters.audio = Box::new(ProbeAudio {
        marks: marks.clone(),
        started_at: None,
        emitted: 0,
    });
    adapters.hotkey = Box::new(ProbeHotkey { slot: slot.clone() });
    adapters.permissions = Box::new(AskedAndGranted(adapters.permissions));
    let engine = Engine::with_adapters(paths, adapters)?;

    let mut settings = engine.settings();
    settings.warm.unload_after_idle_secs = None;
    if let Some(mode) = mode.clone() {
        settings.mode = mode;
    }
    engine.update_settings(settings)?;
    engine.set_observer(Some(Arc::new(ProbeObserver {
        marks: marks.clone(),
    })));
    engine.start()?;

    let send = |kind: HotkeyEventKind| {
        let guard = slot.lock().unwrap();
        let callback = guard.as_ref().expect("hotkey listener started");
        callback(HotkeyEvent {
            kind,
            at_ms: epoch_ms(),
        });
    };

    // One unmeasured round loads the model so warm rounds start from a running helper.
    send(HotkeyEventKind::Down);
    thread::sleep(Duration::from_millis(1500));
    send(HotkeyEventKind::Cancel);
    thread::sleep(Duration::from_millis(300));

    let mut capture = Vec::with_capacity(rounds);
    let mut status = Vec::with_capacity(rounds);
    let mut free = Vec::with_capacity(rounds);
    let mut missing = 0usize;
    for _ in 0..rounds {
        if cold {
            engine.unload_models()?;
        }
        *marks.lock().unwrap() = Marks::default();
        let pressed = Instant::now();
        send(HotkeyEventKind::Down);
        thread::sleep(Duration::from_millis(if cold { 1500 } else { 250 }));
        let ended = Instant::now();
        send(HotkeyEventKind::Cancel);
        engine.is_model_loaded();
        free.push(ended.elapsed().as_secs_f64() * 1e3);
        thread::sleep(Duration::from_millis(150));
        let seen = marks.lock().unwrap();
        match (seen.capture_started, seen.recording_status) {
            (Some(c), Some(s)) => {
                capture.push(c.duration_since(pressed).as_secs_f64() * 1e3);
                status.push(s.duration_since(pressed).as_secs_f64() * 1e3);
            }
            _ => missing += 1,
        }
    }

    println!(
        "keydown_probe mode={} cold={cold} rounds={rounds} missing={missing}",
        mode.map_or_else(|| "default".to_owned(), |m| m.to_string())
    );
    summarize("key_down_to_capture_started", capture);
    summarize("key_down_to_recording_status", status);
    summarize("end_to_engine_free", free);
    engine.set_observer(None);
    engine.shutdown()?;
    Ok(())
}
