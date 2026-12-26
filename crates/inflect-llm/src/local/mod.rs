#[cfg(feature = "local-llama")]
mod pipe;
#[cfg(feature = "local-llama")]
mod slot;
#[cfg(all(test, feature = "local-llama"))]
mod tests;

use crate::http::ConnectionVerdict;
#[cfg(feature = "local-llama")]
use crate::http::{elapsed_ms_u32, remaining_or_expired};
#[cfg(all(not(unix), feature = "local-llama"))]
use crate::line_reader::TimedLineReader;
#[cfg(feature = "local-llama")]
use crate::worker_protocol::{WorkerEvent, WorkerRequest};
#[cfg(all(windows, feature = "local-llama"))]
use inflect_core::windows_helper;
use inflect_core::{
    InflectError, LlmCancel, LlmProvider, LlmRequest, LlmResponse, ProviderId, Result,
};
#[cfg(feature = "local-llama")]
use pipe::{CancelWrite, LineRead, SendError, WorkerStdin, configure_pipes, read_line_until};
#[cfg(feature = "local-llama")]
use slot::{WorkerGuard, WorkerSlot};
#[cfg(feature = "local-llama")]
use std::env;
#[cfg(feature = "local-llama")]
use std::fs::File;
#[cfg(feature = "local-llama")]
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(all(unix, feature = "local-llama"))]
use std::process::ChildStdout;
#[cfg(feature = "local-llama")]
use std::process::{Child, Command, Stdio};
#[cfg(feature = "local-llama")]
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const WORKER_BINARY_NAME: &str = "inflect-llm-worker";
pub const WORKER_BINARY_ENV: &str = "INFLECT_LLM_WORKER";
/// The Mac app's helper for Apple's on-device model (apps/macos/AppleModel). It speaks the same
/// protocol and has no model file.
const APPLE_WORKER_BINARY_NAME: &str = "inflect-apple-worker";
const APPLE_WORKER_BINARY_ENV: &str = "INFLECT_APPLE_WORKER";
/// How an error of that helper starts where this Mac cannot run the model.
pub const APPLE_MODEL_UNAVAILABLE: &str = "apple model unavailable";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Helper {
    Llama,
    Apple,
}

#[derive(Debug, Clone)]
pub struct LocalLlamaOptions {
    pub unload_after_idle: Option<Duration>,
    pub context_size: u32,
    pub n_gpu_layers: u32,
    pub threads: Option<i32>,
    pub worker_binary: Option<PathBuf>,
}

impl Default for LocalLlamaOptions {
    fn default() -> Self {
        Self {
            unload_after_idle: Some(Duration::from_secs(300)),
            context_size: 2048,
            n_gpu_layers: u32::MAX,
            threads: None,
            worker_binary: None,
        }
    }
}

#[derive(Clone)]
pub struct LocalLlamaProvider {
    id: ProviderId,
    model_path: PathBuf,
    options: LocalLlamaOptions,
    helper: Helper,
    #[cfg(feature = "local-llama")]
    worker: Arc<WorkerSlot>,
}

impl std::fmt::Debug for LocalLlamaProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalLlamaProvider")
            .field("id", &self.id)
            .field("model_path", &self.model_path)
            .field("options", &self.options)
            .finish()
    }
}

impl LocalLlamaProvider {
    pub fn new(id: ProviderId, model_path: PathBuf) -> Self {
        Self::with_options(id, model_path, LocalLlamaOptions::default())
    }

    pub fn with_options(id: ProviderId, model_path: PathBuf, options: LocalLlamaOptions) -> Self {
        Self {
            id,
            model_path,
            options,
            helper: Helper::Llama,
            #[cfg(feature = "local-llama")]
            worker: Arc::new(WorkerSlot::new()),
        }
    }

    /// Apple's on-device model, when its helper is beside this program. Whether this Mac can run
    /// the model is known once the helper has started.
    #[cfg(feature = "local-llama")]
    pub fn apple() -> Option<Self> {
        let worker_binary = locate_helper(APPLE_WORKER_BINARY_NAME, APPLE_WORKER_BINARY_ENV)
            .filter(|_| cfg!(target_os = "macos"))?;
        let options = LocalLlamaOptions {
            unload_after_idle: None,
            worker_binary: Some(worker_binary),
            ..LocalLlamaOptions::default()
        };
        Some(Self {
            helper: Helper::Apple,
            ..Self::with_options(ProviderId::local(), PathBuf::new(), options)
        })
    }

