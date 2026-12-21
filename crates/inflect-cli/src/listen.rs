use inflect_core::{
    AudioLevel, DataPaths, DeliveryOutcome, DownloadProgress, EngineObserver, EngineStatus,
    HistoryEntry, InflectError, ModeId, ModelId, PasteBehavior, RecordingTrigger, Result,
    TextInjector,
};
use inflect_engine::{Engine, EngineAdapters};
use std::io::{self, BufRead};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

struct TerminalOnlyInjector;

impl TextInjector for TerminalOnlyInjector {
    fn deliver(&self, _text: &str, _behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        Ok(DeliveryOutcome::CopiedToClipboard)
    }
}

enum ListenOutcome {
    Finished(String),
    Error(InflectError),
}

struct TerminalObserver {
    done_tx: mpsc::Sender<ListenOutcome>,
}

impl EngineObserver for TerminalObserver {
    fn on_status_changed(&self, status: EngineStatus) {
        eprintln!("[status] {status:?}");
    }

    fn on_audio_level(&self, _level: AudioLevel) {}

    fn on_partial_text(&self, text: String) {
        eprintln!("[partial] {text}");
    }

    fn shows_live_text(&self) -> bool {
        true
    }

    fn on_dictation_finished(&self, entry: HistoryEntry) {
        let _ = self.done_tx.send(ListenOutcome::Finished(entry.final_text));
    }

    fn on_download_progress(&self, _progress: DownloadProgress) {}

    fn on_error(&self, error: InflectError) {
        let _ = self.done_tx.send(ListenOutcome::Error(error));
    }
}

pub fn run_listen(
    paths: DataPaths,
    paste: bool,
    model: Option<ModelId>,
    mode: Option<ModeId>,
    audio_wav: Option<PathBuf>,
) -> Result<()> {
    let mut adapters = EngineAdapters::default_for_paths(&paths);
    if let Some(wav) = audio_wav {
        adapters = adapters.with_audio_wav(wav);
    }
    if !paste {
        adapters.injector = Box::new(TerminalOnlyInjector);
    }

    let engine = Engine::with_adapters(paths, adapters)?;
    if model.is_some() || mode.is_some() {
        let mut settings = engine.settings();
        if let Some(m) = model {
            settings.speech_model = Some(m);
        }
        if let Some(m) = mode {
            settings.mode = m;
        }
        engine.update_settings(settings)?;
    }

    let (done_tx, done_rx) = mpsc::channel();
    engine.set_observer(Some(Arc::new(TerminalObserver { done_tx })));

    engine.begin_dictation(RecordingTrigger::HandsFree)?;
    eprintln!("Listening from microphone... press Enter to finish.");

    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
    engine.end_dictation()?;

    let result = match done_rx.recv() {
        Ok(ListenOutcome::Finished(text)) => {
            println!("{text}");
            Ok(())
        }
        Ok(ListenOutcome::Error(err)) => Err(err),
        Err(_) => Ok(()),
    };

    let _ = engine.shutdown();
    result
}
