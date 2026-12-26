use crate::adapters::ModelRepository;
use crate::engine::{HelperPids, ModelList, PolishRun, TranscriptionRun};
use crate::history_store::HistoryQuery;
use crate::log::UpdateStep;
use inflect_core::{
    AppContext, AudioDevice, AudioLevel, DiagnosticsSnapshot, DownloadProgress, EngineObserver,
    EngineStatus, FailureReason, HistoryEntry, HistoryId, HotkeyArmState, HotkeyEvent,
    InflectError, InstalledModel, LastDelivery, LearnedWord, MemoryPressure, Mode, ModeId,
    ModelCapabilities, ModelId, ModelKind, ModelSpec, NotPastedReason, PermissionKind,
    PermissionState, PermissionStates, ProviderConfig, ProviderId, RecordingTrigger, Result,
    SecretRef, SessionId, Settings, StyleChoice, Transcript, VocabEntry, VocabId,
};
use inflect_llm::ConnectionVerdict;
use inflect_models::{
    DiskUsage, GgufInspection, HuggingFaceCandidate, HuggingFaceRepo, HuggingFaceSearchResult,
};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

pub(crate) enum ObserverEvent {
    Status(EngineStatus),
    AudioLevel(AudioLevel),
    PartialText(String),
    DictationFinished(HistoryEntry),
    DictationSaved(HistoryEntry),
    DictationUnsaved(HistoryEntry),
    StyleChosen(StyleChoice),
    WordLearned(LearnedWord),
    DownloadProgress(DownloadProgress),
    Error(InflectError),
}

pub(crate) type Reply<T> = mpsc::Sender<T>;