    #[cfg(feature = "local-llama")]
    fn check_model_file(&self) -> std::result::Result<(), String> {
        match self.helper {
            Helper::Llama => validate_gguf_file(&self.model_path),
            Helper::Apple => Ok(()),
        }
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn options(&self) -> &LocalLlamaOptions {
        &self.options
    }

    pub fn is_loaded(&self) -> bool {
        self.worker_pid().is_some()
    }

    pub fn is_ready_now(&self) -> bool {
        #[cfg(feature = "local-llama")]
        {
            let dead = {
                let mut state = self.worker.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.busy || state.unloading > 0 {
                    return false;
                }
                if let Some(proc) = state.worker.as_mut() {
                    if proc.is_alive() {
                        return true;
                    }
                    state.live_pid = None;
                    state.live_stdin = None;
                    state.worker.take()
                } else {
                    None
                }
            };
            drop(dead);
            false
        }
        #[cfg(not(feature = "local-llama"))]
        {
            false
        }
    }

    pub fn worker_pid(&self) -> Option<u32> {
        #[cfg(feature = "local-llama")]
        {
            let dead = {
                let mut state = self.worker.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.busy {
                    return state.live_pid;
                }
                if let Some(proc) = state.worker.as_mut() {
                    if proc.is_alive() {
                        return Some(proc.child.id());
                    }
                    state.live_pid = None;
                    state.live_stdin = None;
                    state.worker.take()
                } else {
                    None
                }
            };
            drop(dead);
            None
        }
        #[cfg(not(feature = "local-llama"))]
        {
            None
        }
    }

    pub fn warm(&self, deadline: Instant) -> Result<()> {
        #[cfg(not(feature = "local-llama"))]
        {
            let _ = deadline;
            Err(InflectError::Llm(
                "local llama support is disabled in this build".to_owned(),
            ))
        }
        #[cfg(feature = "local-llama")]
        {
            let _ = remaining_or_expired(deadline)?;
            self.check_model_file().map_err(InflectError::Llm)?;

            let mut guard = self.worker.lock_until(deadline, None)?;
            guard.check_alive();
            if guard.worker.is_some() {
                return Ok(());
            }

            let worker_bin = locate_worker_binary(self.options.worker_binary.as_deref())?;
            let spawned = WorkerProcess::spawn(
                &worker_bin,
                &self.model_path,
                &self.options,
                deadline,
                &self.worker,
                guard.unload_gen,
            )?;
            guard.worker = Some(spawned);
            if guard.is_unloaded() {
                return Err(InflectError::Llm("local llama worker unloaded".to_owned()));
            }
            Ok(())
        }
    }

    pub fn unload(&self) {
        #[cfg(feature = "local-llama")]
        {
            self.worker.unload();
        }
    }

    pub fn test_connection(&self, _timeout: Duration) -> ConnectionVerdict {
        #[cfg(not(feature = "local-llama"))]
        {
            ConnectionVerdict::Unreachable {
                detail: "local llama support is disabled in this build".to_owned(),
            }
        }
        #[cfg(feature = "local-llama")]
        {
            if let Err(detail) = self.check_model_file() {
                return ConnectionVerdict::WrongModel { detail };
            }
            match locate_worker_binary(self.options.worker_binary.as_deref()) {
                Ok(_) => ConnectionVerdict::Works,
                Err(err) => ConnectionVerdict::Unreachable {
                    detail: err.to_string(),
                },
            }
        }
    }
}

impl LlmProvider for LocalLlamaProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn warm(&self, deadline: Instant) -> Result<()> {
        LocalLlamaProvider::warm(self, deadline)
    }

    fn unload(&self) {
        LocalLlamaProvider::unload(self);
    }

    fn worker_pid(&self) -> Option<u32> {
        LocalLlamaProvider::worker_pid(self)
    }

    fn is_ready_now(&self) -> bool {
        LocalLlamaProvider::is_ready_now(self)
    }

    fn is_made_for_dictation(&self) -> bool {
        inflect_core::is_made_for_dictation(&self.model_path)
    }

