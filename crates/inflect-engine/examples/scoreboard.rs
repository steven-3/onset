//! Runs dictations through the real engine for scripts/scoreboard/score.py, which judges them.
//!
//! Reads one JSON object per line from stdin: `{"id", "app", "title", "text" | "wav"}`. `app` and
//! `title` choose the style as a dictation into that app would. Writes one JSON object per line
//! to stdout, and last `{"done": true, "memory_mb": {...}}`.
//!
//!   scoreboard [--smart on|off] [--styles on|off] [--mode clean] [--speech <model id>]
//!              [--llm <gguf path>] [--wait-ms N] [--words words.tsv] [--session]
//!
//! `text` is what a speech model wrote. `wav` is transcribed first, without streaming.
//! `--wait-ms` is how long the language model may take for one dictation; without it the app's own
//! limits hold. `--session` plays each wav at speaking pace through a whole dictation, with key
//! down, key up and delivery to the pasteboard in INFLECT_PASTEBOARD, and so times what the user
//! waits for.
//! `--words` holds taught names: a name, a tab, and how it is heard, with commas between.

use inflect_core::{
    AppContext, AudioLevel, DataPaths, DownloadProgress, EngineObserver, EngineStatus, FrontApp,
    HistoryEntry, InflectError, ModeId, ModelId, PasteBehavior, ProviderConfig, ProviderId,
    ProviderKind, RecordingTrigger, Result, VocabEntry, VocabId, VocabSource,
};
use inflect_engine::{Engine, EngineAdapters};
use serde::Deserialize;
use serde_json::json;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// Longer than any case and its rewrite.
const SESSION_LIMIT: Duration = Duration::from_secs(300);
const LOAD_LIMIT_MS: u32 = 60_000;

#[derive(Deserialize)]
struct Case {
    id: String,
    #[serde(default)]
    app: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    wav: Option<PathBuf>,
}

impl Case {
    fn app(&self) -> Option<AppContext> {
        self.app.as_ref().map(|id| AppContext {
            app_name: id.clone(),
            bundle_id: Some(id.clone()),
            window_title: self.title.clone(),
            is_secure_field: false,
            page: None,
            secret: None,
        })
    }
}

#[derive(Default)]
struct Options {
    smart: bool,
    styles: bool,
    mode: Option<String>,
    speech: Option<String>,
    llm: Option<String>,
    wait_ms: Option<u32>,
    words: Option<PathBuf>,
    session: bool,
}

/// The app of the case under way.
#[derive(Clone, Default)]
struct CaseApp(Arc<Mutex<Option<AppContext>>>);

impl FrontApp for CaseApp {
    fn current(&self) -> Result<Option<AppContext>> {
        Ok(self.0.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }
}

struct Ends(Mutex<mpsc::Sender<std::result::Result<HistoryEntry, String>>>);

impl Ends {
    fn send(&self, end: std::result::Result<HistoryEntry, String>) {
        let _ = self.0.lock().unwrap_or_else(|e| e.into_inner()).send(end);
    }
}

impl EngineObserver for Ends {
    fn on_status_changed(&self, _status: EngineStatus) {}
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, _text: String) {}
    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.send(Ok(entry));
    }
    fn on_download_progress(&self, _progress: DownloadProgress) {}
    fn on_error(&self, error: InflectError) {
        self.send(Err(error.to_string()));
    }
}

