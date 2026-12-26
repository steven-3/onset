mod apple;
mod auto;
mod delivery;
mod diagnostics;
mod failure;
mod field;
mod history;
mod kept;
pub(crate) mod learning;
mod lost_downloads;
mod management;
mod memory;
mod messages;
mod nearby;
mod own_voice;
mod pipeline;
mod rewrite;
mod style;

pub(crate) use messages::{EngineMsg, ObserverEvent, Reply};
pub(crate) use style::AppInFront;

use self::lost_downloads::{Download, LostDownload};
use crate::adapters::{EngineAdapters, LlmProviderFactory, ModelRepository};
use crate::history_store::HistoryStore;
use crate::log::{LogEvent, LogHandle, LogMode, LogSender, ModelLoadKind, open_log_handle};
use crate::settings_store::SettingsStore;
use crate::vocab_store::VocabStore;
use apple::AppleModel;
use failure::Fault;
use history::HistoryCmd;
use inflect_core::{
    Activation, AppContext, AppliedStyle, AudioDevice, AudioSource, DataPaths, DiagnosticsProcess,
    Effect, EngineObserver, EngineStatus, FrontApp, HotkeyListener, HotkeyState, HotkeyTapHooks,
    InflectError, LastDelivery, LastDictation, LlmProvider, Mode, ModeKind, ModePick,
    ModelCapabilities, ModelId, NotPastedReason, PermissionKind, PermissionState, Permissions,
    ProviderConfig, ReadinessSnapshot, RecordingTrigger, Result, Rewrite, SecretStore,
    SessionEvent, SessionId, SessionNotification, SessionState, Settings, SttEngine, SttInterrupt,
    SttOptions, SttStream, StyleChoice, TextInjector, Transcript, VocabEntry, transition,
};
use inflect_text::{OwnName, VocabMatcher};
use rewrite::By;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct StopCaptureCmd {
    discard: bool,
    /// Let the speaker finish the word they are saying first.
    hear_out: bool,
}

impl StopCaptureCmd {
    const DISCARD: Self = Self {
        discard: true,
        hear_out: false,
    };
}

struct CaptureOutput {
    audio: Box<dyn AudioSource>,
    samples: Vec<f32>,
    stream: Option<Box<dyn SttStream>>,
    /// Where somebody spoke in `samples`. `None` when nobody did.
    speech: Option<Range<usize>>,
    /// A loud sound in `samples` when nobody spoke, which may be a word that is all breath.
    sound: Option<Range<usize>>,
    /// The recognizer stream broke before the end. `samples` has everything all the same.
    stream_lost: bool,
}

struct ActiveCapture {
    session: SessionId,
    stop_tx: mpsc::Sender<StopCaptureCmd>,
    stream_tx: mpsc::Sender<Box<dyn SttStream>>,
    stream_requested: bool,
    handle: JoinHandle<CaptureOutput>,
}

pub(super) struct ActiveSessionMeta {
    pub(super) session: SessionId,
    /// The mode the dictation is written in: the selected one, until an app rule picks a style.
    pub(super) mode: Mode,
    /// The mode the user selected, which a rule's style gives way to when it is set aside.
    pub(super) selected: Mode,
    pub(super) style: StyleState,
    /// Auto was picked at key down (`EngineActor::follows_the_app`).
    pub(super) auto: bool,
    /// The app the style was chosen for, for the check at the paste, or while it is not chosen yet
    /// what is known of the app.
    /// Its title and its page go no further: neither is logged nor kept.
    pub(super) looked_at: Option<AppContext>,
    /// The words go to a mail app or a mail page, as far as the app was read.
    pub(super) to_mail: bool,
    /// Beside a rule's style, the selected mode's text, made by rules at release, for a paste
    /// the rule no longer holds for.
    pub(super) selected_text: Option<String>,
    /// How the rewrite went, for History. `None` until it ends, and in a mode rules alone write.
    pub(super) rewrite: Option<Rewrite>,
    pub(super) model: ModelId,
    pub(super) app: Option<AppContext>,
    /// Who kept typing private when the paste was refused, in words for the user.
    pub(super) blocked_by: Option<String>,
    /// The newest look at the app the words go to that ended (`SecureField::begin`).
    pub(super) look_read: u64,
    /// What the app was last told about the style.
    pub(super) told: Option<StyleChoice>,
    /// Everything heard up to the last pause, for a rewrite in another style.
    pub(super) heard: Option<String>,
    /// What the recognizer heard, once it is done.
    pub(super) transcript: Option<Transcript>,
    /// When the words were first written, which the time limit runs from.
    pub(super) writing_since: Option<Instant>,
    /// The words were written a second time because the paste found another app. That happens
    /// once.
    pub(super) written_again: bool,
    pub(super) last_delivery: Option<LastDelivery>,
    pub(super) last_deliver_ms: Option<u32>,
    pub(super) cancel_flag: Arc<AtomicBool>,
    pub(super) paste: Arc<PasteClaim>,
    /// Whether the words go to a field that takes secret text.
    pub(super) secure_field: Arc<field::SecureField>,
    /// The apps that ran at key down, once they are read.
    pub(super) app_names: nearby::AppNames,
    /// The names it may have, those of the window in front among them, once they are read. Gone
    /// with this session.
    pub(super) nearby: Arc<OnceLock<nearby::Around>>,
}

/// Where a dictation's style stands. With app styles off it is decided from the start, but for
/// Professional, which asks the app whether it takes a mail.
pub(super) enum StyleState {
    /// The app is being read. The selected mode applies until the style is known, and `ahead`
    /// keeps the text decoded ahead meanwhile, so its rewrite starts in the right style.
    Looking { ahead: Option<String> },
    /// The style a rule chose, or `None` when the selected mode applies.
    Decided(Option<AppliedStyle>),
}

impl StyleState {
    pub(super) fn applied(&self) -> Option<&AppliedStyle> {
        match self {
            Self::Decided(applied) => applied.as_ref(),
            Self::Looking { .. } => None,
        }
    }
}

/// Settles the race between a cancel and the paste. Whichever claims first wins. Once the text
/// has been handed to the target app a cancel is too late and the dictation ends as delivered.
#[derive(Default)]
pub(super) struct PasteClaim(AtomicU8);

impl PasteClaim {
    const OPEN: u8 = 0;
    const CANCELLED: u8 = 1;
    const PASTING: u8 = 2;

