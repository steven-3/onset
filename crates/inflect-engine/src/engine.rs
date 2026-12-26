use crate::adapters::EngineAdapters;
use crate::log::{DEFAULT_LOG_SHUTDOWN_TIMEOUT, LogHandle, LogMode, UpdateStep};
use crate::runtime::{AppInFront, EngineMsg, spawn_runtime};
use inflect_core::{
    DataPaths, DiagnosticsProcess, DiagnosticsSnapshot, FailureKind, FailureReason, HotkeyArmState,
    HotkeyState, InflectError, InstalledModel, ModeId, ModelSpec, PermissionState, Result, Timings,
};
use serde::{Deserialize, Serialize};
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

    pub fn shutdown(&self) -> Result<()> {
        self.inner.shutdown()
    }

    pub fn diagnostics(&self) -> DiagnosticsSnapshot {
        self.ask(|engine| engine.compute_diagnostics())
            .unwrap_or(DiagnosticsSnapshot {
                process: self.inner.process,
                microphone: PermissionState::NotDetermined,
                accessibility_trusted: false,
                listen_event_access: false,
                post_event_access: false,
                secure_keyboard_input: false,
                hotkey: HotkeyState::NotStarted,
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
        self.send(EngineMsg::LogHotkeyArmState { state, reason });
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
        self.send(EngineMsg::LogUpdate {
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
        self.send(EngineMsg::AppInFront { app });
    }

    /// Does nothing when the engine is shut down.
    pub(crate) fn send(&self, message: EngineMsg) {
        let _ = self.inner.tx.send(message);
    }
}