    /// The helper keeps the state of the last prompt and reuses the part a new prompt shares
    /// with it. A request that stops after one token leaves the instructions read.
    fn prime(&self, req: &LlmRequest) -> Result<()> {
        #[cfg(not(feature = "local-llama"))]
        {
            let _ = req;
            Err(InflectError::Llm(
                "local llama support is disabled in this build".to_owned(),
            ))
        }
        #[cfg(feature = "local-llama")]
        {
            let started = Instant::now();
            let _ = remaining_or_expired(req.deadline)?;
            self.check_model_file().map_err(InflectError::Llm)?;

            let mut guard = self.worker.lock_until(req.deadline, None)?;
            guard.check_alive();
            if guard.worker.as_ref().is_some_and(|worker| {
                worker.held_instructions.as_deref() == Some(req.system_prompt.as_str())
            }) {
                return Ok(());
            }

            let read_only = LlmRequest {
                max_tokens: 1,
                ..req.clone()
            };
            self.complete_with_guard(&mut guard, &read_only, None, started, &mut |_| {})
                .map(|_| ())
        }
    }

    fn cancel_in_flight(&self) {
        #[cfg(feature = "local-llama")]
        {
            drop(self.worker.state.lock().unwrap_or_else(|e| e.into_inner()));
            self.worker.available.notify_all();
        }
    }

    fn complete(&self, req: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        self.complete_inner(req, None, on_token)
    }

