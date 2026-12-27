//! What the shells ask of the engine: each request runs on the engine's thread, between the
//! messages of a dictation, and the caller waits for the answer.

use super::history::HistoryCmd;
use super::{EngineActor, EngineMsg, NoAnswer, Reply};
use crate::engine::{Engine, HelperPids, ModelList, PolishRun, TranscriptionRun};
use crate::history_store::HistoryQuery;
use inflect_core::{
    AppContext, AudioDevice, DownloadProgress, EngineObserver, EngineStatus, HistoryEntry,
    HistoryId, InflectError, InstalledModel, LearnedWord, Mode, ModeId, ModelId, ModelKind,
    ModelSpec, PermissionKind, PermissionState, PermissionStates, ProviderConfig, ProviderId,
    RecordingTrigger, Result, SecretRef, Settings, StyleChoice, VocabEntry, VocabId,
};
use inflect_llm::ConnectionVerdict;
use inflect_models::{
    DiskUsage, DownloadCancel, GgufInspection, HuggingFaceCandidate, HuggingFaceRepo,
    HuggingFaceSearchResult,
};
use std::path::Path;
use std::sync::{Arc, mpsc};

impl Engine {
    pub fn start(&self) -> Result<()> {
        self.try_ask_later(|engine, reply| engine.start(reply))
    }

    pub fn stop(&self) -> Result<()> {
        self.try_ask(|engine| engine.stop_hotkey_and_cancel())
    }

    /// Stops the shortcut, as [`Engine::stop`] does, but only when no dictation is in progress and
    /// none still waits to be transcribed or saved. Returns whether it did. After `true` no new
    /// dictation starts, so the app can be closed without losing one.
    pub fn stop_if_nothing_waits(&self) -> Result<bool> {
        self.try_ask(|engine| engine.stop_if_nothing_waits())
    }

    pub fn ensure_hotkey_active(&self) -> Result<()> {
        self.try_ask(|engine| engine.ensure_hotkey_active())
    }

    pub fn status(&self) -> EngineStatus {
        self.ask(|engine| engine.compute_status())
            .unwrap_or(EngineStatus::NoModel)
    }

    /// Whether the speech model the next dictation would use is there and did not load when it was
    /// last tried.
    pub fn speech_model_failed_to_load(&self) -> bool {
        self.ask(|engine| engine.speech_model_failed())
            .unwrap_or(false)
    }

    /// Loads the speech model the next dictation would use, unless it is loaded. Returns once the
    /// load has ended. The observer hears of no failure: the caller does.
    pub fn load_speech_model(&self) -> Result<()> {
        self.try_ask_later(|engine, reply| engine.load_speech_model_for(reply))
    }

    pub fn is_model_loaded(&self) -> bool {
        self.ask(|engine| engine.loaded_model.is_some())
            .unwrap_or(false)
    }

    pub fn helper_pids(&self) -> HelperPids {
        self.ask(|engine| engine.compute_helper_pids())
            .unwrap_or_default()
    }

    pub fn unload_models(&self) -> Result<()> {
        self.try_ask(|engine| engine.unload_models())
    }

    pub fn set_audio_wav(&self, path: Option<&Path>) -> Result<()> {
        let path = path.map(Path::to_path_buf);
        self.try_ask(move |engine| engine.set_audio_wav(path))
    }

    pub fn set_observer(&self, observer: Option<Arc<dyn EngineObserver>>) {
        let _ = self.ask(move |engine| engine.observer = observer);
    }

    pub fn settings(&self) -> Settings {
        self.ask(|engine| engine.settings.clone())
            .unwrap_or_default()
    }

    pub fn update_settings(&self, settings: Settings) -> Result<()> {
        self.try_ask(move |engine| engine.update_settings(settings))
    }

    /// Applies `settings` to this engine and leaves the user's file as it is, for a command whose
    /// options hold for one run.
    pub fn use_settings(&self, settings: Settings) -> Result<()> {
        self.try_ask(move |engine| engine.apply_settings(settings, false))
    }