pub(crate) enum EngineMsg {
    Start {
        reply: Reply<Result<()>>,
    },
    Stop {
        reply: Reply<Result<()>>,
    },
    StopIfNothingWaits {
        reply: Reply<Result<bool>>,
    },
    EnsureHotkeyActive {
        reply: Reply<Result<()>>,
    },
    Shutdown {
        reply: Reply<Result<()>>,
    },
    Status {
        reply: Reply<EngineStatus>,
    },
    Diagnostics {
        reply: Reply<DiagnosticsSnapshot>,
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
    SpeechModelFailed {
        reply: Reply<bool>,
    },
    LoadSpeechModel {
        reply: Reply<Result<()>>,
    },
    IsModelLoaded {
        reply: Reply<bool>,
    },
    SpeechCapabilities {
        reply: Reply<ModelCapabilities>,
    },
    HelperPids {
        reply: Reply<HelperPids>,
    },
    UnloadModels {
        reply: Reply<Result<()>>,
    },
    SetAudioWav {
        path: Option<PathBuf>,
        reply: Reply<Result<()>>,
    },
    SetObserver {
        observer: Option<Arc<dyn EngineObserver>>,
        reply: Reply<()>,
    },
    GetSettings {
        reply: Reply<Settings>,
    },
    AutoHere {
        reply: Reply<StyleChoice>,
    },
    UpdateSettings {
        settings: Settings,
        /// False keeps them to this process.
        save: bool,
        reply: Reply<Result<()>>,
    },
    ListModes {
        reply: Reply<Vec<Mode>>,
    },
    CreateMode {
        mode: Mode,
        reply: Reply<Result<Mode>>,
    },
    UpdateMode {
        mode: Mode,
        reply: Reply<Result<Mode>>,
    },
    DeleteMode {
        id: ModeId,
        reply: Reply<Result<()>>,
    },
    ListVocab {
        reply: Reply<Result<Vec<VocabEntry>>>,
    },
    CreateVocab {
        entry: VocabEntry,
        reply: Reply<Result<VocabEntry>>,
    },
    UpdateVocab {
        entry: VocabEntry,
        reply: Reply<Result<VocabEntry>>,
    },
    DeleteVocab {
        id: VocabId,
        reply: Reply<Result<bool>>,
    },
    LearnFromCorrection {
        final_text: String,
        edited_text: String,
        reply: Reply<Result<Option<VocabEntry>>>,
    },
    /// The user corrected a word in the field a dictation was pasted into.
    CorrectionNoticed(super::learning::Correction),
    /// The user is done with the field of this watch: they sent it, or left it for good.
    FieldLeft {
        watch: u64,
    },
    UndoLearned {
        word: LearnedWord,
        reply: Reply<Result<bool>>,
    },
    GetHistoryEntry {
        id: HistoryId,
        reply: Reply<Result<Option<HistoryEntry>>>,
    },
    QueryHistory {
        query: HistoryQuery,
        reply: Reply<Result<Vec<HistoryEntry>>>,
    },
    DeleteHistoryEntry {
        id: HistoryId,
        reply: Reply<Result<bool>>,
    },
    ClearHistory {
        reply: Reply<Result<()>>,
    },
    SetHistoryPaused {
        paused: bool,
        reply: Reply<Result<()>>,
    },
    ListModels {
        reply: Reply<Result<ModelList>>,
    },
    CatalogModels {
        reply: Reply<Result<Vec<ModelSpec>>>,
    },
    InstalledModels {
        reply: Reply<Result<Vec<InstalledModel>>>,
    },
    StartModelDownload {
        id: ModelId,
        reply: Reply<Result<()>>,
    },
    StartModelSpecDownload {
        spec: ModelSpec,
        reply: Reply<Result<()>>,
    },
    CancelModelDownload {
        id: ModelId,
        reply: Reply<Result<bool>>,
    },
    DeleteModel {
        id: ModelId,
        reply: Reply<Result<()>>,
    },
    ImportLocalModel {
        path: PathBuf,
        kind: Option<ModelKind>,
        reply: Reply<Result<InstalledModel>>,
    },
    ModelDiskUsage {
        reply: Reply<Result<DiskUsage>>,
    },
    LookupHuggingFaceModel {
        url_or_ref: String,
        reply: Reply<Result<HuggingFaceRepo>>,
    },
    SearchHuggingFaceModels {
        query: String,
        limit: usize,
        reply: Reply<Result<Vec<HuggingFaceSearchResult>>>,
    },
    InspectHuggingFaceCandidate {
        candidate: HuggingFaceCandidate,
        reply: Reply<Result<GgufInspection>>,
    },
    AddHuggingFaceModel {
        url_or_ref: String,
        kind: Option<ModelKind>,
        reply: Reply<Result<InstalledModel>>,
    },
    SelectModel {
        id: ModelId,
        reply: Reply<Result<()>>,
    },
    GetModelRepository {
        reply: Reply<Result<Arc<dyn ModelRepository>>>,
    },
    ListProviders {
        reply: Reply<Vec<ProviderConfig>>,
    },
    CreateProvider {
        config: ProviderConfig,
        reply: Reply<Result<ProviderConfig>>,
    },
    UpdateProvider {
        config: ProviderConfig,
        reply: Reply<Result<ProviderConfig>>,
    },
    DeleteProvider {
        id: ProviderId,
        reply: Reply<Result<()>>,
    },
    TestProvider {
        id: ProviderId,
        reply: Reply<Result<ConnectionVerdict>>,
    },
    SetProviderApiKey {
        key_ref: SecretRef,
        secret: String,
        reply: Reply<Result<()>>,
    },
    DeleteProviderApiKey {
        key_ref: SecretRef,
        reply: Reply<Result<()>>,
    },
    HasProviderApiKey {
        key_ref: SecretRef,
        reply: Reply<Result<bool>>,
    },
    CheckPermission {
        kind: PermissionKind,
        reply: Reply<PermissionState>,
    },
    Access {
        reply: Reply<(PermissionStates, EngineStatus)>,
    },
    RequestPermission {
        kind: PermissionKind,
        reply: Reply<Result<PermissionState>>,
    },
    OpenPermissionSettings {
        kind: PermissionKind,
        reply: Reply<Result<()>>,
    },
    ListMicrophones {
        reply: Reply<Result<Vec<AudioDevice>>>,
    },
    BeginDictation {
        trigger: RecordingTrigger,
        reply: Reply<Result<()>>,
    },
    EndDictation {
        reply: Reply<Result<()>>,
    },
    CancelDictation {
        reply: Reply<Result<()>>,
    },
    TranscribeFile {
        wav_path: PathBuf,
        model: Option<ModelId>,
        mode: Option<ModeId>,
        reply: Reply<Result<TranscriptionRun>>,
    },
    PolishText {
        text: String,
        mode: Option<ModeId>,
        timeout_ms: Option<u32>,
        app: Option<AppContext>,
        reply: Reply<Result<PolishRun>>,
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
    /// The kept worker turned a cancelled dictation into an entry for History.
    KeptReady {
        entry: Box<HistoryEntry>,
        generation: u64,
    },
    /// Nothing cancelled waits for the recognizer any more.
    KeptIdle,
    /// The kept worker found the recognizer without a model.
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
    WriterLoaded,
    /// The shell saw another app come to the front.
    AppInFront {
        app: Option<super::style::AppInFront>,
    },
}