    /// The delivery thread calls this just before it hands the text over. `false` means the
    /// session was cancelled first.
    pub(super) fn begin_paste(&self) -> bool {
        self.0
            .compare_exchange(
                Self::OPEN,
                Self::PASTING,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_ok()
    }

    /// `false` means the paste began first.
    fn cancel(&self) -> bool {
        match self.0.compare_exchange(
            Self::OPEN,
            Self::CANCELLED,
            Ordering::SeqCst,
            Ordering::SeqCst,
        ) {
            Ok(_) => true,
            Err(seen) => seen == Self::CANCELLED,
        }
    }
}

struct PendingTranscribe {
    session: SessionId,
    captured: CaptureOutput,
    stt_opts: SttOptions,
    cancel_flag: Arc<AtomicBool>,
}

#[derive(PartialEq, Eq)]
enum LoopControl {
    Continue,
    Exit,
}

pub(crate) struct SpawnedRuntime {
    pub tx: mpsc::Sender<EngineMsg>,
    pub engine_thread: JoinHandle<()>,
    pub observer_thread: JoinHandle<()>,
    pub log_handle: LogHandle,
}

pub(crate) fn spawn_runtime(
    paths: DataPaths,
    adapters: EngineAdapters,
    log_mode: LogMode,
) -> Result<SpawnedRuntime> {
    let settings_store = SettingsStore::new(paths.settings_path());
    let settings = settings_store.load()?;
    let history_store =
        HistoryStore::new(paths.history_path()).migrating_from(paths.legacy_history_path());
    let vocab_store = VocabStore::new(paths.vocab_path());
    let vocab_entries = vocab_store.list().unwrap_or_default();
    let vocab_matcher = Arc::new(management::matcher(&vocab_entries, &vocab_store));
    let log_handle = open_log_handle(paths.log_path(), log_mode)
        .map_err(|err| InflectError::Io(format!("spawn log thread: {err}")))?;

    let (tx, rx) = mpsc::channel::<EngineMsg>();
    let history = history::HistoryWorker::spawn(
        history_store,
        settings.history,
        tx.clone(),
        log_handle.sender.clone(),
        [paths.root().to_path_buf(), paths.local_root().to_path_buf()],
    )?;
    let (obs_tx, obs_rx) = mpsc::channel::<(Arc<dyn EngineObserver>, ObserverEvent)>();

    let observer_thread = thread::Builder::new()
        .name("inflect-observer".to_owned())
        .spawn(move || {
            while let Ok((observer, event)) = obs_rx.recv() {
                match event {
                    ObserverEvent::Status(status) => observer.on_status_changed(status),
                    ObserverEvent::AudioLevel(level) => observer.on_audio_level(level),
                    ObserverEvent::PartialText(text) => observer.on_partial_text(text),
                    ObserverEvent::DictationFinished(entry) => {
                        observer.on_dictation_finished(entry)
                    }
                    ObserverEvent::DictationSaved(entry) => observer.on_dictation_saved(entry),
                    ObserverEvent::DictationUnsaved(entry) => observer.on_dictation_unsaved(entry),
                    ObserverEvent::StyleChosen(choice) => observer.on_style_chosen(choice),
                    ObserverEvent::WordLearned(word) => observer.on_word_learned(word),
                    ObserverEvent::DownloadProgress(progress) => {
                        observer.on_download_progress(progress)
                    }
                    ObserverEvent::Error(err) => observer.on_error(err),
                }
            }
        })
        .map_err(|err| InflectError::Io(format!("spawn observer thread: {err}")))?;

    let audio_requires_mic_permission = adapters.audio.requires_microphone_permission();
    let (preloaded_model, preloaded_caps, observed_capabilities) = if adapters.stt.is_loaded() {
        let caps = adapters.stt.capabilities();
        let mut observed = HashMap::new();
        if let Some(id) = settings.speech_model.clone() {
            observed.insert(id.clone(), caps);
            (Some(id), Some(caps), observed)
        } else {
            (None, Some(caps), observed)
        }
    } else {
        (None, None, HashMap::new())
    };
    let interrupter = adapters.stt.interrupter();
    let stt = Arc::new(Mutex::new(adapters.stt));
    let kept = kept::KeptWorker::spawn(
        stt.clone(),
        interrupter.clone(),
        tx.clone(),
        log_handle.sender.clone(),
    )?;
    let front_app: Arc<dyn FrontApp> = Arc::from(adapters.front_app);
    let actor = EngineActor {
        self_tx: tx.clone(),
        obs_tx,
        settings,
        computer_language: inflect_platform::first_language(),
        session: SessionState::Idle,
        next_session: SessionId(1),
        active_meta: None,
        active_capture: None,
        captured_for_transcribe: None,
        pending_transcribe: None,
        rewriting: None,
        next_request_id: 1,
        kept,
        cancelled_in_flight: HashMap::new(),
        interrupter,
        loaded_model: preloaded_model,
        loaded_capabilities: preloaded_caps,
        observed_capabilities,
        model_load_in_flight: None,
        speech_loads: failure::SpeechLoads::default(),
        told_on_failure: None,
        warmed_model_paths: HashSet::new(),
        warm_up_in_flight: HashSet::new(),
        warm_up_threads: Vec::new(),
        cached_local_llm: None,
        cached_remote_llm: None,
        apple: AppleModel::default(),
        llm_threads: Vec::new(),
        delivery_warmed: false,
        idle_unload_at: None,
        memory: memory::Memory::watch(adapters.memory.as_ref(), tx.clone()),
        own_voice: own_voice::OwnVoice::default(),
        writer_loaded: false,
        writer_ms_per_word: None,
        hotkey_started: false,
        hotkey_generation: 0,
        hotkey_state: HotkeyState::NotStarted,
        hotkey_first_event_logged: Arc::new(AtomicBool::new(false)),
        process: log_mode.process(),
        last_readiness: None,
        last_dictation: None,
        home_root: paths.root().to_path_buf(),
        local_root: paths.local_root().to_path_buf(),
        log: log_handle.sender.clone(),
        observer: None,
        last_emitted_status: None,
        cached_devices: None,
        active_downloads: HashMap::new(),
        lost_downloads: HashMap::new(),
        vocab_entries,
        vocab_matcher,
        own_name: rewrite::read_own_name(&front_app),
        learning: learning::Learning::default(),
        settings_store,
        history,
        vocab_store,
        audio: Some(adapters.audio),
        audio_requires_mic_permission,
        microphone_granted: Cell::new(false),
        stt,
        hotkey: adapters.hotkey,
        injector: Arc::from(adapters.injector),
        permissions: Arc::from(adapters.permissions),
        front_app,
        front: None,
        secrets: Arc::from(adapters.secrets),
        llm_factory: adapters.llm_factory,
        models: adapters.models,
    };

    let engine_thread = thread::Builder::new()
        .name("inflect-engine".to_owned())
        .spawn(move || actor.run(rx))
        .map_err(|err| InflectError::Io(format!("spawn engine thread: {err}")))?;

    Ok(SpawnedRuntime {
        tx,
        engine_thread,
        observer_thread,
        log_handle,
    })
}

struct EngineActor {
    self_tx: mpsc::Sender<EngineMsg>,
    obs_tx: mpsc::Sender<(Arc<dyn EngineObserver>, ObserverEvent)>,
    settings: Settings,
    /// This computer's first language when Onset started, as a tag such as `en-US`.
    computer_language: Option<String>,
    session: SessionState,
    next_session: SessionId,
    active_meta: Option<ActiveSessionMeta>,
    active_capture: Option<ActiveCapture>,
    captured_for_transcribe: Option<(SessionId, CaptureOutput)>,
    pending_transcribe: Option<PendingTranscribe>,
    /// What the language model makes of the dictation under way.
    rewriting: Option<rewrite::Rewriting>,
    next_request_id: u64,
    /// Dictations that were cancelled or failed, on their way into History.
    kept: kept::KeptWorker,
    /// Dictations cancelled while their transcription ran, waiting for its end.
    cancelled_in_flight: HashMap<SessionId, (kept::KeptContext, u64)>,
    /// Ends the recognizer pass that a cancel leaves running. `None` when it cannot.
    interrupter: Option<Arc<dyn SttInterrupt>>,
    loaded_model: Option<ModelId>,
    loaded_capabilities: Option<ModelCapabilities>,
    observed_capabilities: HashMap<ModelId, ModelCapabilities>,
    model_load_in_flight: Option<ModelId>,
    /// Audio that waits for a model starts one more load after one that failed, then waits for
    /// one that a dictation or a model pick starts, so a broken model is not loaded for ever.
    speech_loads: failure::SpeechLoads,
    /// What the user reads about the failure being handled, in place of the error itself.
    told_on_failure: Option<InflectError>,
    warmed_model_paths: HashSet<PathBuf>,
    warm_up_in_flight: HashSet<PathBuf>,
    warm_up_threads: Vec<JoinHandle<()>>,
    cached_local_llm: Option<(ProviderConfig, Arc<dyn LlmProvider>)>,
    cached_remote_llm: Option<(ProviderConfig, Arc<dyn LlmProvider>)>,
    apple: AppleModel,
    llm_threads: Vec<JoinHandle<()>>,
    delivery_warmed: bool,
    idle_unload_at: Option<Instant>,
    memory: memory::Memory,
    own_voice: own_voice::OwnVoice,
    /// The installed language model's helper has loaded it.
    writer_loaded: bool,
    /// How long the installed model last took for a word, its reading included.
    writer_ms_per_word: Option<f32>,
    hotkey_started: bool,
    hotkey_generation: u64,
    hotkey_state: HotkeyState,
    hotkey_first_event_logged: Arc<AtomicBool>,
    process: DiagnosticsProcess,
    last_readiness: Option<ReadinessSnapshot>,
    last_dictation: Option<LastDictation>,
    home_root: PathBuf,
    local_root: PathBuf,
    log: LogSender,
    observer: Option<Arc<dyn EngineObserver>>,
    last_emitted_status: Option<EngineStatus>,
    cached_devices: Option<Vec<AudioDevice>>,
    active_downloads: HashMap<ModelId, Download>,
    lost_downloads: HashMap<ModelId, LostDownload>,
    vocab_entries: Vec<VocabEntry>,
    vocab_matcher: Arc<VocabMatcher>,
    /// The name on the account, read once in the background, to spell it right under a mail.
    own_name: Arc<OnceLock<Option<OwnName>>>,
    /// Corrections the user makes in the text field after a paste.
    learning: learning::Learning,
    settings_store: SettingsStore,
    history: history::HistoryWorker,
    vocab_store: VocabStore,
    audio: Option<Box<dyn AudioSource>>,
    audio_requires_mic_permission: bool,
    /// The last answer about the microphone was yes. A key press trusts it, see
    /// `ask_for_microphone_again`.
    microphone_granted: Cell<bool>,
    stt: Arc<Mutex<Box<dyn SttEngine>>>,
    hotkey: Box<dyn HotkeyListener>,
    injector: Arc<dyn TextInjector>,
    permissions: Arc<dyn Permissions>,
    front_app: Arc<dyn FrontApp>,
    /// The app the shell last saw come to the front, when it tells.
    front: Option<style::AppInFront>,
    secrets: Arc<dyn SecretStore>,
    llm_factory: Arc<dyn LlmProviderFactory>,
    models: Arc<dyn ModelRepository>,
}

impl EngineActor {
    fn run(mut self, rx: mpsc::Receiver<EngineMsg>) {
        self.emit_launch_readiness();
        self.refresh_own_voice();
        loop {
            let msg = match self.next_deadline() {
                None => match rx.recv() {
                    Ok(msg) => Some(msg),
                    Err(_) => break,
                },
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        None
                    } else {
                        match rx.recv_timeout(deadline - now) {
                            Ok(msg) => Some(msg),
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                }
            };

            if let Some(EngineMsg::Shutdown { reply }) = msg {
                self.finish_dictations_before_quitting(&rx);
                self.teardown();
                let _ = reply.send(Ok(()));
                break;
            }
            if let Some(msg) = msg
                && self.handle_msg(msg) == LoopControl::Exit
            {
                break;
            }
            self.process_deadlines();
        }
        self.teardown();
    }

