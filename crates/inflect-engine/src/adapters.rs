use inflect_audio::{MicAudioSource, WavAudioSource};
use inflect_core::{
    AudioSource, ComputerMemory, DataPaths, DownloadProgress, FrontApp, HotkeyListener,
    InstalledModel, LlmProvider, ModelId, ModelKind, ModelSpec, Permissions, ProviderConfig,
    Result, SecretStore, SttEngine, TextInjector, WarmPolicy,
};
use inflect_llm::{
    ChatGptEndpoints, ConnectionVerdict, LocalLlamaOptions, LocalLlamaProvider,
    ProviderBuildOptions, build_provider_with_options, test_connection_with_options,
};
use inflect_models::{
    DiskUsage, DownloadCancel, GgufInspection, HuggingFaceCandidate, HuggingFaceClient,
    HuggingFaceRepo, HuggingFaceSearchResult, ModelStore, RETRY_DELAYS,
};
use inflect_platform::{
    PlatformFrontApp, PlatformHotkeyListener, PlatformMemory, PlatformPermissions,
    PlatformSecretStore, PlatformTextInjector,
};
use inflect_stt::TranscribeCppEngine;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub const AUDIO_WAV_ENV: &str = "INFLECT_AUDIO_WAV";

pub trait LlmProviderFactory: Send + Sync {
    fn build(
        &self,
        config: &ProviderConfig,
        secrets: &dyn SecretStore,
        warm: WarmPolicy,
    ) -> Result<Arc<dyn LlmProvider>>;

    fn test_connection(
        &self,
        config: &ProviderConfig,
        secrets: &dyn SecretStore,
        timeout: Duration,
    ) -> ConnectionVerdict;

    /// Where the engine signs in to a ChatGPT plan and sends to it. That provider is not built
    /// here: see [`inflect_llm::ChatGptAccount`].
    fn chatgpt_endpoints(&self) -> ChatGptEndpoints {
        ChatGptEndpoints::default()
    }

    /// Apple's on-device model, where the app brings the helper for it.
    fn build_apple(&self) -> Option<Arc<dyn LlmProvider>> {
        None
    }
}

#[derive(Debug, Clone)]
pub struct RealLlmProviderFactory {
    models_dir: PathBuf,
}

impl RealLlmProviderFactory {
    pub fn new(models_dir: PathBuf) -> Self {
        Self { models_dir }
    }

    fn build_options(&self, _warm: WarmPolicy) -> ProviderBuildOptions {
        ProviderBuildOptions {
            models_dir: Some(self.models_dir.clone()),
            local_options: LocalLlamaOptions {
                // EngineActor owns session-aware idle unload for both STT and LLM helpers.
                // Passing an independent stdin idle timeout to the worker would let it exit
                // mid-dictation whenever a spoken utterance outlasts unload_after_idle_secs.
                unload_after_idle: None,
                ..LocalLlamaOptions::default()
            },
        }
    }
}

impl LlmProviderFactory for RealLlmProviderFactory {
    fn build(
        &self,
        config: &ProviderConfig,
        secrets: &dyn SecretStore,
        warm: WarmPolicy,
    ) -> Result<Arc<dyn LlmProvider>> {
        let options = self.build_options(warm);
        let provider = build_provider_with_options(config, secrets, &options)?;
        Ok(Arc::from(provider))
    }

    fn test_connection(
        &self,
        config: &ProviderConfig,
        secrets: &dyn SecretStore,
        timeout: Duration,
    ) -> ConnectionVerdict {
        let options = self.build_options(WarmPolicy::default());
        test_connection_with_options(config, secrets, &options, timeout)
    }

    fn build_apple(&self) -> Option<Arc<dyn LlmProvider>> {
        Some(Arc::new(LocalLlamaProvider::apple()?))
    }
}

