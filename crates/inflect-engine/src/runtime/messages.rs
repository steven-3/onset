use super::EngineActor;
use super::rewrite::By;

use crate::log::UpdateStep;
use inflect_core::{
    AppContext, AudioLevel, DownloadProgress, EngineStatus, FailureReason, HistoryEntry,
    HotkeyArmState, HotkeyEvent, InflectError, InstalledModel, LastDelivery, LearnedWord,
    MemoryPressure, ModelCapabilities, ModelId, NotPastedReason, PermissionState, Result,
    SessionId, StyleChoice, Transcript, VocabId,
};

use std::path::PathBuf;
use std::sync::mpsc;

pub(crate) enum ObserverEvent {
    Status(EngineStatus),
    AudioLevel(AudioLevel),
    PartialText(String),
    DictationFinished(HistoryEntry),
    DictationSaved(HistoryEntry),
    DictationUnsaved(HistoryEntry),
    StyleChosen(StyleChoice),
    WordLearned(LearnedWord),
    TalkStarted,
    /// They are the user's: never log them.
    Talk(String),
    Escape,
    DownloadProgress(DownloadProgress),
    Error(InflectError),
}

pub(crate) type Reply<T> = mpsc::Sender<T>;

pub(crate) enum EngineMsg {
    /// A question of a shell, see `requests.rs`.
    Request(Box<dyn FnOnce(&mut EngineActor) + Send>),
    Shutdown {
        reply: Reply<Result<()>>,
    },
    LogHotkeyArmState {
        state: HotkeyArmState,
        reason: Option<FailureReason>,
    },
    LogUpdate {
        step: UpdateStep,
        version: Option<String>,
        reason: Option<FailureReason>,
    },
    /// The user corrected a word in the field a dictation was pasted into.
    CorrectionNoticed(super::learning::Correction),
    /// The user is done with the field of this watch: they sent it, or left it for good.
    FieldLeft {
        watch: u64,
    },
    Hotkey {
        generation: u64,
        event: HotkeyEvent,
    },
    FirstAudioSample {
        session: SessionId,
        at_ms: u64,
    },
    PumpAudioLevel {
        session: SessionId,
        level: AudioLevel,
    },
    PumpPartialText {
        session: SessionId,
        text: String,
    },
    PumpAheadText {
        session: SessionId,
        text: Option<String>,
    },
    /// This Mac cannot run Apple's on-device model.
    AppleModelMissing,
    /// What a connected service says was meant with the words of `session`.
    Meant {
        session: SessionId,
        answer: super::rewrite::Answer,
    },
    RewriteAnswer {
        session: SessionId,
        id: u64,
        answer: super::rewrite::Answer,
    },
    CaptureFailed {
        session: SessionId,
        error: InflectError,
    },
    /// The recognizer stream broke while the key is held. The recording goes on without it.
    StreamLost {
        session: SessionId,
        error: InflectError,
    },
    AudioSourceExhausted {
        session: SessionId,
        at_ms: u64,
    },
    ModelLoaded {
        model_id: ModelId,
        load_ms: u32,
        result: Result<ModelCapabilities>,
    },
    WarmUpFinished {
        path: PathBuf,
        ok: bool,
    },
    SpeechModelInstalled {
        installed: InstalledModel,
    },
    /// History's thread finished saving `entry`.
    HistorySaved {
        entry: Box<HistoryEntry>,
        result: Result<bool>,
    },
    TranscriptDone {
        session: SessionId,
        result: Result<Transcript>,
        /// The audio, when a cancel ended the pass before it was heard.
        unheard: Option<Vec<f32>>,
    },
    /// The shortcut for the last dictation has pasted it, or not.
    PasteLastDone {
        result: std::result::Result<(), super::paste_last::NotAgain>,
    },
    /// The kept worker turned a cancelled dictation into an entry for History.
    KeptReady {
        entry: Box<HistoryEntry>,
        generation: u64,
    },
    /// Nothing cancelled waits for the recognizer any more.
    KeptIdle,
    /// The kept worker, or the thread that opens a stream, found the recognizer without a model.
    KeptNeedsModel,
    DeliverDone {
        session: SessionId,
        /// Why the text did not reach the app, and the error to report.
        result: std::result::Result<(), (NotPastedReason, InflectError)>,
        delivery: LastDelivery,
        /// What went into the app, and not onto the clipboard.
        pasted: Option<String>,
        app: Option<AppContext>,
        /// Why the text is not in the style of the app it went to, if it is not.
        set_aside: Option<super::style::SetAside>,
        fallback_error: Option<InflectError>,
        deliver_ms: u32,
        at_ms: u64,
    },
    DownloadProgressUpdate {
        progress: DownloadProgress,
    },
    DownloadFinished {
        model_id: ModelId,
        cancelled: bool,
        result: Result<InstalledModel>,
    },
    ExternalModelLoaded {
        model_id: ModelId,
        load_ms: u32,
        capabilities: ModelCapabilities,
    },
    RecordVocabHits {
        ids: Vec<VocabId>,
    },
    /// Whether the capture of `session` may use the microphone.
    MicrophoneAnswer {
        session: SessionId,
        answer: PermissionState,
    },
    /// Open the recognizer stream for a capture that is already running.
    AttachStream {
        session: SessionId,
    },
    /// Start the local language model for the active mode, if it uses one.
    WarmLocalLlm,
    /// What a look read of the app the words go to. `asking_again` while its web page is not
    /// known and another message follows.
    AppLooked {
        session: SessionId,
        look: u64,
        app: Option<AppContext>,
        asking_again: bool,
    },
    /// The paste found an app that has another style than the words were written in. Nothing
    /// was pasted.
    OtherAppAtPaste {
        session: SessionId,
        look: u64,
        app: AppContext,
    },
    /// The computer's memory got short, or is not any more.
    MemoryPressure(MemoryPressure),
    /// The language model's helper has loaded its model.
    WriterLoaded {
        by: By,
    },
    /// The shell saw another app come to the front.
    AppInFront {
        app: Option<super::style::AppInFront>,
    },
}