    fn next_deadline(&self) -> Option<Instant> {
        let polish_dl = self.rewriting.as_ref().and_then(|r| r.deadline());
        let idle_dl = self.idle_unload_at;
        [polish_dl, idle_dl, self.next_lost_download()]
            .into_iter()
            .flatten()
            .min()
    }

    fn process_deadlines(&mut self) {
        let now = Instant::now();

        let time_is_up = self
            .rewriting
            .as_ref()
            .and_then(|r| r.deadline())
            .is_some_and(|deadline| now >= deadline);
        if time_is_up {
            self.finish_rewriting();
        }

        if self.idle_unload_at.is_some_and(|at| now >= at) {
            self.idle_time_is_up();
        }

        self.take_up_lost_downloads(now);
    }

    fn teardown(&mut self) {
        if self.hotkey_started {
            let _ = self.hotkey.stop();
            self.hotkey_started = false;
            self.hotkey_generation = self.hotkey_generation.wrapping_add(1);
            self.hotkey_state = HotkeyState::NotStarted;
            self.log
                .emit(LogEvent::HotkeyTapStopped { at_ms: epoch_ms() });
        }
        self.hotkey.set_tap_hooks(HotkeyTapHooks::default());
        self.learning.stop();
        self.cancel_active_session_internal();
        self.pending_transcribe = None;
        self.cancel_rewriting();
        self.captured_for_transcribe = None;
        self.cancelled_in_flight.clear();
        self.kept.shut_down();
        self.lost_downloads.clear();
        for download in self.active_downloads.values() {
            download.cancel.cancel();
        }
        self.active_downloads.clear();
        if let Some(capture) = self.active_capture.take() {
            let _ = capture.stop_tx.send(StopCaptureCmd::DISCARD);
            if let Ok(output) = capture.handle.join() {
                self.audio = Some(output.audio);
            }
        }
        if let Some(audio) = self.audio.as_mut() {
            audio.disarm();
        }
        let llm_provider = self.cached_local_llm.take();
        self.cached_remote_llm = None;
        if let Some((_, provider)) = &llm_provider {
            provider.unload();
        }
        if let Some(apple) = self.apple.take() {
            apple.unload();
        }
        for handle in self.llm_threads.drain(..) {
            let _ = handle.join();
        }
        if let Some((cfg, provider)) = llm_provider {
            provider.unload();
            self.log_model_unloaded(ModelLoadKind::Llm, Some(cfg.id.to_string()), "shutdown");
        }
        for handle in self.warm_up_threads.drain(..) {
            let _ = handle.join();
        }
        // A kept pass that never ended still holds the recognizer. Its helper was stopped, and
        // goes when the last handle on it does.
        if let Ok(mut stt) = self.stt.try_lock() {
            stt.unload();
        }
        if let Some(id) = self.loaded_model.take() {
            self.log_model_unloaded(ModelLoadKind::Speech, Some(id.to_string()), "shutdown");
        }
        self.loaded_capabilities = None;
        self.idle_unload_at = None;
        self.history.shut_down();
        self.log.shutdown();
    }