    /// The mode Auto uses, or would use, in the app in front. Reads that app, and in a browser its
    /// page, which can take half a second. A dictation does not wait for it.
    pub fn auto_here(&self) -> Result<StyleChoice> {
        self.ask_later(|engine, reply| engine.auto_here(reply))
            .ok_or_else(|| InflectError::Io("the app in front could not be read".to_owned()))
    }

    pub fn list_modes(&self) -> Vec<Mode> {
        self.ask(|engine| engine.settings.modes.clone())
            .unwrap_or_default()
    }

    pub fn create_mode(&self, mode: Mode) -> Result<Mode> {
        self.try_ask(move |engine| engine.create_mode(mode))
    }

    pub fn update_mode(&self, mode: Mode) -> Result<Mode> {
        self.try_ask(move |engine| engine.update_mode(mode))
    }

    pub fn delete_mode(&self, id: &ModeId) -> Result<()> {
        let id = id.clone();
        self.try_ask(move |engine| engine.delete_mode(&id))
    }

    pub fn list_vocab(&self) -> Result<Vec<VocabEntry>> {
        self.try_ask(|engine| engine.list_vocab())
    }

    pub fn create_vocab(&self, entry: VocabEntry) -> Result<VocabEntry> {
        self.try_ask(move |engine| engine.create_vocab(entry))
    }

    pub fn update_vocab(&self, entry: VocabEntry) -> Result<VocabEntry> {
        self.try_ask(move |engine| engine.update_vocab(entry))
    }

    pub fn delete_vocab(&self, id: &VocabId) -> Result<bool> {
        let id = id.clone();
        self.try_ask(move |engine| engine.delete_vocab(&id))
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
        self.try_ask(move |engine| engine.learn_from_correction(&entry.final_text, &edited_text))
    }

    /// Undo for `EngineObserver::on_word_learned`: takes out exactly what was added. `false` when
    /// it is not in the vocabulary any more.
    pub fn undo_learned(&self, word: &LearnedWord) -> Result<bool> {
        let word = word.clone();
        self.try_ask(move |engine| engine.undo_learned(&word))
    }

    pub fn query_history(&self, query: &HistoryQuery) -> Result<Vec<HistoryEntry>> {
        let query = query.clone();
        self.try_ask_later(move |engine, reply| {
            engine.history.send(HistoryCmd::Query { query, reply })
        })
    }

    /// One entry, read without the rest of History.
    pub fn history_entry(&self, id: &HistoryId) -> Result<Option<HistoryEntry>> {
        let id = id.clone();
        self.try_ask_later(move |engine, reply| engine.history.send(HistoryCmd::Get { id, reply }))
    }

    pub fn history(&self) -> Result<Vec<HistoryEntry>> {
        self.query_history(&HistoryQuery::default())
    }

    pub fn delete_history_entry(&self, id: &HistoryId) -> Result<bool> {
        let id = id.clone();
        self.try_ask_later(move |engine, reply| {
            engine.history.send(HistoryCmd::Delete { id, reply })
        })
    }

    pub fn clear_history(&self) -> Result<()> {
        self.try_ask_later(move |engine, reply| {
            engine.forget_kept_dictations("history_cleared");
            engine.paste_last.forget();
            engine.history.send(HistoryCmd::Clear { reply });
        })
    }

    pub fn list_models(&self) -> Result<ModelList> {
        self.try_ask(|engine| engine.list_models())
    }

    pub fn catalog_models(&self) -> Result<Vec<ModelSpec>> {
        self.try_ask(|engine| engine.catalog_models())
    }

    pub fn installed_models(&self) -> Result<Vec<InstalledModel>> {
        self.try_ask(|engine| engine.installed_models())
    }

    pub fn start_model_download(&self, id: &ModelId) -> Result<()> {
        let id = id.clone();
        self.try_ask(move |engine| engine.start_model_download(id))
    }