pub trait ModelRepository: Send + Sync {
    fn catalog(&self) -> Result<Vec<ModelSpec>>;
    fn list_installed(&self) -> Result<Vec<InstalledModel>>;
    fn find_installed(&self, id: &ModelId) -> Result<Option<InstalledModel>>;
    fn pull_cancellable(
        &self,
        id: &ModelId,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel>;
    fn pull_spec(
        &self,
        spec: &ModelSpec,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel>;
    /// See `RETRY_DELAYS`.
    fn retry_delays(&self) -> &[Duration] {
        &RETRY_DELAYS
    }
    fn import_local(&self, path: &Path, kind: Option<ModelKind>) -> Result<InstalledModel>;
    fn remove(&self, id: &ModelId) -> Result<bool>;
    fn disk_usage(&self) -> Result<DiskUsage>;
    fn lookup_huggingface(&self, url_or_ref: &str) -> Result<HuggingFaceRepo>;
    fn search_huggingface(&self, query: &str, limit: usize)
    -> Result<Vec<HuggingFaceSearchResult>>;
    fn inspect_huggingface(&self, candidate: &HuggingFaceCandidate) -> Result<GgufInspection>;
}

#[derive(Debug, Clone)]
pub struct RealModelRepository {
    store: ModelStore,
    hf: HuggingFaceClient,
}

impl RealModelRepository {
    pub fn new(paths: DataPaths) -> Self {
        Self {
            store: ModelStore::new(paths),
            hf: HuggingFaceClient::new(),
        }
    }
}

impl ModelRepository for RealModelRepository {
    fn catalog(&self) -> Result<Vec<ModelSpec>> {
        self.store.catalog()
    }

    fn list_installed(&self) -> Result<Vec<InstalledModel>> {
        self.store.list_installed()
    }

    fn find_installed(&self, id: &ModelId) -> Result<Option<InstalledModel>> {
        self.store.find_installed(id)
    }

    fn pull_cancellable(
        &self,
        id: &ModelId,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        self.store.pull_cancellable(id, cancel, on_progress)
    }

    fn pull_spec(
        &self,
        spec: &ModelSpec,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        self.store.pull_spec(spec, cancel, on_progress)
    }

    fn import_local(&self, path: &Path, kind: Option<ModelKind>) -> Result<InstalledModel> {
        match kind {
            Some(explicit) => self.store.import_local_as(path, explicit),
            None => self.store.import_local(path),
        }
    }

    fn remove(&self, id: &ModelId) -> Result<bool> {
        self.store.remove(id)
    }

    fn disk_usage(&self) -> Result<DiskUsage> {
        self.store.disk_usage()
    }

    fn lookup_huggingface(&self, url_or_ref: &str) -> Result<HuggingFaceRepo> {
        self.hf.lookup(url_or_ref)
    }

    fn search_huggingface(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HuggingFaceSearchResult>> {
        self.hf.search(query, limit)
    }

    fn inspect_huggingface(&self, candidate: &HuggingFaceCandidate) -> Result<GgufInspection> {
        self.hf.inspect_candidate(candidate)
    }
}

pub struct EngineAdapters {
    pub audio: Box<dyn AudioSource>,
    pub stt: Box<dyn SttEngine>,
    pub hotkey: Box<dyn HotkeyListener>,
    pub injector: Box<dyn TextInjector>,
    pub permissions: Box<dyn Permissions>,
    pub front_app: Box<dyn FrontApp>,
    pub secrets: Box<dyn SecretStore>,
    pub llm_factory: Arc<dyn LlmProviderFactory>,
    pub models: Arc<dyn ModelRepository>,
    pub memory: Box<dyn ComputerMemory>,
}

impl EngineAdapters {
    pub fn default_for_paths(paths: &DataPaths) -> Self {
        let warm = crate::settings_store::SettingsStore::new(paths.settings_path())
            .load()
            .map(|s| s.warm)
            .unwrap_or_default();
        Self::default_for_paths_with_warm(paths, warm)
    }

    pub fn default_for_paths_with_warm(paths: &DataPaths, warm: WarmPolicy) -> Self {
        let audio: Box<dyn AudioSource> = match env::var_os(AUDIO_WAV_ENV).filter(|v| !v.is_empty())
        {
            Some(wav_path) => Box::new(WavAudioSource::realtime(PathBuf::from(wav_path))),
            None => Box::new(MicAudioSource::with_warm_policy(warm)),
        };
        Self {
            audio,
            stt: Box::new(TranscribeCppEngine::new()),
            hotkey: Box::new(PlatformHotkeyListener::new()),
            injector: Box::new(PlatformTextInjector::new()),
            permissions: Box::new(PlatformPermissions::new()),
            front_app: Box::new(PlatformFrontApp::new()),
            secrets: Box::new(PlatformSecretStore::new()),
            llm_factory: Arc::new(RealLlmProviderFactory::new(paths.models_dir())),
            models: Arc::new(RealModelRepository::new(paths.clone())),
            memory: Box::new(PlatformMemory::new()),
        }
    }

    pub fn with_audio_wav(mut self, path: impl Into<PathBuf>) -> Self {
        self.audio = Box::new(WavAudioSource::realtime(path));
        self
    }
}