fn main() -> ExitCode {
    match options().and_then(|options| run(&options).map_err(|e| e.to_string())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn options() -> std::result::Result<Options, String> {
    let mut options = Options {
        smart: true,
        styles: true,
        ..Options::default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--session" {
            options.session = true;
            continue;
        }
        let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?;
        match arg.as_str() {
            "--smart" => options.smart = value == "on",
            "--styles" => options.styles = value == "on",
            "--mode" => options.mode = Some(value),
            "--speech" => options.speech = Some(value),
            "--llm" => options.llm = Some(value),
            "--wait-ms" => {
                options.wait_ms = Some(value.parse().map_err(|_| format!("{arg}: {value}"))?);
            }
            "--words" => options.words = Some(value.into()),
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    Ok(options)
}

fn run(options: &Options) -> Result<()> {
    let paths = DataPaths::resolve()?;
    let front = CaseApp::default();
    let mut adapters = EngineAdapters::default_for_paths(&paths);
    adapters.front_app = Box::new(front.clone());
    let engine = Engine::with_adapters(paths, adapters)?;
    set_up(&engine, options)?;

    let (tx, ends) = mpsc::channel();
    if options.session {
        engine.set_observer(Some(Arc::new(Ends(Mutex::new(tx)))));
    }
    let mut warm: Vec<ModeId> = Vec::new();
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let case: Case =
            serde_json::from_str(&line).map_err(|e| InflectError::Io(format!("{e}: {line}")))?;
        let app = case.app();
        let mode = style_mode(&engine, app.as_ref());
        // The model's start-up is not part of the first case.
        if !warm.contains(&mode) {
            engine.polish_text("So, um, like, warm up.", Some(&mode), Some(LOAD_LIMIT_MS))?;
            warm.push(mode.clone());
        }
        let mut row = if options.session {
            *front.0.lock().unwrap_or_else(|e| e.into_inner()) = app;
            play(&engine, &case, &ends)
        } else {
            write(&engine, &case, &mode, options)
        }
        .unwrap_or_else(|error| json!({ "error": error.to_string(), "heard": "", "final": "" }));
        row["id"] = json!(case.id);
        row["mode"] = json!(mode.as_str());
        writeln!(out, "{row}")?;
        out.flush()?;
    }
    let pids = engine.helper_pids();
    let memory = json!({
        "app": peak_mb(std::process::id()),
        "speech": pids.stt_worker.and_then(peak_mb),
        "rewrite": pids.llm_worker.and_then(peak_mb),
    });
    writeln!(out, "{}", json!({ "done": true, "memory_mb": memory }))?;
    engine.shutdown()
}

fn set_up(engine: &Engine, options: &Options) -> Result<()> {
    let mut settings = engine.settings();
    settings.smart_formatting = options.smart;
    settings.app_styles.enabled = options.styles;
    settings.history.enabled = false;
    settings.sounds = false;
    settings.warm.unload_after_idle_secs = None;
    settings.paste = PasteBehavior {
        paste_at_cursor: false,
        restore_clipboard: false,
    };
    if let Some(mode) = &options.mode {
        settings.mode = ModeId::new(mode.clone());
    }
    if let Some(speech) = &options.speech {
        settings.speech_model = Some(ModelId::new(speech.clone()));
    }
    if let Some(llm) = &options.llm {
        settings.providers.retain(|p| p.id != ProviderId::local());
        settings.providers.push(ProviderConfig {
            id: ProviderId::local(),
            name: "Local Model".to_owned(),
            kind: ProviderKind::LocalLlama {
                model: ModelId::new(llm.clone()),
            },
        });
    }
    engine.update_settings(settings)?;
    if let Some(words) = &options.words {
        teach(engine, words)?;
    }
    Ok(())
}

fn teach(engine: &Engine, words: &Path) -> Result<()> {
    for (n, line) in std::fs::read_to_string(words)?.lines().enumerate() {
        let (term, heard) = line.split_once('\t').unwrap_or((line, ""));
        if term.trim().is_empty() || term.starts_with('#') {
            continue;
        }
        engine.create_vocab(VocabEntry {
            id: VocabId(format!("scoreboard-{n}")),
            term: term.trim().to_owned(),
            heard_as: heard
                .split(',')
                .map(|h| h.trim().to_owned())
                .filter(|h| !h.is_empty())
                .collect(),
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })?;
    }
    Ok(())
}

/// The mode a dictation into `app` is written in.
fn style_mode(engine: &Engine, app: Option<&AppContext>) -> ModeId {
    let settings = engine.settings();
    let selected = settings
        .find_mode(&settings.mode)
        .map(|mode| mode.kind)
        .unwrap_or(inflect_core::ModeKind::Clean);
    if !settings.app_styles.enabled {
        return settings.mode;
    }
    settings
        .app_styles
        .style_for(&selected, app)
        .map_or(settings.mode, |applied| applied.style.mode_id())
}

/// The case without a microphone: what the speech model hears, then what the app makes of it.
fn write(
    engine: &Engine,
    case: &Case,
    mode: &ModeId,
    options: &Options,
) -> Result<serde_json::Value> {
    let (heard, stt_ms, audio_ms) = match &case.wav {
        Some(wav) => {
            let speech = options.speech.clone().map(ModelId::new);
            let heard = engine.transcribe_file(wav, speech.as_ref(), Some(&ModeId::raw()))?;
            (heard.raw_text, heard.timings.stt_ms, Some(heard.audio_ms))
        }
        None => (case.text.clone().unwrap_or_default(), None, None),
    };
    let run = engine.polish_text_for(&heard, Some(mode), options.wait_ms, case.app())?;
    Ok(json!({
        "heard": heard,
        "final": run.final_text,
        "used_llm": run.used_llm,
        "why_not": run.fallback_reason,
        "model_text": run.model_text,
        "audio_ms": audio_ms,
        "stt_ms": stt_ms,
        "polish_ms": run.total_ms,
    }))
}

/// The case as a dictation, from key down to the text on the pasteboard.
fn play(
    engine: &Engine,
    case: &Case,
    ends: &mpsc::Receiver<std::result::Result<HistoryEntry, String>>,
) -> Result<serde_json::Value> {
    let wav = case
        .wav
        .as_deref()
        .ok_or_else(|| InflectError::Io("--session needs a wav".to_owned()))?;
    while ends.try_recv().is_ok() {}
    engine.set_audio_wav(Some(wav))?;
    engine.begin_dictation(RecordingTrigger::Hold)?;
    let entry = ends
        .recv_timeout(SESSION_LIMIT)
        .map_err(|_| InflectError::Io("the dictation did not end".to_owned()))?
        .map_err(InflectError::Io)?;
    Ok(json!({
        "heard": entry.raw_text,
        "final": entry.final_text,
        "used_llm": entry.rewrite.as_ref().is_some_and(|r| r.outcome.fell_back().is_none()),
        "why_not": entry.rewrite.as_ref().and_then(|r| r.outcome.fell_back()),
        "audio_ms": entry.audio_ms,
        "stt_ms": entry.timings.stt_ms,
        "polish_ms": entry.timings.polish_ms,
        "release_ms": entry.timings.release_to_insert_ms,
    }))
}

/// The most memory the process has held, as Activity Monitor counts it.
#[cfg(target_os = "macos")]
fn peak_mb(pid: u32) -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: `info` is as large as RUSAGE_INFO_V4 asks for, and is read only on success.
    let info = unsafe {
        let status = libc::proc_pid_rusage(
            i32::try_from(pid).ok()?,
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr().cast(),
        );
        if status != 0 {
            return None;
        }
        info.assume_init()
    };
    Some(info.ri_lifetime_max_phys_footprint / (1024 * 1024))
}

#[cfg(not(target_os = "macos"))]
fn peak_mb(_pid: u32) -> Option<u64> {
    None
}
