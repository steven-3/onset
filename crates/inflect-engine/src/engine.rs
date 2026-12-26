use crate::adapters::EngineAdapters;
use crate::history_store::HistoryQuery;
use crate::log::{DEFAULT_LOG_SHUTDOWN_TIMEOUT, LogHandle, LogMode, UpdateStep};
use crate::runtime::{AppInFront, EngineMsg, spawn_runtime};
use inflect_core::{
    AppContext, AudioDevice, DataPaths, DiagnosticsProcess, DiagnosticsSnapshot, DownloadProgress,
    EngineObserver, EngineStatus, FailureKind, FailureReason, HistoryEntry, HistoryId,
    HotkeyArmState, InflectError, InstalledModel, LearnedWord, Mode, ModeId, ModelCapabilities,
    ModelId, ModelKind, ModelSpec, PermissionKind, PermissionState, PermissionStates,
    ProviderConfig, ProviderId, RecordingTrigger, Result, SecretRef, Settings, StyleChoice,
    Timings, VocabEntry, VocabId,
};
use inflect_llm::ConnectionVerdict;
use inflect_models::{
    DiskUsage, DownloadCancel, GgufInspection, HuggingFaceCandidate, HuggingFaceRepo,
    HuggingFaceSearchResult,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptionRun {
    pub raw_text: String,
    pub final_text: String,
    pub audio_ms: u32,
    pub timings: Timings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolishRun {
    pub raw_text: String,
    pub final_text: String,
    pub mode_id: ModeId,
    pub used_llm: bool,
    pub fallback_reason: Option<String>,
    /// What the language model wrote, whether or not it was used.
    pub model_text: Option<String>,
    pub rules_ms: u32,
    pub llm_ms: Option<u32>,
    pub total_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelList {
    pub catalog: Vec<ModelSpec>,
    pub installed: Vec<InstalledModel>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelperPids {
    pub stt_worker: Option<u32>,
    pub llm_worker: Option<u32>,
}

struct ThreadHandles {
    engine_thread: Option<JoinHandle<()>>,
    observer_thread: Option<JoinHandle<()>>,
    log_handle: Option<LogHandle>,
}

struct EngineInner {
    paths: DataPaths,
    process: DiagnosticsProcess,
    tx: mpsc::Sender<EngineMsg>,
    threads: Mutex<ThreadHandles>,
}

impl EngineInner {
    fn shutdown(&self) -> Result<()> {
        let mut threads = self
            .threads
            .lock()
            .map_err(|_| InflectError::Io("engine thread handle lock poisoned".to_owned()))?;
        if threads.engine_thread.is_none()
            && threads.observer_thread.is_none()
            && threads.log_handle.is_none()
        {
            return Ok(());
        }

        let (reply_tx, reply_rx) = mpsc::channel();
        let _ = self.tx.send(EngineMsg::Shutdown { reply: reply_tx });
        let _ = reply_rx.recv();

        let current_id = thread::current().id();
        if let Some(handle) = threads.engine_thread.take()
            && handle.thread().id() != current_id
        {
            let _ = handle.join();
        }
        if let Some(handle) = threads.observer_thread.take()
            && handle.thread().id() != current_id
        {
            let _ = handle.join();
        }
        if let Some(mut log_handle) = threads.log_handle.take() {
            let _ = log_handle.finish(DEFAULT_LOG_SHUTDOWN_TIMEOUT);
        }
        Ok(())
    }
}

impl Drop for EngineInner {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<EngineInner>,
}

impl Engine {
    pub fn new(paths: DataPaths) -> Result<Self> {
        Self::new_with_log_mode(paths, LogMode::Disabled)
    }

    pub fn new_with_log_mode(paths: DataPaths, log_mode: LogMode) -> Result<Self> {
        let adapters = EngineAdapters::default_for_paths(&paths);
        Self::with_adapters_and_log_mode(paths, adapters, log_mode)
    }

    pub fn with_adapters(paths: DataPaths, adapters: EngineAdapters) -> Result<Self> {
        Self::with_adapters_and_log_mode(paths, adapters, LogMode::Disabled)
    }

    pub fn with_adapters_and_log_mode(
        paths: DataPaths,
        adapters: EngineAdapters,
        log_mode: LogMode,
    ) -> Result<Self> {
        let runtime = spawn_runtime(paths.clone(), adapters, log_mode)?;
        Ok(Self {
            inner: Arc::new(EngineInner {
                paths,
                process: log_mode.process(),
                tx: runtime.tx,
                threads: Mutex::new(ThreadHandles {
                    engine_thread: Some(runtime.engine_thread),
                    observer_thread: Some(runtime.observer_thread),
                    log_handle: Some(runtime.log_handle),
                }),
            }),
        })
    }

    pub fn paths(&self) -> &DataPaths {
        &self.inner.paths
    }

    pub fn start(&self) -> Result<()> {
        self.call_res(|reply| EngineMsg::Start { reply })
    }

    pub fn stop(&self) -> Result<()> {
        self.call_res(|reply| EngineMsg::Stop { reply })
    }

    /// Stops the shortcut, as [`Engine::stop`] does, but only when no dictation is in progress and
    /// none still waits to be transcribed or saved. Returns whether it did. After `true` no new
    /// dictation starts, so the app can be closed without losing one.
    pub fn stop_if_nothing_waits(&self) -> Result<bool> {
        self.call_res(|reply| EngineMsg::StopIfNothingWaits { reply })
    }

    pub fn ensure_hotkey_active(&self) -> Result<()> {
        self.call_res(|reply| EngineMsg::EnsureHotkeyActive { reply })
    }

    pub fn shutdown(&self) -> Result<()> {
        self.inner.shutdown()
    }

    pub fn status(&self) -> EngineStatus {
        self.call(|reply| EngineMsg::Status { reply })
            .unwrap_or(EngineStatus::NoModel)
    }

    pub fn diagnostics(&self) -> DiagnosticsSnapshot {
        self.call(|reply| EngineMsg::Diagnostics { reply })
            .unwrap_or(DiagnosticsSnapshot {
                process: self.inner.process,
                microphone: PermissionState::NotDetermined,
                accessibility_trusted: false,
                listen_event_access: false,
                post_event_access: false,
                secure_keyboard_input: false,
                hotkey: inflect_core::HotkeyState::NotStarted,
                tap_received_event: false,
                tap_reenable_count: 0,
                speech_model: None,
                speech_model_loaded: false,
                last_dictation: None,
            })
    }

    pub fn diagnostics_json(&self) -> Result<String> {
        serde_json::to_string_pretty(&self.diagnostics())
            .map_err(|err| InflectError::Io(format!("serialize diagnostics: {err}")))
    }

    pub fn log_hotkey_arm_state(&self, state: HotkeyArmState, reason: Option<String>) {
        let reason = reason.map(|raw| {
            FailureReason::new_with_homes(
                FailureKind::Other,
                &raw,
                &[self.inner.paths.root(), self.inner.paths.local_root()],
            )
        });
        let _ = self
            .inner
            .tx
            .send(EngineMsg::LogHotkeyArmState { state, reason });
    }

    /// One line in the app's log for a step of the updater, which each app runs itself.
    pub fn log_update(&self, step: UpdateStep, version: Option<String>, reason: Option<String>) {
        let reason = reason.map(|raw| {
            FailureReason::new_with_homes(
                FailureKind::Other,
                &raw,
                &[self.inner.paths.root(), self.inner.paths.local_root()],
            )
        });
        let _ = self.inner.tx.send(EngineMsg::LogUpdate {
            step,
            version,
            reason,
        });
    }

    /// Tells the engine which app came to the front, by its id and name. The engine never asks
    /// for it between dictations. It loads the model that app's style needs, and starts the
    /// next dictation in that style.
    pub fn app_in_front(&self, bundle_id: Option<String>, name: String) {
        let app = bundle_id
            .filter(|id| !id.trim().is_empty())
            .map(|bundle_id| AppInFront { bundle_id, name });
        let _ = self.inner.tx.send(EngineMsg::AppInFront { app });
    }

    /// Whether the speech model the next dictation would use is there and did not load when it was
    /// last tried.
    pub fn speech_model_failed_to_load(&self) -> bool {
        self.call(|reply| EngineMsg::SpeechModelFailed { reply })
            .unwrap_or(false)
    }

    /// Loads the speech model the next dictation would use, unless it is loaded. Returns once the
    /// load has ended. The observer hears of no failure: the caller does.
    pub fn load_speech_model(&self) -> Result<()> {
        self.call_res(|reply| EngineMsg::LoadSpeechModel { reply })
    }

    pub fn is_model_loaded(&self) -> bool {
        self.call(|reply| EngineMsg::IsModelLoaded { reply })
            .unwrap_or(false)
    }

    pub fn speech_capabilities(&self) -> ModelCapabilities {
        self.call(|reply| EngineMsg::SpeechCapabilities { reply })
            .unwrap_or_default()
    }

    pub fn helper_pids(&self) -> HelperPids {
        self.call(|reply| EngineMsg::HelperPids { reply })
            .unwrap_or_default()
    }

    pub fn unload_models(&self) -> Result<()> {
        self.call_res(|reply| EngineMsg::UnloadModels { reply })
    }

    pub fn set_audio_wav(&self, path: Option<&Path>) -> Result<()> {
        let path = path.map(Path::to_path_buf);
        self.call_res(|reply| EngineMsg::SetAudioWav { path, reply })
    }

    pub fn set_observer(&self, observer: Option<Arc<dyn EngineObserver>>) {
        let _ = self.call(|reply| EngineMsg::SetObserver { observer, reply });
    }

    pub fn settings(&self) -> Settings {
        self.call(|reply| EngineMsg::GetSettings { reply })
            .unwrap_or_default()
    }

    pub fn update_settings(&self, settings: Settings) -> Result<()> {
        self.call_res(|reply| EngineMsg::UpdateSettings {
            settings,
            save: true,
            reply,
        })
    }

    /// Applies `settings` to this engine and leaves the user's file as it is, for a command whose
    /// options hold for one run.
    pub fn use_settings(&self, settings: Settings) -> Result<()> {
        self.call_res(|reply| EngineMsg::UpdateSettings {
            settings,
            save: false,
            reply,
        })
    }

    /// The mode Auto uses, or would use, in the app in front. Reads that app, and in a browser its
    /// page, which can take half a second. A dictation does not wait for it.
    pub fn auto_here(&self) -> Result<StyleChoice> {
        self.call(|reply| EngineMsg::AutoHere { reply })
            .ok_or_else(|| InflectError::Io("the app in front could not be read".to_owned()))
    }

    pub fn list_modes(&self) -> Vec<Mode> {
        self.call(|reply| EngineMsg::ListModes { reply })
            .unwrap_or_default()
    }

    pub fn create_mode(&self, mode: Mode) -> Result<Mode> {
        self.call_res(|reply| EngineMsg::CreateMode { mode, reply })
    }

    pub fn update_mode(&self, mode: Mode) -> Result<Mode> {
        self.call_res(|reply| EngineMsg::UpdateMode { mode, reply })
    }

    pub fn delete_mode(&self, id: &ModeId) -> Result<()> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::DeleteMode { id, reply })
    }

    pub fn list_vocab(&self) -> Result<Vec<VocabEntry>> {
        self.call_res(|reply| EngineMsg::ListVocab { reply })
    }

    pub fn create_vocab(&self, entry: VocabEntry) -> Result<VocabEntry> {
        self.call_res(|reply| EngineMsg::CreateVocab { entry, reply })
    }

    pub fn update_vocab(&self, entry: VocabEntry) -> Result<VocabEntry> {
        self.call_res(|reply| EngineMsg::UpdateVocab { entry, reply })
    }

    pub fn delete_vocab(&self, id: &VocabId) -> Result<bool> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::DeleteVocab { id, reply })
    }

    pub fn learn_from_correction(
        &self,
        history_id: &HistoryId,
        edited_text: &str,
    ) -> Result<Option<VocabEntry>> {
        let entry = self
            .history_entry(history_id)?
            .ok_or_else(|| InflectError::Io(format!("history entry not found: {history_id}")))?;
        let edited_text = edited_text.to_owned();
        self.call_res(|reply| EngineMsg::LearnFromCorrection {
            final_text: entry.final_text,
            edited_text,
            reply,
        })
    }

    /// Undo for `EngineObserver::on_word_learned`: takes out exactly what was added. `false` when
    /// it is not in the vocabulary any more.
    pub fn undo_learned(&self, word: &LearnedWord) -> Result<bool> {
        let word = word.clone();
        self.call_res(|reply| EngineMsg::UndoLearned { word, reply })
    }

    pub fn query_history(&self, query: &HistoryQuery) -> Result<Vec<HistoryEntry>> {
        let query = query.clone();
        self.call_res(|reply| EngineMsg::QueryHistory { query, reply })
    }

    /// One entry, read without the rest of History.
    pub fn history_entry(&self, id: &HistoryId) -> Result<Option<HistoryEntry>> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::GetHistoryEntry { id, reply })
    }

    pub fn history(&self) -> Result<Vec<HistoryEntry>> {
        self.query_history(&HistoryQuery::default())
    }

    pub fn delete_history_entry(&self, id: &HistoryId) -> Result<bool> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::DeleteHistoryEntry { id, reply })
    }

    pub fn clear_history(&self) -> Result<()> {
        self.call_res(|reply| EngineMsg::ClearHistory { reply })
    }

    pub fn set_history_paused(&self, paused: bool) -> Result<()> {
        self.call_res(|reply| EngineMsg::SetHistoryPaused { paused, reply })
    }

    pub fn list_models(&self) -> Result<ModelList> {
        self.call_res(|reply| EngineMsg::ListModels { reply })
    }

    pub fn catalog_models(&self) -> Result<Vec<ModelSpec>> {
        self.call_res(|reply| EngineMsg::CatalogModels { reply })
    }

    pub fn installed_models(&self) -> Result<Vec<InstalledModel>> {
        self.call_res(|reply| EngineMsg::InstalledModels { reply })
    }

    pub fn start_model_download(&self, id: &ModelId) -> Result<()> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::StartModelDownload { id, reply })
    }

    pub fn start_model_spec_download(&self, spec: ModelSpec) -> Result<()> {
        self.call_res(|reply| EngineMsg::StartModelSpecDownload { spec, reply })
    }

    pub fn cancel_model_download(&self, id: &ModelId) -> Result<bool> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::CancelModelDownload { id, reply })
    }

    pub fn pull_model(
        &self,
        id: &ModelId,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        let id = id.clone();
        let repo = self.call_res(|reply| EngineMsg::GetModelRepository { reply })?;
        let cancel = DownloadCancel::new();
        repo.pull_cancellable(&id, &cancel, on_progress)
    }

    pub fn pull_model_spec(
        &self,
        spec: &ModelSpec,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        let repo = self.call_res(|reply| EngineMsg::GetModelRepository { reply })?;
        let cancel = DownloadCancel::new();
        repo.pull_spec(spec, &cancel, on_progress)
    }

    pub fn delete_model(&self, id: &ModelId) -> Result<()> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::DeleteModel { id, reply })
    }

    pub fn import_local_model(
        &self,
        path: &Path,
        kind: Option<ModelKind>,
    ) -> Result<InstalledModel> {
        let path = path.to_path_buf();
        self.call_res(|reply| EngineMsg::ImportLocalModel { path, kind, reply })
    }

    pub fn model_disk_usage(&self) -> Result<DiskUsage> {
        self.call_res(|reply| EngineMsg::ModelDiskUsage { reply })
    }

    pub fn lookup_huggingface_model(&self, url_or_ref: &str) -> Result<HuggingFaceRepo> {
        let url_or_ref = url_or_ref.to_owned();
        self.call_res(|reply| EngineMsg::LookupHuggingFaceModel { url_or_ref, reply })
    }

    pub fn search_huggingface_models(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HuggingFaceSearchResult>> {
        let query = query.to_owned();
        self.call_res(|reply| EngineMsg::SearchHuggingFaceModels {
            query,
            limit,
            reply,
        })
    }

    pub fn inspect_huggingface_candidate(
        &self,
        candidate: HuggingFaceCandidate,
    ) -> Result<GgufInspection> {
        self.call_res(|reply| EngineMsg::InspectHuggingFaceCandidate { candidate, reply })
    }

    pub fn add_huggingface_model(
        &self,
        url_or_ref: &str,
        kind: Option<ModelKind>,
    ) -> Result<InstalledModel> {
        let url_or_ref = url_or_ref.to_owned();
        self.call_res(|reply| EngineMsg::AddHuggingFaceModel {
            url_or_ref,
            kind,
            reply,
        })
    }

    pub fn select_model(&self, id: &ModelId) -> Result<()> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::SelectModel { id, reply })
    }

    pub fn list_providers(&self) -> Vec<ProviderConfig> {
        self.call(|reply| EngineMsg::ListProviders { reply })
            .unwrap_or_default()
    }

    pub fn create_provider(&self, config: ProviderConfig) -> Result<ProviderConfig> {
        self.call_res(|reply| EngineMsg::CreateProvider { config, reply })
    }

    pub fn update_provider(&self, config: ProviderConfig) -> Result<ProviderConfig> {
        self.call_res(|reply| EngineMsg::UpdateProvider { config, reply })
    }

    pub fn delete_provider(&self, id: &ProviderId) -> Result<()> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::DeleteProvider { id, reply })
    }

    pub fn test_provider(&self, id: &ProviderId) -> Result<ConnectionVerdict> {
        let id = id.clone();
        self.call_res(|reply| EngineMsg::TestProvider { id, reply })
    }

    pub fn set_provider_api_key(&self, key_ref: &SecretRef, secret: &str) -> Result<()> {
        let key_ref = key_ref.clone();
        let secret = secret.to_owned();
        self.call_res(|reply| EngineMsg::SetProviderApiKey {
            key_ref,
            secret,
            reply,
        })
    }

    pub fn delete_provider_api_key(&self, key_ref: &SecretRef) -> Result<()> {
        let key_ref = key_ref.clone();
        self.call_res(|reply| EngineMsg::DeleteProviderApiKey { key_ref, reply })
    }

    pub fn has_provider_api_key(&self, key_ref: &SecretRef) -> Result<bool> {
        let key_ref = key_ref.clone();
        self.call_res(|reply| EngineMsg::HasProviderApiKey { key_ref, reply })
    }

    pub fn check_permission(&self, kind: PermissionKind) -> PermissionState {
        self.call(|reply| EngineMsg::CheckPermission { kind, reply })
            .unwrap_or(PermissionState::NotDetermined)
    }

    /// Every permission and the status, for which the system is asked once for each permission.
    /// `check_permission` for each kind and then `status` asks many times over. `None` after
    /// shutdown.
    pub fn access(&self) -> Option<(PermissionStates, EngineStatus)> {
        self.call(|reply| EngineMsg::Access { reply })
    }

    pub fn request_permission(&self, kind: PermissionKind) -> Result<PermissionState> {
        self.call_res(|reply| EngineMsg::RequestPermission { kind, reply })
    }

    pub fn open_permission_settings(&self, kind: PermissionKind) -> Result<()> {
        self.call_res(|reply| EngineMsg::OpenPermissionSettings { kind, reply })
    }

    pub fn list_microphones(&self) -> Result<Vec<AudioDevice>> {
        self.call_res(|reply| EngineMsg::ListMicrophones { reply })
    }

    pub fn begin_dictation(&self, trigger: RecordingTrigger) -> Result<()> {
        self.call_res(|reply| EngineMsg::BeginDictation { trigger, reply })
    }

    pub fn end_dictation(&self) -> Result<()> {
        self.call_res(|reply| EngineMsg::EndDictation { reply })
    }

    pub fn cancel_dictation(&self) -> Result<()> {
        self.call_res(|reply| EngineMsg::CancelDictation { reply })
    }

    pub fn transcribe_file(
        &self,
        wav_path: &Path,
        model: Option<&ModelId>,
        mode: Option<&ModeId>,
    ) -> Result<TranscriptionRun> {
        let wav_path = wav_path.to_path_buf();
        let model = model.cloned();
        let mode = mode.cloned();
        self.call_res(|reply| EngineMsg::TranscribeFile {
            wav_path,
            model,
            mode,
            reply,
        })
    }

    pub fn polish_text(
        &self,
        text: &str,
        mode: Option<&ModeId>,
        timeout_ms: Option<u32>,
    ) -> Result<PolishRun> {
        self.polish_text_for(text, mode, timeout_ms, None)
    }

    /// [`Engine::polish_text`] for a text that goes to `app`: a terminal gets commands as they
    /// are typed there.
    pub fn polish_text_for(
        &self,
        text: &str,
        mode: Option<&ModeId>,
        timeout_ms: Option<u32>,
        app: Option<AppContext>,
    ) -> Result<PolishRun> {
        let text = text.to_owned();
        let mode = mode.cloned();
        self.call_res(|reply| EngineMsg::PolishText {
            text,
            mode,
            timeout_ms,
            app,
            reply,
        })
    }

    fn call<T>(&self, make_msg: impl FnOnce(mpsc::Sender<T>) -> EngineMsg) -> Option<T> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.inner.tx.send(make_msg(reply_tx)).ok()?;
        reply_rx.recv().ok()
    }

    fn call_res<T>(
        &self,
        make_msg: impl FnOnce(mpsc::Sender<Result<T>>) -> EngineMsg,
    ) -> Result<T> {
        self.call(make_msg)
            .unwrap_or_else(|| Err(InflectError::Io("engine is shut down".to_owned())))
    }
}