    fn complete_cancellable(
        &self,
        req: &LlmRequest,
        cancel: &LlmCancel,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse> {
        self.complete_inner(req, Some(cancel), on_token)
    }
}

impl LocalLlamaProvider {
    fn complete_inner(
        &self,
        req: &LlmRequest,
        cancel: Option<&LlmCancel>,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse> {
        #[cfg(not(feature = "local-llama"))]
        {
            let _ = (req, cancel, on_token);
            Err(InflectError::Llm(
                "local llama support is disabled in this build".to_owned(),
            ))
        }
        #[cfg(feature = "local-llama")]
        {
            let started = Instant::now();
            if cancel.is_some_and(LlmCancel::is_cancelled) {
                return Err(InflectError::Llm(
                    "local llama request cancelled".to_owned(),
                ));
            }
            let _ = remaining_or_expired(req.deadline)?;
            self.check_model_file().map_err(InflectError::Llm)?;

            let mut guard = self.worker.lock_until(req.deadline, cancel)?;
            self.complete_with_guard(&mut guard, req, cancel, started, on_token)
        }
    }

    #[cfg(feature = "local-llama")]
    fn complete_with_guard(
        &self,
        guard: &mut WorkerGuard<'_>,
        req: &LlmRequest,
        cancel: Option<&LlmCancel>,
        started: Instant,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse> {
        guard.check_alive();

        if guard.worker.is_none() {
            let worker_bin = locate_worker_binary(self.options.worker_binary.as_deref())?;
            let spawned = WorkerProcess::spawn(
                &worker_bin,
                &self.model_path,
                &self.options,
                req.deadline,
                &self.worker,
                guard.unload_gen,
            )?;
            guard.worker = Some(spawned);
        }

        if guard.is_unloaded() {
            return Err(InflectError::Llm("local llama worker unloaded".to_owned()));
        }
        if cancel.is_some_and(LlmCancel::is_cancelled) {
            return Err(InflectError::Llm(
                "local llama request cancelled".to_owned(),
            ));
        }

        let remaining = remaining_or_expired(req.deadline)?;
        let request_id = self.worker.next_request_id();
        let proc = guard.worker.as_mut().expect("worker just spawned");

        let wire_req = WorkerRequest::Complete {
            id: request_id,
            system_prompt: req.system_prompt.clone(),
            user_prompt: req.user_prompt.clone(),
            max_tokens: req.max_tokens.max(1),
            temperature: req.temperature,
            timeout_ms: u64::try_from(remaining.as_millis())
                .unwrap_or(u64::MAX)
                .max(1),
        };

        if let Err(err) = proc.stdin.write_request(&wire_req, req.deadline, cancel) {
            return match err {
                SendError::BeforeWrite(err) => Err(err),
                // The watchdog stopped a write to a live helper, so there is no exit status to read.
                #[cfg(windows)]
                SendError::Stopped(err) => {
                    guard.kill_and_reap();
                    Err(err)
                }
                SendError::Dirty(err) => {
                    #[cfg(windows)]
                    if let Some(message) = proc.missing_dll_message("unexpectedly mid-generation") {
                        guard.kill_and_reap();
                        return Err(InflectError::Llm(message));
                    }
                    guard.kill_and_reap();
                    Err(err)
                }
            };
        }

        // What the helper has read is known again once it is done with this request.
        if proc.held_instructions.as_ref() != Some(&req.system_prompt) {
            proc.held_instructions = None;
        }
        let mut cancel_sent = false;
        let mut full_text = String::new();
        loop {
            // A Windows read hands back a line already queued even after the deadline, and a
            // read only times out once the queue is empty. Checking here on every pass keeps a
            // backlog or a slow token callback from running past the deadline.
            #[cfg(not(unix))]
            if Instant::now() >= req.deadline {
                guard.kill_and_reap();
                return Err(InflectError::Network("request deadline expired".to_owned()));
            }

            if let Some(cancel) = cancel
                && !cancel_sent
                && cancel.is_cancelled()
            {
                match proc.stdin.try_write_cancel(request_id, req.deadline) {
                    CancelWrite::Sent => cancel_sent = true,
                    #[cfg(unix)]
                    CancelWrite::WouldBlock => {}
                    CancelWrite::Dirty => {
                        guard.kill_and_reap();
                        return Err(InflectError::Llm(
                            "local llama request cancelled".to_owned(),
                        ));
                    }
                    #[cfg(windows)]
                    CancelWrite::Expired => {
                        guard.kill_and_reap();
                        return Err(InflectError::Network("request deadline expired".to_owned()));
                    }
                }
            }

            let read_deadline = match cancel {
                Some(_) if !cancel_sent => req.deadline.min(Instant::now() + CANCEL_POLL_SLICE),
                _ => req.deadline,
            };

            let line = match proc.read_line_until(read_deadline) {
                Ok(LineRead::Line(line)) => line,
                Ok(LineRead::Eof) => {
                    #[cfg(windows)]
                    if let Some(message) = proc.missing_dll_message("unexpectedly mid-generation") {
                        guard.kill_and_reap();
                        return Err(InflectError::Llm(message));
                    }
                    guard.kill_and_reap();
                    return Err(InflectError::Llm(
                        "local llama worker exited unexpectedly mid-generation".to_owned(),
                    ));
                }
                Ok(LineRead::TimedOut) => {
                    if cancel.is_none() || Instant::now() >= req.deadline {
                        guard.kill_and_reap();
                        return Err(InflectError::Network("request deadline expired".to_owned()));
                    }
                    continue;
                }
                Err(err) => {
                    guard.kill_and_reap();
                    return Err(err);
                }
            };

            // The Cancel write above can block until the deadline, and a read still hands back a
            // line queued before it, so check again before the line is used.
            #[cfg(not(unix))]
            if Instant::now() >= req.deadline {
                guard.kill_and_reap();
                return Err(InflectError::Network("request deadline expired".to_owned()));
            }

            let event: WorkerEvent = match serde_json::from_str(&line) {
                Ok(ev) => ev,
                Err(err) => {
                    guard.kill_and_reap();
                    return Err(InflectError::Llm(format!(
                        "malformed response from local llama worker: {err}"
                    )));
                }
            };

            match event {
                WorkerEvent::Token { text } => {
                    if !text.is_empty() {
                        on_token(&text);
                        full_text.push_str(&text);
                    }
                }
                WorkerEvent::Done {
                    infer_ms,
                    prompt_tokens,
                    completion_tokens,
                } => {
                    let total_ms = elapsed_ms_u32(started).max(infer_ms);
                    proc.held_instructions = Some(req.system_prompt.clone());
                    return Ok(LlmResponse {
                        text: full_text,
                        infer_ms: total_ms,
                        prompt_tokens,
                        completion_tokens,
                    });
                }
                WorkerEvent::Cancelled => {
                    return Err(InflectError::Llm(
                        "local llama request cancelled".to_owned(),
                    ));
                }
                WorkerEvent::Error { message } => {
                    guard.kill_and_reap();
                    return Err(InflectError::Llm(message));
                }
                WorkerEvent::Ready { .. } => {}
            }
        }
    }
}

/// How often a cancellable request looks at its cancel. On Windows a timed wait usually wakes
/// on the system timer, about every 16 ms, so a slice there lasts about 16 ms, not 2.
#[cfg(feature = "local-llama")]
const CANCEL_POLL_SLICE: Duration = Duration::from_millis(2);

#[cfg(feature = "local-llama")]
fn validate_gguf_file(path: &Path) -> std::result::Result<(), String> {
    if !path.is_file() {
        return Err(format!("local GGUF model not found at {}", path.display()));
    }
    let mut file = File::open(path)
        .map_err(|err| format!("failed to open local model {}: {err}", path.display()))?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)
        .map_err(|err| format!("failed to read GGUF header from {}: {err}", path.display()))?;
    if &magic != b"GGUF" {
        return Err(format!(
            "file {} is not a valid GGUF model (missing GGUF magic header)",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(feature = "local-llama")]
pub(crate) fn locate_worker_binary(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Ok(path.to_path_buf());
        }
        return Err(InflectError::Llm(format!(
            "configured local llama worker binary not found at {}",
            path.display()
        )));
    }

    locate_helper(WORKER_BINARY_NAME, WORKER_BINARY_ENV).ok_or_else(|| {
        InflectError::Llm(format!(
            "local llama worker binary '{WORKER_BINARY_NAME}{}' not found; build it with `cargo build --release -p inflect-llm --features local-llama-worker --bin {WORKER_BINARY_NAME}`",
            env::consts::EXE_SUFFIX
        ))
    })
}

/// The helper `name`: the one `variable` names, or one beside this program or on the PATH.
#[cfg(feature = "local-llama")]
fn locate_helper(name: &str, variable: &str) -> Option<PathBuf> {
    if let Some(from_env) = env::var_os(variable)
        && !from_env.is_empty()
    {
        let p = PathBuf::from(from_env);
        if p.is_file() {
            return Some(p);
        }
    }

    let bin_name = format!("{name}{}", env::consts::EXE_SUFFIX);
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let direct = dir.join(&bin_name);
        if direct.is_file() {
            return Some(direct);
        }
        if let Some(parent) = dir.parent() {
            let sibling = parent.join(&bin_name);
            if sibling.is_file() {
                return Some(sibling);
            }
            let helpers = parent.join("Helpers").join(&bin_name);
            if helpers.is_file() {
                return Some(helpers);
            }
        }
    }

    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(&bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

#[cfg(feature = "local-llama")]
struct WorkerProcess {
    child: Child,
    stdin: Arc<WorkerStdin>,
    #[cfg(unix)]
    stdout: ChildStdout,
    #[cfg(unix)]
    read_buf: Vec<u8>,
    /// Windows pipes have no poll, so a thread reads the helper's lines into a channel.
    #[cfg(not(unix))]
    stdout: TimedLineReader,
    /// Instructions of the last request this helper finished. It still holds their state.
    held_instructions: Option<String>,
}

#[cfg(feature = "local-llama")]
impl WorkerProcess {
    fn spawn(
        worker_bin: &Path,
        model_path: &Path,
        options: &LocalLlamaOptions,
        deadline: Instant,
        slot: &WorkerSlot,
        unload_gen: u64,
    ) -> Result<Self> {
        let mut cmd = Command::new(worker_bin);
        cmd.arg("--model")
            .arg(model_path)
            .arg("--ctx")
            .arg(options.context_size.to_string())
            .arg("--gpu-layers")
            .arg(options.n_gpu_layers.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        if let Some(threads) = options.threads {
            cmd.arg("--threads").arg(threads.to_string());
        }
        if let Some(idle) = options.unload_after_idle {
            let idle_ms = u64::try_from(idle.as_millis()).unwrap_or(u64::MAX).max(1);
            cmd.arg("--idle-timeout-ms").arg(idle_ms.to_string());
        }

        #[cfg(windows)]
        {
            windows_helper::ensure_parent_error_mode();
            windows_helper::hide_console(&mut cmd);
        }

        let mut child = cmd.spawn().map_err(|err| {
            InflectError::Llm(format!(
                "failed to start local llama worker {}: {err}",
                worker_bin.display()
            ))
        })?;

        #[cfg(windows)]
        windows_helper::assign_to_kill_on_close_job("llm", &child);

        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(InflectError::Llm(
                "failed to capture local llama worker stdin".to_owned(),
            ));
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(InflectError::Llm(
                "failed to capture local llama worker stdout".to_owned(),
            ));
        };

        if let Err(err) = configure_pipes(&stdin, &stdout) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }

        #[cfg(not(unix))]
        let stdout = match TimedLineReader::spawn(format!("inflect-llm-rx-{}", child.id()), stdout)
        {
            Ok(reader) => reader,
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(err);
            }
        };

        #[cfg(unix)]
        let stdin = Arc::new(WorkerStdin::new(stdin));
        #[cfg(windows)]
        let stdin = Arc::new(WorkerStdin::new(stdin, child.id()));
        let mut proc = Self {
            child,
            stdin,
            stdout,
            #[cfg(unix)]
            read_buf: Vec::with_capacity(1024),
            held_instructions: None,
        };
        if !slot.register_live_worker(unload_gen, proc.child.id(), Arc::clone(&proc.stdin)) {
            proc.kill_and_reap();
            return Err(InflectError::Llm("local llama worker unloaded".to_owned()));
        }

        let ready_line = match proc.read_line_until(deadline) {
            Ok(LineRead::Line(line)) => line,
            Ok(LineRead::Eof) => {
                slot.clear_live_worker();
                #[cfg(windows)]
                if let Some(message) = proc.missing_dll_message("before becoming ready") {
                    proc.kill_and_reap();
                    return Err(InflectError::Llm(message));
                }
                proc.kill_and_reap();
                return Err(InflectError::Llm(
                    "local llama worker exited before becoming ready".to_owned(),
                ));
            }
            Ok(LineRead::TimedOut) => {
                slot.clear_live_worker();
                proc.kill_and_reap();
                return Err(InflectError::Network("request deadline expired".to_owned()));
            }
            Err(err) => {
                slot.clear_live_worker();
                proc.kill_and_reap();
                return Err(err);
            }
        };

        let event: WorkerEvent = match serde_json::from_str(&ready_line) {
            Ok(ev) => ev,
            Err(err) => {
                slot.clear_live_worker();
                proc.kill_and_reap();
                return Err(InflectError::Llm(format!(
                    "invalid ready handshake from local llama worker: {err}"
                )));
            }
        };

        match event {
            WorkerEvent::Ready { .. } => Ok(proc),
            WorkerEvent::Error { message } => {
                slot.clear_live_worker();
                proc.kill_and_reap();
                Err(InflectError::Llm(message))
            }
            other => {
                slot.clear_live_worker();
                proc.kill_and_reap();
                Err(InflectError::Llm(format!(
                    "unexpected startup event from local llama worker: {other:?}"
                )))
            }
        }
    }

    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    #[cfg(unix)]
    fn read_line_until(&mut self, deadline: Instant) -> Result<LineRead> {
        read_line_until(&mut self.stdout, &mut self.read_buf, deadline)
    }

    #[cfg(not(unix))]
    fn read_line_until(&mut self, deadline: Instant) -> Result<LineRead> {
        read_line_until(&mut self.stdout, deadline)
    }

    /// Windows reports a helper it could not load, for want of a DLL, only through its exit
    /// status. Waits up to 50 ms for that status.
    #[cfg(windows)]
    fn missing_dll_message(&mut self, stage: &str) -> Option<String> {
        let deadline = Instant::now() + Duration::from_millis(50);
        let code = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break status.code(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                _ => break None,
            }
        };
        is_missing_dll_exit_code(code).then(|| format_worker_exit_message(stage, code))
    }

