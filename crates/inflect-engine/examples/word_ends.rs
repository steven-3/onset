//! Says what the engine hears of the first and the last word. Each case plays a recording at
//! speaking pace into a real dictation, with the real speech helper: the microphone opens
//! `late` ms after the first sound, and the key goes up at `release` ms, while the recording
//! runs on. Nothing is pasted, and no microphone, shortcut or app is touched.
//!
//!   INFLECT_HOME=<scratch> INFLECT_MODELS_DIR=<models> word_ends < cases.tsv
//!
//! One case per line: name, WAV file, late, release, anything else. Prints the case, what was
//! heard, the time from release to the text and the recognizer's part of it.

use inflect_audio::read_wav_16k_mono;
use inflect_core::{
    AppContext, AudioLevel, AudioSource, DataPaths, DeliveryOutcome, DownloadProgress,
    EngineObserver, EngineStatus, FrontApp, HistoryEntry, InflectError, ModeId, PasteBehavior,
    PermissionKind, PermissionState, Permissions, RecordingTrigger, Result, SAMPLE_RATE,
    TextInjector,
};
use inflect_engine::{Engine, EngineAdapters};
use std::io::BufRead;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// A recording that goes on like a room does.
#[derive(Default)]
struct Room {
    sound: Arc<Mutex<Vec<f32>>>,
    started: Option<Instant>,
    read: usize,
}

impl AudioSource for Room {
    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        self.started = Some(Instant::now());
        self.read = 0;
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        let Some(started) = self.started else {
            return Ok(0);
        };
        let sound = self.sound.lock().unwrap();
        // A microphone gives sound in pieces of about 10 ms.
        let so_far = (started.elapsed().as_millis() as usize / 10) * SAMPLE_RATE as usize / 100;
        let end = so_far.min(sound.len()).max(self.read);
        out.extend_from_slice(&sound[self.read..end]);
        let new = end - self.read;
        self.read = end;
        Ok(new)
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        let mut rest = Vec::new();
        self.drain(&mut rest)?;
        self.started = None;
        Ok(rest)
    }

    fn level(&self) -> AudioLevel {
        AudioLevel::default()
    }

    fn requires_microphone_permission(&self) -> bool {
        false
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
        Ok(None)
    }
}

impl Permissions for Nowhere {
    fn check(&self, _kind: PermissionKind) -> PermissionState {
        PermissionState::Granted
    }

    fn request(&self, _kind: PermissionKind) -> Result<PermissionState> {
        Ok(PermissionState::Granted)
    }
}

struct Finished(Mutex<mpsc::Sender<Option<HistoryEntry>>>);

impl Finished {
    fn say(&self, entry: Option<HistoryEntry>) {
        let _ = self.0.lock().unwrap().send(entry);
    }
}

impl EngineObserver for Finished {
    fn on_status_changed(&self, status: EngineStatus) {
        // A dictation without words ends here alone.
        if status == EngineStatus::Ready {
            self.say(None);
        }
    }
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, _text: String) {}
    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.say(Some(entry));
    }
    fn on_download_progress(&self, _progress: DownloadProgress) {}
    fn on_error(&self, error: InflectError) {
        eprintln!("error: {error}");
    }
}

fn main() -> Result<()> {
    let paths = DataPaths::resolve()?;
    let room = Room::default();
    let sound = room.sound.clone();
    let engine = Engine::with_adapters(
        paths.clone(),
        EngineAdapters {
            audio: Box::new(room),
            injector: Box::new(Nowhere),
            permissions: Box::new(Nowhere),
            front_app: Box::new(Nowhere),
            ..EngineAdapters::default_for_paths(&paths)
        },
    )?;
    let mut settings = engine.settings();
    settings.mode = ModeId::raw();
    settings.warm.unload_after_idle_secs = None;
    settings.learn_from_edits = false;
    engine.update_settings(settings)?;
    let (tx, rx) = mpsc::channel();
    engine.set_observer(Some(Arc::new(Finished(Mutex::new(tx)))));

    let dictate = |wav: &str, late: u64, release: u64| -> Result<Option<HistoryEntry>> {
        let samples = |ms: u64| (ms * u64::from(SAMPLE_RATE) / 1000) as usize;
        let mut recording = read_wav_16k_mono(Path::new(wav))?;
        recording.drain(..samples(late).min(recording.len()));
        *sound.lock().unwrap() = recording;
        while rx.try_recv().is_ok() {}
        engine.begin_dictation(RecordingTrigger::Hold)?;
        thread::sleep(Duration::from_millis(release.saturating_sub(late)));
        engine.end_dictation()?;
        // The entry follows the status when there is one.
        Ok(match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Some(entry)) => Some(entry),
            Ok(None) => rx
                .recv_timeout(Duration::from_millis(200))
                .unwrap_or_default(),
            Err(_) => None,
        })
    };

    let cases: Vec<String> = std::io::stdin()
        .lock()
        .lines()
        .map_while(std::result::Result::ok)
        .collect();
    // The first dictation loads the model.
    if let Some((_, rest)) = cases.first().and_then(|case| case.split_once('\t'))
        && let Some((wav, _)) = rest.split_once('\t')
    {
        dictate(wav, 0, 1_500)?;
        thread::sleep(Duration::from_secs(1));
    }
    for case in cases {
        let columns: Vec<&str> = case.split('\t').collect();
        let [name, wav, late, release, rest @ ..] = columns.as_slice() else {
            continue;
        };
        let (Ok(late), Ok(release)) = (late.parse(), release.parse()) else {
            continue;
        };
        let entry = dictate(wav, late, release)?;
        let (heard, wait, stt) = entry.map_or((String::new(), None, None), |entry| {
            (
                entry.raw_text,
                entry.timings.release_to_insert_ms,
                entry.timings.stt_ms,
            )
        });
        println!(
            "{name}\t{}\t{heard}\t{}\t{}",
            rest.join(" "),
            wait.unwrap_or_default(),
            stt.unwrap_or_default()
        );
    }
    engine.set_observer(None);
    engine.shutdown()
}