    fn handle_msg(&mut self, msg: EngineMsg) -> LoopControl {
        match msg {
            EngineMsg::Start { reply } => {
                let res = self.start_hotkey();
                self.emit_status_if_changed();
                let _ = reply.send(res);
                self.load_ahead();
                self.go_on_with_own_voice();
            }
            EngineMsg::Stop { reply } => {
                let res = self.stop_hotkey_and_cancel();
                let _ = reply.send(res);
            }
            EngineMsg::StopIfNothingWaits { reply } => {
                let _ = reply.send(self.stop_if_nothing_waits());
            }
            EngineMsg::EnsureHotkeyActive { reply } => {
                let _ = reply.send(self.ensure_hotkey_active());
            }
            EngineMsg::Shutdown { reply } => {
                self.teardown();
                let _ = reply.send(Ok(()));
                return LoopControl::Exit;
            }
            EngineMsg::Status { reply } => {
                let _ = reply.send(self.compute_status());
            }
            EngineMsg::Diagnostics { reply } => {
                let _ = reply.send(self.compute_diagnostics());
            }
            EngineMsg::LogHotkeyArmState { state, reason } => {
                self.log_hotkey_arm_state(state, reason);
            }
            EngineMsg::LogUpdate {
                step,
                version,
                reason,
            } => {
                self.log_update(step, version, reason);
            }
            EngineMsg::SpeechModelFailed { reply } => {
                let _ = reply.send(self.speech_model_failed());
            }
            EngineMsg::LoadSpeechModel { reply } => self.load_speech_model_for(reply),
            EngineMsg::IsModelLoaded { reply } => {
                let _ = reply.send(self.loaded_model.is_some());
            }
            EngineMsg::SpeechCapabilities { reply } => {
                let _ = reply.send(self.compute_speech_capabilities());
            }
            EngineMsg::HelperPids { reply } => {
                let _ = reply.send(self.compute_helper_pids());
            }
            EngineMsg::UnloadModels { reply } => {
                let _ = reply.send(self.unload_models());
            }
            EngineMsg::SetAudioWav { path, reply } => {
                let _ = reply.send(self.set_audio_wav(path));
            }
            EngineMsg::SetObserver { observer, reply } => {
                self.observer = observer;
                let _ = reply.send(());
            }
            EngineMsg::GetSettings { reply } => {
                let _ = reply.send(self.settings.clone());
            }
            EngineMsg::AutoHere { reply } => self.auto_here(reply),
            EngineMsg::UpdateSettings { settings, reply } => {
                let res = self.update_settings(settings);
                let _ = reply.send(res);
            }
            EngineMsg::ListModes { reply } => {
                let _ = reply.send(self.settings.modes.clone());
            }
            EngineMsg::CreateMode { mode, reply } => {
                let _ = reply.send(self.create_mode(mode));
            }
            EngineMsg::UpdateMode { mode, reply } => {
                let _ = reply.send(self.update_mode(mode));
            }
            EngineMsg::DeleteMode { id, reply } => {
                let _ = reply.send(self.delete_mode(&id));
            }
            EngineMsg::ListVocab { reply } => {
                let res = self.vocab_store.list();
                if let Ok(entries) = &res {
                    self.set_vocab_cache(entries.clone());
                }
                let _ = reply.send(res);
            }
            EngineMsg::CreateVocab { entry, reply } => {
                let _ = reply.send(self.create_vocab(entry));
            }
            EngineMsg::UpdateVocab { entry, reply } => {
                let _ = reply.send(self.update_vocab(entry));
            }
            EngineMsg::DeleteVocab { id, reply } => {
                let _ = reply.send(self.delete_vocab(&id));
            }
            EngineMsg::LearnFromCorrection {
                final_text,
                edited_text,
                reply,
            } => {
                let _ = reply.send(self.learn_from_correction(&final_text, &edited_text));
            }
            EngineMsg::CorrectionNoticed(correction) => self.correction_noticed(correction),
            EngineMsg::FieldLeft { watch } => self.field_left(watch),
            EngineMsg::UndoLearned { word, reply } => {
                let _ = reply.send(self.undo_learned(&word));
            }
            EngineMsg::QueryHistory { query, reply } => {
                self.history.send(HistoryCmd::Query { query, reply });
            }
            EngineMsg::GetHistoryEntry { id, reply } => {
                self.history.send(HistoryCmd::Get { id, reply });
            }
            EngineMsg::DeleteHistoryEntry { id, reply } => {
                self.history.send(HistoryCmd::Delete { id, reply });
            }
            EngineMsg::ClearHistory { reply } => {
                self.forget_kept_dictations("history_cleared");
                self.history.send(HistoryCmd::Clear { reply });
            }
            EngineMsg::HistorySaved { entry, result } => self.history_saved(*entry, result),
            EngineMsg::KeptReady { entry, generation } => self.kept_ready(*entry, generation),
            EngineMsg::KeptIdle => self.rearm_idle_unload(),
            EngineMsg::KeptNeedsModel => self.kept_needs_model(),
            EngineMsg::SetHistoryPaused { paused, reply } => {
                let mut next = self.settings.clone();
                next.history.enabled = !paused;
                let _ = reply.send(self.update_settings(next));
            }
            EngineMsg::ListModels { reply } => {
                let _ = reply.send(self.list_models());
            }
            EngineMsg::CatalogModels { reply } => {
                let _ = reply.send(self.catalog_models());
            }
            EngineMsg::InstalledModels { reply } => {
                let _ = reply.send(self.installed_models());
            }
            EngineMsg::StartModelDownload { id, reply } => {
                let _ = reply.send(self.start_model_download(id));
            }
            EngineMsg::StartModelSpecDownload { spec, reply } => {
                let _ = reply.send(self.start_model_spec_download(spec));
            }
            EngineMsg::CancelModelDownload { id, reply } => {
                let _ = reply.send(self.cancel_model_download(&id));
            }
            EngineMsg::DeleteModel { id, reply } => {
                let _ = reply.send(self.delete_model(&id));
            }
            EngineMsg::ImportLocalModel { path, kind, reply } => {
                let res = self.models.import_local(&path, kind);
                if res.is_ok() {
                    self.emit_status_if_changed();
                }
                let _ = reply.send(res);
            }
            EngineMsg::ModelDiskUsage { reply } => {
                let _ = reply.send(self.models.disk_usage());
            }
            EngineMsg::LookupHuggingFaceModel { url_or_ref, reply } => {
                self.spawn_lookup_huggingface(url_or_ref, reply);
            }
            EngineMsg::SearchHuggingFaceModels {
                query,
                limit,
                reply,
            } => {
                self.spawn_search_huggingface(query, limit, reply);
            }
            EngineMsg::InspectHuggingFaceCandidate { candidate, reply } => {
                self.spawn_inspect_huggingface(candidate, reply);
            }
            EngineMsg::AddHuggingFaceModel {
                url_or_ref,
                kind,
                reply,
            } => {
                self.spawn_add_huggingface_model(url_or_ref, kind, reply);
            }
            EngineMsg::SelectModel { id, reply } => {
                let _ = reply.send(self.select_model(&id));
            }
            EngineMsg::GetModelRepository { reply } => {
                let _ = reply.send(Ok(self.models.clone()));
            }
            EngineMsg::ListProviders { reply } => {
                let _ = reply.send(self.settings.providers.clone());
            }
            EngineMsg::CreateProvider { config, reply } => {
                let _ = reply.send(self.create_provider(config));
            }
            EngineMsg::UpdateProvider { config, reply } => {
                let _ = reply.send(self.update_provider(config));
            }
            EngineMsg::DeleteProvider { id, reply } => {
                let _ = reply.send(self.delete_provider(&id));
            }
            EngineMsg::TestProvider { id, reply } => {
                self.spawn_test_provider(&id, reply);
            }
            EngineMsg::SetProviderApiKey {
                key_ref,
                secret,
                reply,
            } => {
                let _ = reply.send(self.secrets.set(&key_ref, &secret));
            }
            EngineMsg::DeleteProviderApiKey { key_ref, reply } => {
                let _ = reply.send(self.secrets.delete(&key_ref));
            }
            EngineMsg::HasProviderApiKey { key_ref, reply } => {
                let _ = reply.send(self.secrets.get(&key_ref).map(|v| v.is_some()));
            }
            EngineMsg::CheckPermission { kind, reply } => {
                let (states, _) = self.maybe_log_readiness_change();
                let _ = reply.send(states.get(kind));
            }
            EngineMsg::Access { reply } => {
                let (states, _) = self.maybe_log_readiness_change();
                self.microphone_granted
                    .set(states.microphone == PermissionState::Granted);
                let _ = reply.send((states, self.status_with(|| states.microphone)));
            }
            EngineMsg::RequestPermission { kind, reply } => {
                let res = self.permissions.request(kind);
                self.maybe_log_readiness_change();
                self.emit_status_if_changed();
                let _ = reply.send(res);
            }
            EngineMsg::OpenPermissionSettings { kind, reply } => {
                let _ = reply.send(self.permissions.open_settings(kind));
            }
            EngineMsg::ListMicrophones { reply } => {
                let res = match &self.audio {
                    Some(audio) => {
                        let out = audio.list_devices();
                        if let Ok(devs) = &out {
                            self.cached_devices = Some(devs.clone());
                        }
                        out
                    }
                    None => Ok(self.cached_devices.clone().unwrap_or_default()),
                };
                let _ = reply.send(res);
            }
            EngineMsg::BeginDictation { trigger, reply } => {
                let _ = reply.send(self.begin_dictation(trigger));
            }
            EngineMsg::EndDictation { reply } => {
                let _ = reply.send(self.end_dictation());
            }
            EngineMsg::CancelDictation { reply } => {
                if self.cancel_active_session_internal() {
                    self.end_cancelled_dictation();
                }
                let _ = reply.send(Ok(()));
            }
            EngineMsg::TranscribeFile {
                wav_path,
                model,
                mode,
                reply,
            } => {
                self.spawn_transcribe_file(wav_path, model, mode, reply);
            }
            EngineMsg::PolishText {
                text,
                mode,
                timeout_ms,
                app,
                reply,
            } => {
                self.spawn_polish_text(text, mode, timeout_ms, app, reply);
            }
            EngineMsg::Hotkey { generation, event } => self.handle_hotkey_event(generation, event),
            EngineMsg::FirstAudioSample { session, at_ms } => {
                self.apply_session_event(SessionEvent::FirstAudioSample { session, at_ms });
            }
            EngineMsg::PumpAudioLevel { session, level } => {
                if self.session.session_id() == Some(session) {
                    self.emit_observer(ObserverEvent::AudioLevel(level));
                }
            }
            EngineMsg::PumpPartialText { session, text } => {
                if self.session.session_id() == Some(session) {
                    self.emit_observer(ObserverEvent::PartialText(text));
                }
            }
            EngineMsg::PumpAheadText { session, text } => {
                self.handle_pump_ahead_text(session, text);
            }
            EngineMsg::RewriteAnswer {
                session,
                id,
                answer,
            } => self.handle_rewrite_answer(session, id, answer),
            EngineMsg::AppleModelMissing => self.handle_apple_model_missing(),
            EngineMsg::CaptureFailed { session, error } => {
                self.fail_dictation(session, Fault::Capture, error, None);
            }
            EngineMsg::StreamLost { session, error } => {
                self.log_observer_error(&error);
                if matches!(self.session, SessionState::Recording { session: s, .. } if s == session)
                {
                    // Starts the helper again when it died. The whole recording is transcribed
                    // once the key is released.
                    self.execute_warm_model();
                }
            }
            EngineMsg::AudioSourceExhausted { session, at_ms } => {
                if self.session.session_id() == Some(session) {
                    self.end_dictation_at(at_ms);
                }
            }
            EngineMsg::ModelLoaded {
                model_id,
                load_ms,
                result,
            } => {
                self.handle_model_loaded(model_id, load_ms, result);
            }
            EngineMsg::WarmUpFinished { path, ok } => {
                self.warm_up_in_flight.remove(&path);
                if ok {
                    self.warmed_model_paths.insert(path);
                }
                self.warm_up_threads.retain(|h| !h.is_finished());
            }
            EngineMsg::SpeechModelInstalled { installed } => {
                self.schedule_speech_warm_up(&installed);
                self.emit_status_if_changed();
            }
            EngineMsg::TranscriptDone {
                session,
                result,
                unheard,
            } => {
                if self.session.session_id() != Some(session) {
                    self.cancelled_transcript_done(session, result, unheard);
                    return LoopControl::Continue;
                }
                let result = match (&unheard, result) {
                    (Some(_), Ok(_)) => Err(InflectError::Stt(
                        "transcription was interrupted".to_owned(),
                    )),
                    (_, result) => result,
                };
                match result {
                    Ok(transcript) => {
                        self.apply_session_event(SessionEvent::TranscriptReady {
                            session,
                            transcript,
                        });
                    }
                    Err(error) => {
                        self.fail_dictation(session, Fault::Recognizer, error, unheard);
                    }
                }
            }
            EngineMsg::DeliverDone {
                session,
                result,
                delivery,
                pasted,
                app,
                set_aside,
                fallback_error,
                deliver_ms,
                at_ms,
            } => {
                if self.session.session_id() != Some(session) {
                    return LoopControl::Continue;
                }
                if let Some(reason) = set_aside
                    && let Some(text) = self.set_style_aside(session, reason)
                {
                    self.apply_session_event(SessionEvent::Restyled { session, text });
                }
                let watched = pasted
                    .filter(|_| self.may_learn_from(session))
                    .zip(app.clone())
                    .filter(|(_, app)| !app.is_secure_field)
                    .map(|(pasted, app)| (pasted, app, self.said_in_this_dictation()));
                if let Some(meta) = self.active_meta.as_mut()
                    && meta.session == session
                {
                    meta.last_delivery = Some(delivery);
                    meta.last_deliver_ms = Some(deliver_ms);
                    if matches!(result, Err((NotPastedReason::SecureField, _))) {
                        let field = app.as_ref().and_then(AppContext::secret_field);
                        meta.blocked_by = field.and_then(|field| field.blocked_by);
                    }
                    // History keeps the app. A window title can hold the page and the address.
                    meta.app = app.map(|app| AppContext {
                        window_title: None,
                        page: None,
                        ..app
                    });
                }
                if let Some(err) = fallback_error {
                    self.emit_observer(ObserverEvent::Error(err));
                }
                match result {
                    Ok(()) => {
                        self.apply_session_event(SessionEvent::Delivered {
                            session,
                            at_ms,
                            deliver_ms,
                        });
                    }
                    Err((reason, error)) => {
                        if reason == NotPastedReason::SecureField {
                            self.told_on_failure = Some(self.refused(session));
                        }
                        self.apply_session_event(SessionEvent::NotDelivered {
                            session,
                            reason,
                            error,
                        });
                    }
                }
                if let Some((pasted, app, said)) = watched {
                    self.watch_pasted(app, pasted, said);
                }
            }
            EngineMsg::DownloadProgressUpdate { progress } => {
                self.download_progressed(&progress);
                self.emit_observer(ObserverEvent::DownloadProgress(progress));
            }
            EngineMsg::DownloadFinished {
                model_id,
                cancelled,
                result,
            } => self.handle_download_finished(model_id, cancelled, result),
            EngineMsg::ExternalModelLoaded {
                model_id,
                load_ms,
                capabilities,
            } => {
                self.log_model_loaded(
                    ModelLoadKind::Speech,
                    Some(model_id.to_string()),
                    Some(load_ms),
                );
                self.loaded_model = Some(model_id.clone());
                self.speech_loads.succeeded();
                self.kept.set_model(Some(model_id.clone()));
                self.loaded_capabilities = Some(capabilities);
                self.observed_capabilities.insert(model_id, capabilities);
                self.rearm_idle_unload();
                self.emit_status_if_changed();
            }
            EngineMsg::RecordVocabHits { ids } => {
                self.record_vocab_hits(&ids);
            }
            EngineMsg::WarmLocalLlm => self.warm_for_dictation(),
            EngineMsg::AppLooked {
                session,
                look,
                app,
                asking_again,
            } => self.app_looked(session, look, app, asking_again),
            EngineMsg::OtherAppAtPaste { session, look, app } => {
                self.other_app_at_paste(session, look, app);
            }
            EngineMsg::MemoryPressure(pressure) => self.memory_pressure_changed(pressure),
            EngineMsg::WriterLoaded { by: By::Apple } => {
                self.apple.loaded = self.apple.is_in_use();
            }
            EngineMsg::WriterLoaded { .. } => self.writer_loaded = self.cached_local_llm.is_some(),
            EngineMsg::AppInFront { app } => self.app_came_to_front(app),
            EngineMsg::MicrophoneAnswer { session, answer } => {
                self.microphone_answered(session, answer);
            }
            EngineMsg::AttachStream { session } => {
                let recording = matches!(self.session, SessionState::Recording { session: s, .. } if s == session);
                if recording && self.loaded_model.is_some() && self.model_load_in_flight.is_none() {
                    self.attach_stream_to_running_capture(session);
                }
            }
        }
        LoopControl::Continue
    }