    fn shutdown(&mut self) {
        let deadline = Instant::now() + Duration::from_millis(500);
        let sent = self
            .stdin
            .write_request(
                &WorkerRequest::Shutdown,
                Instant::now() + Duration::from_millis(100),
                None,
            )
            .is_ok();
        self.stdin.close();
        if sent {
            while Instant::now() < deadline {
                if !self.is_alive() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        self.kill_and_reap();
    }

    fn kill_and_reap(&mut self) {
        self.stdin.close();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(feature = "local-llama")]
impl Drop for WorkerProcess {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// `STATUS_DLL_NOT_FOUND`: Windows could not load a DLL the helper needs.
#[cfg(all(any(windows, test), feature = "local-llama"))]
const WINDOWS_STATUS_DLL_NOT_FOUND: u32 = 0xC000_0135;

#[cfg(all(any(windows, test), feature = "local-llama"))]
fn is_missing_dll_exit_code(code: Option<i32>) -> bool {
    code.is_some_and(|c| c as u32 == WINDOWS_STATUS_DLL_NOT_FOUND)
}

#[cfg(all(any(windows, test), feature = "local-llama"))]
fn format_worker_exit_message(stage: &str, exit_code: Option<i32>) -> String {
    if is_missing_dll_exit_code(exit_code) {
        return format!(
            "local llama worker failed to start ({stage}): a required DLL is missing (exit status: 0xC0000135)"
        );
    }
    format!("local llama worker exited {stage}")
}