    pub fn start_model_spec_download(&self, spec: ModelSpec) -> Result<()> {
        self.try_ask(move |engine| engine.start_model_spec_download(spec))
    }

    pub fn cancel_model_download(&self, id: &ModelId) -> Result<bool> {
        let id = id.clone();
        self.try_ask(move |engine| engine.cancel_model_download(&id))
    }

    pub fn pull_model(
        &self,
        id: &ModelId,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        let id = id.clone();
        let repo = self.try_ask(|engine| Ok(engine.models.clone()))?;
        let cancel = DownloadCancel::new();
        repo.pull_cancellable(&id, &cancel, on_progress)
    }

    pub fn pull_model_spec(
        &self,
        spec: &ModelSpec,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        let repo = self.try_ask(|engine| Ok(engine.models.clone()))?;
        let cancel = DownloadCancel::new();
        repo.pull_spec(spec, &cancel, on_progress)
    }

    pub fn delete_model(&self, id: &ModelId) -> Result<()> {
        let id = id.clone();
        self.try_ask(move |engine| engine.delete_model(&id))
    }

    pub fn import_local_model(
        &self,
        path: &Path,
        kind: Option<ModelKind>,
    ) -> Result<InstalledModel> {
        let path = path.to_path_buf();
        self.try_ask(move |engine| engine.import_local_model(&path, kind))
    }

    pub fn model_disk_usage(&self) -> Result<DiskUsage> {
        self.try_ask(|engine| engine.models.disk_usage())
    }

    pub fn lookup_huggingface_model(&self, url_or_ref: &str) -> Result<HuggingFaceRepo> {
        let url_or_ref = url_or_ref.to_owned();
        self.try_ask_later(move |engine, reply| engine.spawn_lookup_huggingface(url_or_ref, reply))
    }

