#[cfg(feature = "native")]
use crate::native::{NativeConfig, NativeSttEngine};
use crate::proxy::{ProxySttEngine, WorkerConfig};
use inflect_core::{
    ModelCapabilities, Result, SttEngine, SttInterrupt, SttOptions, SttStream, Transcript,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Selects whether [`TranscribeCppEngine`] delegates to the idle-exiting helper process or runs
/// `transcribe-cpp` in-process (requires the `native` cargo feature).
#[derive(Debug, Clone)]
pub enum ExecutionMode {
    Proxy(WorkerConfig),
    #[cfg(feature = "native")]
    InProcess(NativeConfig),
}

enum EngineBackend {
    Proxy(ProxySttEngine),
    #[cfg(feature = "native")]
    InProcess(NativeSttEngine),
}

/// Primary `SttEngine` backed by `transcribe-cpp`.
///
/// On desktop targets `TranscribeCppEngine::new()` defaults to [`ExecutionMode::Proxy`] so the
/// calling process never links or initializes Metal and stays near 0 MB idle memory. On iOS and
/// Android builds with the `native` feature enabled, `new()` defaults to in-process execution.
pub struct TranscribeCppEngine {
    inner: EngineBackend,
}

impl std::fmt::Debug for TranscribeCppEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.inner {
            EngineBackend::Proxy(proxy) => f
                .debug_struct("TranscribeCppEngine")
                .field("mode", &"proxy")
                .field("proxy", proxy)
                .finish(),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => f
                .debug_struct("TranscribeCppEngine")
                .field("mode", &"in_process")
                .field("native", native)
                .finish(),
        }
    }
}

impl Default for TranscribeCppEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TranscribeCppEngine {
    /// Creates an engine using the platform default execution mode:
    /// proxy on desktop, in-process on iOS/Android when compiled with `native`.
    pub fn new() -> Self {
        #[cfg(all(feature = "native", any(target_os = "ios", target_os = "android")))]
        {
            Self::in_process()
        }
        #[cfg(not(all(feature = "native", any(target_os = "ios", target_os = "android"))))]
        {
            Self::proxy()
        }
    }

    /// Creates an out-of-process proxy engine with default [`WorkerConfig`].
    pub fn proxy() -> Self {
        Self {
            inner: EngineBackend::Proxy(ProxySttEngine::new()),
        }
    }

    /// Creates an out-of-process proxy engine with explicit [`WorkerConfig`].
    pub fn with_worker_config(config: WorkerConfig) -> Self {
        Self {
            inner: EngineBackend::Proxy(ProxySttEngine::with_config(config)),
        }
    }

    /// Creates an out-of-process proxy engine pointed at a specific helper binary path.
    pub fn with_worker_path(path: impl Into<PathBuf>) -> Self {
        Self {
            inner: EngineBackend::Proxy(ProxySttEngine::with_worker_path(path)),
        }
    }

    /// Creates an in-process `transcribe-cpp` engine with default [`NativeConfig`].
    #[cfg(feature = "native")]
    pub fn in_process() -> Self {
        Self::in_process_with_config(NativeConfig::default())
    }

    /// Creates an in-process `transcribe-cpp` engine with explicit [`NativeConfig`].
    #[cfg(feature = "native")]
    pub fn in_process_with_config(config: NativeConfig) -> Self {
        Self {
            inner: EngineBackend::InProcess(NativeSttEngine::with_config(config)),
        }
    }

    pub fn from_mode(mode: ExecutionMode) -> Self {
        match mode {
            ExecutionMode::Proxy(cfg) => Self::with_worker_config(cfg),
            #[cfg(feature = "native")]
            ExecutionMode::InProcess(cfg) => Self::in_process_with_config(cfg),
        }
    }

    pub fn is_in_process(&self) -> bool {
        match &self.inner {
            EngineBackend::Proxy(_) => false,
            #[cfg(feature = "native")]
            EngineBackend::InProcess(_) => true,
        }
    }

    /// PID of the live helper process when running in proxy mode.
    pub fn worker_pid(&self) -> Option<u32> {
        match &self.inner {
            EngineBackend::Proxy(proxy) => proxy.worker_pid(),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(_) => None,
        }
    }
}

impl SttEngine for TranscribeCppEngine {
    fn load(&mut self, model_path: &Path) -> Result<()> {
        match &mut self.inner {
            EngineBackend::Proxy(proxy) => proxy.load(model_path),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.load(model_path),
        }
    }

    fn unload(&mut self) {
        match &mut self.inner {
            EngineBackend::Proxy(proxy) => proxy.unload(),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.unload(),
        }
    }

    fn set_own_voice(&mut self, model: Option<&Path>) {
        match &mut self.inner {
            EngineBackend::Proxy(proxy) => proxy.set_own_voice(model),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.set_own_voice(model),
        }
    }

    fn is_loaded(&self) -> bool {
        match &self.inner {
            EngineBackend::Proxy(proxy) => proxy.is_loaded(),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.is_loaded(),
        }
    }

    fn capabilities(&self) -> ModelCapabilities {
        match &self.inner {
            EngineBackend::Proxy(proxy) => proxy.capabilities(),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.capabilities(),
        }
    }

    fn transcribe(&mut self, audio: &[f32], opts: &SttOptions) -> Result<Transcript> {
        match &mut self.inner {
            EngineBackend::Proxy(proxy) => proxy.transcribe(audio, opts),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.transcribe(audio, opts),
        }
    }

    fn start_stream(&mut self, opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        match &mut self.inner {
            EngineBackend::Proxy(proxy) => proxy.start_stream(opts),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.start_stream(opts),
        }
    }

    fn warm_up(&mut self, model_path: &Path) -> Result<()> {
        match &mut self.inner {
            EngineBackend::Proxy(proxy) => proxy.warm_up(model_path),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.warm_up(model_path),
        }
    }

    fn interrupter(&self) -> Option<Arc<dyn SttInterrupt>> {
        match &self.inner {
            EngineBackend::Proxy(proxy) => proxy.interrupter(),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(_) => None,
        }
    }

    fn transcribe_unless_interrupted(
        &mut self,
        audio: &[f32],
        opts: &SttOptions,
        turn: u64,
    ) -> Result<Option<Transcript>> {
        match &mut self.inner {
            EngineBackend::Proxy(proxy) => proxy.transcribe_unless_interrupted(audio, opts, turn),
            #[cfg(feature = "native")]
            EngineBackend::InProcess(native) => native.transcribe(audio, opts).map(Some),
        }
    }

    fn worker_pid(&self) -> Option<u32> {
        TranscribeCppEngine::worker_pid(self)
    }
}