    fn compute_status(&self) -> EngineStatus {
        self.status_with(|| self.ask_for_microphone())
    }

    /// The status, asking `microphone` for that permission only when the answer matters.
    fn status_with(&self, microphone: impl FnOnce() -> PermissionState) -> EngineStatus {
        match &self.session {
            SessionState::Recording { trigger, .. } => {
                EngineStatus::Recording { trigger: *trigger }
            }
            SessionState::Transcribing { .. } => EngineStatus::Transcribing,
            SessionState::Polishing { .. } => EngineStatus::Polishing,
            SessionState::Delivering { .. } => EngineStatus::Delivering,
            SessionState::Idle => {
                if let Some(loading) = &self.model_load_in_flight {
                    return EngineStatus::LoadingModel(loading.clone());
                }
                if self.audio_requires_mic_permission {
                    let mic = microphone();
                    if mic == PermissionState::Denied {
                        return EngineStatus::NeedsPermission(PermissionKind::Microphone);
                    }
                    if !self.has_configured_speech_model() {
                        return EngineStatus::NoModel;
                    }
                    if mic == PermissionState::NotDetermined {
                        return EngineStatus::NeedsPermission(PermissionKind::Microphone);
                    }
                } else if !self.has_configured_speech_model() {
                    return EngineStatus::NoModel;
                }
                EngineStatus::Ready
            }
        }
    }

