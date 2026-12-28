//! `inflect-engine` with Blood behind it: the same names, and an [`Engine`] that hands every call to
//! `bridge.blood`. The adapters a test brings stay here. Blood asks for them through [`ask`].

mod world;

pub use rust_engine::*;

use inflect_core::{
    AppContext, AudioDevice, DataPaths, EngineObserver, EngineStatus, HistoryEntry,
    HistoryId, InflectError, InstalledModel, LearnedWord, Mode, ModeId, ModelId, ModelKind,
    ModelSpec, PermissionKind, PermissionState, PermissionStates, ProviderConfig, ProviderId,
    RecordingTrigger, Result, SecretRef, Settings, StyleChoice, VocabEntry, VocabId,
};
use inflect_core::{DiagnosticsSnapshot, HotkeyArmState};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
pub use world::{IN_OWN_FIELD, SECOND_TAP};
use world::{Blood, Nothing, Progress, World};

/// How many errands of the Blood engines trapped so far.
pub fn traps() -> u64 {
    world::TRAPS.load(Ordering::SeqCst)
}

struct Inner {
    paths: DataPaths,
    engine: u64,
    world: Arc<World>,
    is_shut: AtomicBool,
}

impl Inner {
    fn shut(&self) {
        if !self.is_shut.swap(true, Ordering::SeqCst) {
            // SAFETY: the number came from `open` and `end` was not called.
            unsafe { (Blood::get().shut)(self.engine) };
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shut();
        // SAFETY: nobody has the number any more.
        unsafe { (Blood::get().end)(self.engine) };
    }
}

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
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
        // The test asks for the sign-in and the requests of Blood instead of Rust's.
        let services = std::env::var_os("ONSET_BLOOD_SERVICES").map(|_| {
            let at = adapters.llm_factory.chatgpt_endpoints();
            json!({ "issuer": at.issuer, "api": at.api })
        });
        let world = World::new(&paths, adapters)?;
        if services.is_some() {
            // SAFETY: a test that wants them runs alone in its process, and nothing else runs yet.
            unsafe { std::env::set_var("ONSET_BLOOD_SERVICES", format!("{} {} {}", world::ask_at(), world::take_at(), world.number)) };
        }
        let blood = Blood::get();
        let how = json!({
            "root": paths.root(),
            "local_root": paths.local_root(),
            "models_dir": paths.models_dir(),
            "is_app": matches!(log_mode, LogMode::File),
            "language": inflect_platform::first_language(),
            "run": world::run as *const () as usize as u64,
            "services": services,
        })
        .to_string();
        // SAFETY: the text lives through the call, and `world` as long as the process.
        let engine = unsafe {
            (blood.open)(world::ask_at(), world::take_at(), world.number, how.as_ptr(), how.len())
        };
        if engine == 0 {
            return world::given::<Nothing>().and_then(|_| {
                Err(InflectError::Io("the Blood engine did not open".to_owned()))
            });
        }
        Ok(Self {
            inner: Arc::new(Inner {
                paths,
                engine,
                world,
                is_shut: AtomicBool::new(false),
            }),
        })
    }

    fn call<O: DeserializeOwned>(&self, what: &str, input: &impl Serialize) -> Result<O> {
        let input = serde_json::to_string(input).unwrap();
        // SAFETY: both texts live through the call.
        let went = unsafe {
            (Blood::get().call)(
                self.inner.engine,
                world::ask_at(),
                world::take_at(),
                self.inner.world.number,
                what.as_ptr(),
                what.len(),
                input.as_ptr(),
                input.len(),
            )
        };
        assert!(went == 1, "{what} trapped: {}", world::trap());
        world::given()
    }

    fn get<O: DeserializeOwned>(&self, what: &str, input: &impl Serialize) -> O {
        self.call(what, input).unwrap()
    }

    fn run(&self, what: &str, input: &impl Serialize) -> Result<()> {
        self.call::<Nothing>(what, input).map(drop)
    }

    pub fn paths(&self) -> &DataPaths {
        &self.inner.paths
    }

    pub fn shutdown(&self) -> Result<()> {
        self.inner.shut();
        Ok(())
    }

    pub fn diagnostics(&self) -> DiagnosticsSnapshot {
        self.get("diagnostics", &())
    }

    pub fn diagnostics_json(&self) -> Result<String> {
        serde_json::to_string_pretty(&self.diagnostics())
            .map_err(|error| InflectError::Io(error.to_string()))
    }

    pub fn log_hotkey_arm_state(&self, state: HotkeyArmState, reason: Option<String>) {
        let _ = self.run("log_hotkey_arm_state", &json!({ "state": state, "reason": reason }));
    }

    pub fn log_update(&self, step: UpdateStep, version: Option<String>, reason: Option<String>) {
        let step = format!("{step:?}");
        let _ = self.run("log_update", &json!({ "step": step, "version": version, "reason": reason }));
    }

    pub fn app_in_front(&self, bundle_id: Option<String>, name: String) {
        let _ = self.run("app_in_front", &json!({ "bundle_id": bundle_id, "name": name }));
    }

    pub fn chat_goes_on(&self) {
        let _ = self.run("chat_goes_on", &());
    }

    pub fn start(&self) -> Result<()> {
        self.run("start", &())
    }

    pub fn stop(&self) -> Result<()> {
        self.run("stop", &())
    }

    pub fn stop_if_nothing_waits(&self) -> Result<bool> {
        self.call("stop_if_nothing_waits", &())
    }

    pub fn ensure_hotkey_active(&self) -> Result<()> {
        self.run("ensure_hotkey_active", &())
    }

    pub fn status(&self) -> EngineStatus {
        self.get::<world::Status>("status", &()).into()
    }

    pub fn speech_model_failed_to_load(&self) -> bool {
        self.get("speech_model_failed_to_load", &())
    }

    pub fn load_speech_model(&self) -> Result<()> {
        self.run("load_speech_model", &())
    }

    pub fn is_model_loaded(&self) -> bool {
        self.get("is_model_loaded", &())
    }

    pub fn helper_pids(&self) -> HelperPids {
        self.get("helper_pids", &())
    }

    pub fn unload_models(&self) -> Result<()> {
        self.run("unload_models", &())
    }

    pub fn set_audio_wav(&self, path: Option<&Path>) -> Result<()> {
        self.run("set_audio_wav", &path)
    }

    pub fn set_observer(&self, observer: Option<Arc<dyn EngineObserver>>) {
        let is_there = observer.is_some();
        // The old one hears nothing more once this returns, the new one nothing before.
        if is_there {
            *self.inner.world.observer.write().unwrap() = observer;
        }
        let _ = self.run("set_observer", &is_there);
        if !is_there {
            *self.inner.world.observer.write().unwrap() = None;
        }
    }

    pub fn settings(&self) -> Settings {
        self.get("settings", &())
    }

    pub fn update_settings(&self, settings: Settings) -> Result<()> {
        self.run("update_settings", &settings)
    }

    pub fn use_settings(&self, settings: Settings) -> Result<()> {
        self.run("use_settings", &settings)
    }

    pub fn auto_here(&self) -> Result<StyleChoice> {
        self.call::<world::Chosen>("auto_here", &()).map(Into::into)
    }

    pub fn list_modes(&self) -> Vec<Mode> {
        self.get("list_modes", &())
    }

    pub fn create_mode(&self, mode: Mode) -> Result<Mode> {
        self.call("create_mode", &mode)
    }

    pub fn update_mode(&self, mode: Mode) -> Result<Mode> {
        self.call("update_mode", &mode)
    }

    pub fn delete_mode(&self, id: &ModeId) -> Result<()> {
        self.run("delete_mode", id)
    }

    pub fn list_vocab(&self) -> Result<Vec<VocabEntry>> {
        self.call("list_vocab", &())
    }

    pub fn create_vocab(&self, entry: VocabEntry) -> Result<VocabEntry> {
        self.call("create_vocab", &entry)
    }

    pub fn update_vocab(&self, entry: VocabEntry) -> Result<VocabEntry> {
        self.call("update_vocab", &entry)
    }

    pub fn delete_vocab(&self, id: &VocabId) -> Result<bool> {
        self.call("delete_vocab", id)
    }

    pub fn learn_from_correction(
        &self,
        history_id: &HistoryId,
        edited_text: &str,
    ) -> Result<Option<VocabEntry>> {
        self.call::<Vec<_>>("learn_from_correction", &json!({ "id": history_id, "edited": edited_text }))
            .map(|mut all| all.pop())
    }

    pub fn undo_learned(&self, word: &LearnedWord) -> Result<bool> {
        self.call("undo_learned", word)
    }

    pub fn query_history(&self, query: &HistoryQuery) -> Result<Vec<HistoryEntry>> {
        self.call("query_history", query)
    }

    pub fn history_entry(&self, id: &HistoryId) -> Result<Option<HistoryEntry>> {
        self.call::<Vec<_>>("history_entry", id).map(|mut all| all.pop())
    }

    pub fn history(&self) -> Result<Vec<HistoryEntry>> {
        self.query_history(&HistoryQuery::default())
    }

    pub fn delete_history_entry(&self, id: &HistoryId) -> Result<bool> {
        self.call("delete_history_entry", id)
    }

    pub fn clear_history(&self) -> Result<()> {
        self.run("clear_history", &())
    }

    pub fn list_models(&self) -> Result<ModelList> {
        self.call("list_models", &())
    }

    pub fn catalog_models(&self) -> Result<Vec<ModelSpec>> {
        self.call("catalog_models", &())
    }

    pub fn installed_models(&self) -> Result<Vec<InstalledModel>> {
        self.call("installed_models", &())
    }

    pub fn start_model_download(&self, id: &ModelId) -> Result<()> {
        self.run("start_model_download", id)
    }

    pub fn start_model_spec_download(&self, spec: ModelSpec) -> Result<()> {
        self.run("start_model_spec_download", &spec)
    }

    pub fn cancel_model_download(&self, id: &ModelId) -> Result<bool> {
        self.call("cancel_model_download", id)
    }

    pub fn pull_model(&self, id: &ModelId, on_progress: Progress) -> Result<InstalledModel> {
        world::with_progress(on_progress, || self.call("pull_model", id))
    }

    pub fn pull_model_spec(&self, spec: &ModelSpec, on_progress: Progress) -> Result<InstalledModel> {
        world::with_progress(on_progress, || self.call("pull_model_spec", spec))
    }

    pub fn delete_model(&self, id: &ModelId) -> Result<()> {
        self.run("delete_model", id)
    }

    pub fn import_local_model(&self, path: &Path, kind: Option<ModelKind>) -> Result<InstalledModel> {
        self.call("import_local_model", &json!({ "path": path, "kind": kind }))
    }

    pub fn model_disk_usage(&self) -> Result<DiskUsage> {
        self.call("model_disk_usage", &())
    }

    pub fn lookup_huggingface_model(&self, url_or_ref: &str) -> Result<HuggingFaceRepo> {
        self.call("lookup_huggingface_model", &url_or_ref)
    }

    pub fn search_huggingface_models(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HuggingFaceSearchResult>> {
        self.call("search_huggingface_models", &json!({ "query": query, "limit": limit }))
    }

    pub fn inspect_huggingface_candidate(
        &self,
        candidate: HuggingFaceCandidate,
    ) -> Result<GgufInspection> {
        self.call("inspect_huggingface_candidate", &candidate)
    }

    pub fn add_huggingface_model(
        &self,
        url_or_ref: &str,
        kind: Option<ModelKind>,
    ) -> Result<InstalledModel> {
        self.call("add_huggingface_model", &json!({ "path": url_or_ref, "kind": kind }))
    }

    pub fn select_model(&self, id: &ModelId) -> Result<()> {
        self.run("select_model", id)
    }

    pub fn create_provider(&self, config: ProviderConfig) -> Result<ProviderConfig> {
        self.call("create_provider", &config)
    }

    pub fn update_provider(&self, config: ProviderConfig) -> Result<ProviderConfig> {
        self.call("update_provider", &config)
    }

    pub fn delete_provider(&self, id: &ProviderId) -> Result<()> {
        self.run("delete_provider", id)
    }

    pub fn answer(&self, system: &str, user: &str, on_part: world::Parts) -> std::result::Result<String, NoAnswer> {
        self.ask(&json!({ "system": system, "user": user }), on_part)
    }

    /// Only Blood lets a question be looked up.
    pub fn answer_or_look_up(&self, question: &Value) -> std::result::Result<String, NoAnswer> {
        self.ask(question, &mut |_| ())
    }

    pub fn connect_search(&self, key: &str) -> Result<()> {
        self.run("connect_search", &key)
    }

    pub fn disconnect_search(&self) -> Result<()> {
        self.run("disconnect_search", &())
    }

    /// Any of the calls about the servers with tools, as `blood/ffi/mac/calls.blood` has them. Only Blood has any.
    pub fn about_tools(&self, call: &str, input: &Value) -> Result<Value> {
        self.call(call, input)
    }

    pub fn test_search(&self) -> Result<ConnectionVerdict> {
        self.call::<world::Verdict>("test_search", &()).map(Into::into)
    }

    fn ask(&self, asked: &Value, on_part: world::Parts) -> std::result::Result<String, NoAnswer> {
        #[derive(serde::Deserialize)]
        struct Answered {
            text: String,
            why: Option<String>,
        }
        match world::with_parts(on_part, || self.call::<Answered>("answer", asked)) {
            Ok(Answered { text, why: None }) => Ok(text),
            Ok(Answered { why, .. }) => Err(match why.as_deref() {
                Some("Off") => NoAnswer::Off,
                Some("TooSlow") => NoAnswer::TooSlow,
                Some("Offline") => NoAnswer::Offline,
                _ => NoAnswer::Failed,
            }),
            Err(_) => Err(NoAnswer::Failed),
        }
    }

    pub fn test_provider(&self, id: &ProviderId) -> Result<ConnectionVerdict> {
        self.call::<world::Verdict>("test_provider", id).map(Into::into)
    }

    pub fn set_provider_api_key(&self, key_ref: &SecretRef, secret: &str) -> Result<()> {
        self.run("set_provider_api_key", &json!({ "key": key_ref, "secret": secret }))
    }

    pub fn delete_provider_api_key(&self, key_ref: &SecretRef) -> Result<()> {
        self.run("delete_provider_api_key", key_ref)
    }

    pub fn has_provider_api_key(&self, key_ref: &SecretRef) -> Result<bool> {
        self.call("has_provider_api_key", key_ref)
    }

    pub fn check_permission(&self, kind: PermissionKind) -> PermissionState {
        self.get("check_permission", &kind)
    }

    pub fn access(&self) -> Option<(PermissionStates, EngineStatus)> {
        let mut all: Vec<Value> = self.get("access", &());
        let mut it = all.pop()?;
        let mut read = |name: &str| {
            serde_json::from_value(it["permissions"][name].take()).unwrap()
        };
        let states = PermissionStates {
            microphone: read("microphone"),
            accessibility: read("accessibility"),
            input_monitoring: read("input_monitoring"),
        };
        let status: world::Status = serde_json::from_value(it["status"].take()).unwrap();
        Some((states, status.into()))
    }

    pub fn request_permission(&self, kind: PermissionKind) -> Result<PermissionState> {
        self.call("request_permission", &kind)
    }

    pub fn open_permission_settings(&self, kind: PermissionKind) -> Result<()> {
        self.run("open_permission_settings", &kind)
    }

    pub fn list_microphones(&self) -> Result<Vec<AudioDevice>> {
        self.call("list_microphones", &())
    }

    pub fn begin_dictation(&self, trigger: RecordingTrigger) -> Result<()> {
        self.run("begin_dictation", &trigger)
    }

    pub fn end_dictation(&self) -> Result<()> {
        self.run("end_dictation", &())
    }

    pub fn cancel_dictation(&self) -> Result<()> {
        self.run("cancel_dictation", &())
    }

    pub fn transcribe_file(
        &self,
        wav_path: &Path,
        model: Option<&ModelId>,
        mode: Option<&ModeId>,
    ) -> Result<TranscriptionRun> {
        self.call("transcribe_file", &json!({ "path": wav_path, "model": model, "mode": mode }))
    }

    pub fn polish_text(
        &self,
        text: &str,
        mode: Option<&ModeId>,
        timeout_ms: Option<u32>,
    ) -> Result<PolishRun> {
        self.polish_text_for(text, mode, timeout_ms, None)
    }

    pub fn polish_text_for(
        &self,
        text: &str,
        mode: Option<&ModeId>,
        timeout_ms: Option<u32>,
        app: Option<AppContext>,
    ) -> Result<PolishRun> {
        let app = app.map(|app| world::Seen::of(Some(app), None));
        self.call(
            "polish_text",
            &json!({ "text": text, "mode": mode, "timeout_ms": timeout_ms, "app": app }),
        )
    }

    pub fn chatgpt_status(&self) -> Result<ChatGptStatus> {
        self.call::<world::Account>("chatgpt_status", &()).map(Into::into)
    }

    pub fn start_chatgpt_sign_in(&self, another_account: bool) -> Result<String> {
        self.call("start_chatgpt_sign_in", &another_account)
    }

    pub fn cancel_chatgpt_sign_in(&self) -> Result<()> {
        self.run("cancel_chatgpt_sign_in", &())
    }

    pub fn disconnect_chatgpt(&self) -> Result<bool> {
        self.call("disconnect_chatgpt", &())
    }
}