    pub fn search_huggingface_models(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HuggingFaceSearchResult>> {
        let query = query.to_owned();
        self.try_ask_later(move |engine, reply| {
            engine.spawn_search_huggingface(query, limit, reply)
        })
    }

    pub fn inspect_huggingface_candidate(
        &self,
        candidate: HuggingFaceCandidate,
    ) -> Result<GgufInspection> {
        self.try_ask_later(move |engine, reply| engine.spawn_inspect_huggingface(candidate, reply))
    }

    pub fn add_huggingface_model(
        &self,
        url_or_ref: &str,
        kind: Option<ModelKind>,
    ) -> Result<InstalledModel> {
        let url_or_ref = url_or_ref.to_owned();
        self.try_ask_later(move |engine, reply| {
            engine.spawn_add_huggingface_model(url_or_ref, kind, reply)
        })
    }

    pub fn select_model(&self, id: &ModelId) -> Result<()> {
        let id = id.clone();
        self.try_ask(move |engine| engine.select_model(&id))
    }

    pub fn create_provider(&self, config: ProviderConfig) -> Result<ProviderConfig> {
        self.try_ask(move |engine| engine.create_provider(config))
    }

    pub fn update_provider(&self, config: ProviderConfig) -> Result<ProviderConfig> {
        self.try_ask(move |engine| engine.update_provider(config))
    }

    pub fn delete_provider(&self, id: &ProviderId) -> Result<()> {
        let id = id.clone();
        self.try_ask(move |engine| engine.delete_provider(&id))
    }

    pub fn test_provider(&self, id: &ProviderId) -> Result<ConnectionVerdict> {
        let id = id.clone();
        self.try_ask_later(move |engine, reply| engine.spawn_test_provider(&id, reply))
    }

    pub fn set_provider_api_key(&self, key_ref: &SecretRef, secret: &str) -> Result<()> {
        let key_ref = key_ref.clone();
        let secret = secret.to_owned();
        self.try_ask(move |engine| engine.secrets.set(&key_ref, &secret))
    }

    pub fn delete_provider_api_key(&self, key_ref: &SecretRef) -> Result<()> {
        let key_ref = key_ref.clone();
        self.try_ask(move |engine| engine.secrets.delete(&key_ref))
    }

    pub fn has_provider_api_key(&self, key_ref: &SecretRef) -> Result<bool> {
        let key_ref = key_ref.clone();
        self.try_ask(move |engine| Ok(engine.secrets.get(&key_ref)?.is_some()))
    }

    pub fn check_permission(&self, kind: PermissionKind) -> PermissionState {
        self.ask(move |engine| engine.maybe_log_readiness_change().0.get(kind))
            .unwrap_or(PermissionState::NotDetermined)
    }

    /// Every permission and the status, for which the system is asked once for each permission.
    /// `check_permission` for each kind and then `status` asks many times over. `None` after
    /// shutdown.
    pub fn access(&self) -> Option<(PermissionStates, EngineStatus)> {
        self.ask(|engine| engine.access())
    }

    pub fn request_permission(&self, kind: PermissionKind) -> Result<PermissionState> {
        self.try_ask(move |engine| engine.request_permission(kind))
    }

    pub fn open_permission_settings(&self, kind: PermissionKind) -> Result<()> {
        self.try_ask(move |engine| engine.permissions.open_settings(kind))
    }

    pub fn list_microphones(&self) -> Result<Vec<AudioDevice>> {
        self.try_ask(|engine| engine.list_microphones())
    }

    pub fn begin_dictation(&self, trigger: RecordingTrigger) -> Result<()> {
        self.try_ask(move |engine| engine.begin_dictation(trigger))
    }

    pub fn end_dictation(&self) -> Result<()> {
        self.try_ask(|engine| engine.end_dictation())
    }

    pub fn cancel_dictation(&self) -> Result<()> {
        self.try_ask(move |engine| {
            if engine.cancel_active_session_internal() {
                engine.end_cancelled_dictation();
            }
            Ok(())
        })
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
        self.try_ask_later(move |engine, reply| {
            engine.spawn_transcribe_file(wav_path, model, mode, reply)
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
        self.try_ask_later(move |engine, reply| {
            engine.spawn_polish_text(text, mode, timeout_ms, app, reply)
        })
    }

    /// Asks the service the user picked for questions, and waits for the answer. The shell gives
    /// what `HelperDesk::talked` made for it.
    pub fn answer(&self, system: &str, user: &str) -> std::result::Result<String, NoAnswer> {
        let (system, user) = (system.to_owned(), user.to_owned());
        self.ask_later(move |engine, reply| engine.answer(system, user, reply))
            .unwrap_or(Err(NoAnswer::Failed))
    }

    /// `None` when the engine is shut down.
    pub(crate) fn ask<T: Send + 'static>(
        &self,
        question: impl FnOnce(&mut EngineActor) -> T + Send + 'static,
    ) -> Option<T> {
        self.ask_later(move |engine, reply| {
            let _ = reply.send(question(engine));
        })
    }

    pub(crate) fn try_ask<T: Send + 'static>(
        &self,
        question: impl FnOnce(&mut EngineActor) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.ask(question).unwrap_or_else(shut_down)
    }

    /// For an answer that comes while the engine already does something else.
    fn ask_later<T: Send + 'static>(
        &self,
        question: impl FnOnce(&mut EngineActor, Reply<T>) + Send + 'static,
    ) -> Option<T> {
        let (reply, answer) = mpsc::channel();
        self.send(EngineMsg::Request(Box::new(move |engine| {
            question(engine, reply);
        })));
        answer.recv().ok()
    }

    fn try_ask_later<T: Send + 'static>(
        &self,
        question: impl FnOnce(&mut EngineActor, Reply<Result<T>>) + Send + 'static,
    ) -> Result<T> {
        self.ask_later(question).unwrap_or_else(shut_down)
    }
}

fn shut_down<T>() -> Result<T> {
    Err(InflectError::Io("engine is shut down".to_owned()))
}