    fn has_configured_speech_model(&self) -> bool {
        if let Some(id) = &self.settings.speech_model {
            if self.loaded_model.as_ref() == Some(id) {
                return true;
            }
            return matches!(self.models.find_installed(id), Ok(Some(_)));
        }
        matches!(self.resolve_speech_model(), Ok(Some(_)))
    }

    pub(super) fn emit_observer(&self, event: ObserverEvent) {
        if let ObserverEvent::Error(err) = &event {
            self.log_observer_error(err);
        }
        self.tell(event);
    }

    fn tell(&self, event: ObserverEvent) {
        if let Some(observer) = self.observer.clone() {
            let _ = self.obs_tx.send((observer, event));
        }
    }

    pub(super) fn emit_status_if_changed(&mut self) {
        self.tell_status(self.compute_status());
    }

    /// The same for the steps of a dictation. Each has asked about the microphone when it
    /// started, so a yes still holds, and the app does not wait for macOS to say it again.
    fn emit_status_of_dictation(&mut self) {
        self.tell_status(self.status_with(|| {
            if self.microphone_granted.get() {
                PermissionState::Granted
            } else {
                self.ask_for_microphone()
            }
        }));
    }

    fn tell_status(&mut self, status: EngineStatus) {
        if self.last_emitted_status.as_ref() != Some(&status) {
            self.last_emitted_status = Some(status.clone());
            self.emit_observer(ObserverEvent::Status(status));
        }
    }

    pub(super) fn allocate_session_id(&mut self) -> SessionId {
        let id = self.next_session;
        self.next_session = self.next_session.next();
        id
    }

    fn ask_for_microphone(&self) -> PermissionState {
        let answer = self.permissions.check(PermissionKind::Microphone);
        self.microphone_granted
            .set(answer == PermissionState::Granted);
        answer
    }

    /// Asks beside the capture that just started. macOS takes 10 to 25 ms to answer, and
    /// nobody should lose the start of a word to a question that is nearly always a yes.
    fn ask_for_microphone_again(&self, session: SessionId) {
        if !self.audio_requires_mic_permission {
            return;
        }
        let permissions = self.permissions.clone();
        let engine = self.self_tx.clone();
        let asked = thread::Builder::new()
            .name("inflect-ask-mic".to_owned())
            .spawn(move || {
                let answer = permissions.check(PermissionKind::Microphone);
                let _ = engine.send(EngineMsg::MicrophoneAnswer { session, answer });
            });
        if asked.is_err() {
            self.microphone_granted.set(false);
        }
    }

    fn microphone_answered(&mut self, session: SessionId, answer: PermissionState) {
        self.microphone_granted
            .set(answer == PermissionState::Granted);
        if answer != PermissionState::Denied {
            return;
        }
        if matches!(self.session, SessionState::Recording { session: s, .. } if s == session) {
            let error = InflectError::Permission(PermissionKind::Microphone);
            self.fail_dictation(session, failure::Fault::Capture, error, None);
        } else {
            self.emit_status_if_changed();
        }
    }

    pub(super) fn preflight_for_dictation(&mut self) -> Result<ModelId> {
        if self.audio_requires_mic_permission
            && !self.microphone_granted.get()
            && self.ask_for_microphone() == PermissionState::Denied
        {
            return Err(InflectError::Permission(PermissionKind::Microphone));
        }
        if let Some(model_id) = self.settings.speech_model.clone() {
            if self.loaded_model.as_ref() != Some(&model_id) {
                match self.models.find_installed(&model_id) {
                    Ok(Some(_)) => {}
                    Ok(None) => return Err(InflectError::NoModel),
                    Err(err) => return Err(err),
                }
            }
            return Ok(model_id);
        }
        match self.resolve_speech_model()? {
            Some(installed) => Ok(installed.spec.id),
            None => Err(InflectError::NoModel),
        }
    }

    fn begin_dictation(&mut self, trigger: RecordingTrigger) -> Result<()> {
        if self.session != SessionState::Idle {
            return Ok(());
        }
        // Who calls this gets the refusal as the answer.
        self.microphone_granted.set(false);
        let model_id = match self.preflight_for_dictation() {
            Ok(id) => id,
            Err(err) => {
                self.emit_observer(ObserverEvent::Error(err.clone()));
                self.emit_status_if_changed();
                return Err(err);
            }
        };
        let session = self.allocate_session_id();
        self.begin_session_meta(session, model_id);
        let at_ms = epoch_ms();
        let event = match trigger {
            RecordingTrigger::Hold => SessionEvent::HotkeyDown {
                session,
                at_ms,
                activation: Activation::Hold,
            },
            RecordingTrigger::HandsFree => SessionEvent::HotkeyDoubleTap {
                session,
                at_ms,
                activation: Activation::Toggle,
            },
        };
        self.apply_session_event(event);
        Ok(())
    }

    fn end_dictation(&mut self) -> Result<()> {
        self.end_dictation_at(epoch_ms());
        Ok(())
    }

    pub(super) fn end_dictation_at(&mut self, at_ms: u64) {
        match self.session {
            SessionState::Recording {
                trigger: RecordingTrigger::Hold,
                ..
            } => {
                self.apply_session_event(SessionEvent::HotkeyUp { at_ms });
            }
            SessionState::Recording {
                trigger: RecordingTrigger::HandsFree,
                ..
            } => {
                let session = self.allocate_session_id();
                self.apply_session_event(SessionEvent::HotkeyDown {
                    session,
                    at_ms,
                    activation: Activation::Toggle,
                });
            }
            _ => {}
        }
    }

    pub(super) fn begin_session_meta(&mut self, session: SessionId, model: ModelId) {
        self.idle_unload_at = None;
        self.own_voice.dictation_starts();
        let selected = self.resolve_mode(&self.settings.mode);
        let auto = self.settings.picked() == ModePick::Auto;
        // Professional lays a mail out as one, so it asks the app whether it takes a mail.
        let style = if auto || matches!(selected.kind, ModeKind::Professional) {
            StyleState::Looking { ahead: None }
        } else {
            StyleState::Decided(None)
        };
        self.active_meta = Some(ActiveSessionMeta {
            session,
            mode: selected.clone(),
            selected,
            style,
            auto,
            to_mail: false,
            selected_text: None,
            rewrite: None,
            model,
            app: None,
            blocked_by: None,
            looked_at: None,
            look_read: 0,
            told: None,
            heard: None,
            transcript: None,
            writing_since: None,
            written_again: false,
            last_delivery: None,
            last_deliver_ms: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            paste: Arc::new(PasteClaim::default()),
            secure_field: Arc::new(field::SecureField::new(session, self.log.clone())),
            app_names: Arc::default(),
            nearby: Arc::default(),
        });
    }

    /// Returns `false` when the text is already being pasted. That session runs to its end.
    /// The `Cancel` event that follows decides what the dictation leaves behind.
    pub(super) fn cancel_active_session_internal(&mut self) -> bool {
        if let Some(meta) = &self.active_meta {
            if !meta.paste.cancel() {
                return false;
            }
            meta.cancel_flag.store(true, Ordering::SeqCst);
        }
        self.cancel_rewriting();
        true
    }

    /// Ends a dictation that the Cancel button or Escape cancelled. A pass on the whole
    /// recording, as Whisper's, ends early instead of making the next dictation wait for it.
    /// Its audio comes back unheard.
    pub(super) fn end_cancelled_dictation(&mut self) {
        if matches!(self.session, SessionState::Transcribing { .. })
            && let Some(interrupter) = &self.interrupter
        {
            interrupter.interrupt();
        }
        self.apply_session_event(self.cancel_event());
    }

    /// A cancel keeps what the dictation produced when History is on.
    pub(super) fn cancel_event(&self) -> SessionEvent {
        SessionEvent::Cancel {
            keep: self.settings.history.enabled,
        }
    }

    pub(super) fn apply_session_event(&mut self, event: SessionEvent) {
        let was_idle = self.session == SessionState::Idle;
        let prev_phase = self.session.phase();
        let failed_ctx = self.log_session_event_before(&event);
        let (next, effects) = transition(&self.session, event);
        self.log_session_transition_after(prev_phase, &next);
        self.session = next;

        let mut failed_ctx = failed_ctx;
        for effect in effects {
            self.execute_effect(effect, &mut failed_ctx);
        }

        if self.session == SessionState::Idle {
            self.cancel_rewriting();
            self.active_meta = None;
            self.pending_transcribe = None;
            self.captured_for_transcribe = None;
            self.kept.dictation_ended();
            self.ensure_model_for_kept();
            self.rearm_idle_unload();
            self.learn_what_waits();
        } else {
            // After the capture started: the microphone does not wait for this.
            if was_idle {
                self.kept.dictation_started();
                self.learning.finish();
                if let Some(session) = self.session.session_id() {
                    self.ask_for_microphone_again(session);
                    self.tell_expected_style(session);
                    self.look_at_app(session);
                    self.read_names(session);
                }
            }
            self.idle_unload_at = None;
        }
        self.emit_status_of_dictation();
    }

    fn execute_effect(
        &mut self,
        effect: Effect,
        failed_ctx: &mut Option<diagnostics::FailedStageContext>,
    ) {
        match effect {
            Effect::WarmModel => self.execute_warm_model(),
            Effect::StartCapture { session } => self.execute_start_capture(session),
            Effect::StopCapture { session, discard } => self.execute_stop_capture(session, discard),
            Effect::Transcribe { session } => self.execute_transcribe(session),
            Effect::Polish {
                session,
                transcript,
            } => self.execute_polish(session, transcript),
            Effect::Deliver { session, text } => self.execute_deliver(session, text),
            Effect::RecordHistory(pending) => self.execute_record_history(pending),
            Effect::KeepCancelled(cancelled) => self.execute_keep_cancelled(cancelled),
            Effect::Notify(notification) => match notification {
                SessionNotification::PhaseChanged(_) => self.emit_status_of_dictation(),
                SessionNotification::Completed { .. } => {}
                SessionNotification::Cancelled { session, reason } => {
                    self.record_dictation_cancelled(session, reason);
                }
                SessionNotification::Failed { session, error } => {
                    self.record_dictation_failed(session, &error, failed_ctx.take());
                    match self.told_on_failure.take() {
                        // It may name an app of the user, which is not for the log.
                        Some(told @ InflectError::Deliver(_)) => {
                            self.log_observer_error(&error);
                            self.tell(ObserverEvent::Error(told));
                        }
                        told => self.emit_observer(ObserverEvent::Error(told.unwrap_or(error))),
                    }
                }
            },
        }
    }
}

pub(super) fn elapsed_ms(started: Instant) -> u32 {
    u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX)
}

pub(super) fn epoch_ms() -> u64 {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

pub(super) fn next_unique_id(prefix: &str) -> String {
    inflect_core::unique_id(prefix)
}
