use crate::framing::{DEFAULT_MAX_FRAME_BYTES, FrameError, read_frame};
use crate::protocol::{
    LoadedInfo, Request, Response, WireError, WireErrorKind, decode_response, write_request,
    write_stream_feed, write_transcribe_chunk,
};
use crate::vad::samples_to_ms;
use inflect_core::{
    InflectError, LiveText, ModelCapabilities, Result, SttEngine, SttInterrupt, SttOptions,
    SttStream, Transcript,
};
use std::env;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Environment variable overriding the path to the `inflect-stt-worker` helper binary.
pub const INFLECT_STT_WORKER_ENV: &str = "INFLECT_STT_WORKER";

const WORKER_BIN_NAME: &str = if cfg!(windows) {
    "inflect-stt-worker.exe"
} else {
    "inflect-stt-worker"
};

/// Maximum samples per binary audio frame so writes never exceed OS pipe capacity before an ack.
const AUDIO_CHUNK_SAMPLES: usize = 4_096;

#[derive(Debug, Clone)]
pub struct WorkerConfig {
    /// Explicit helper binary path. Takes precedence over `INFLECT_STT_WORKER` and exe lookup.
    pub worker_path: Option<PathBuf>,
    /// Extra command-line arguments passed to the helper binary.
    pub worker_args: Vec<String>,
    /// Timeout for starting the helper and loading a model.
    pub load_timeout: Duration,
    /// Timeout for an answer that takes no decoding. A pass gets more, by its length.
    pub request_timeout: Duration,
    /// Timeout for one-time Metal shader warm-up.
    pub warm_up_timeout: Duration,
    /// Grace period for clean exit after sending `Shutdown` before killing the helper.
    pub shutdown_grace: Duration,
    /// How long the helper may take to end a pass it was told to end. One that takes longer hangs.
    /// It is ended, and the dictation that waits for the recognizer gets a new one. Whisper's
    /// encoder ends only when it is done, which takes seconds on a slow computer.
    pub interrupt_grace: Duration,
    /// Maximum binary frame payload length in bytes.
    pub max_frame_bytes: usize,
    /// Forward helper stderr to this process's stderr instead of `/dev/null`.
    pub inherit_stderr: bool,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            worker_path: None,
            worker_args: Vec::new(),
            load_timeout: Duration::from_secs(30),
            request_timeout: Duration::from_secs(30),
            warm_up_timeout: Duration::from_secs(60),
            shutdown_grace: Duration::from_secs(2),
            interrupt_grace: Duration::from_secs(10),
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
            inherit_stderr: false,
        }
    }
}

/// Resolves the helper binary path from explicit config, `INFLECT_STT_WORKER`, or beside `current_exe`.
pub fn resolve_worker_path(config: &WorkerConfig) -> Result<PathBuf> {
    if let Some(explicit) = &config.worker_path {
        if explicit.is_file() {
            return Ok(explicit.clone());
        }
        return Err(InflectError::Stt(format!(
            "configured STT worker binary does not exist: {}",
            explicit.display()
        )));
    }

    if let Some(env_val) = env::var_os(INFLECT_STT_WORKER_ENV)
        && !env_val.is_empty()
    {
        let env_path = PathBuf::from(env_val);
        if env_path.is_file() {
            return Ok(env_path);
        }
        return Err(InflectError::Stt(format!(
            "{INFLECT_STT_WORKER_ENV} points to missing binary: {}",
            env_path.display()
        )));
    }

    let mut searched = Vec::new();
    if let Ok(exe) = env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let beside = exe_dir.join(WORKER_BIN_NAME);
        if beside.is_file() {
            return Ok(beside);
        }
        searched.push(beside);

        let dir_name = exe_dir.file_name().and_then(|s| s.to_str());
        if matches!(dir_name, Some("examples" | "deps"))
            && let Some(parent) = exe_dir.parent()
        {
            let target_dir_bin = parent.join(WORKER_BIN_NAME);
            if target_dir_bin.is_file() {
                return Ok(target_dir_bin);
            }
            searched.push(target_dir_bin);
        }

        #[cfg(target_os = "macos")]
        if let Some(contents) = exe_dir.parent() {
            let helper_bin = contents.join("Helpers").join(WORKER_BIN_NAME);
            if helper_bin.is_file() {
                return Ok(helper_bin);
            }
            searched.push(helper_bin);
        }
    }

    let searched_list = searched
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(InflectError::Stt(format!(
        "could not locate {WORKER_BIN_NAME} (searched: [{searched_list}]); build it with \
         `cargo build --release -p inflect-stt --features native --bin inflect-stt-worker` \
         or set {INFLECT_STT_WORKER_ENV}"
    )))
}

type WireMessage = std::result::Result<Option<Response>, InflectError>;

/// The newest live text the helper pushed, and the stream it belongs to.
type LiveSlot = Arc<Mutex<Option<(u64, LiveText)>>>;

/// How the user sounds, as the helper learned it. It outlives the helper and is only in memory.
type KnownVoice = Arc<Mutex<Vec<f32>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The helper's input and process. The interrupter shares them with the worker, to write an
/// `Interrupt` beside a pass in flight and, when stopping, to end the helper.
#[derive(Clone)]
struct HelperLine {
    stdin: Arc<Mutex<Option<BufWriter<ChildStdin>>>>,
    child: Arc<Mutex<Child>>,
    max_frame_bytes: usize,
}

impl HelperLine {
    /// Writes one whole frame. A frame written from another thread never lands inside it.
    fn write(
        &self,
        frame: impl FnOnce(&mut BufWriter<ChildStdin>, usize) -> std::result::Result<(), FrameError>,
        map_err: impl FnOnce(FrameError) -> InflectError,
    ) -> Result<()> {
        let written = {
            let mut stdin = lock(&self.stdin);
            let stdin = stdin
                .as_mut()
                .ok_or_else(|| InflectError::Stt("STT worker stdin already closed".to_owned()))?;
            frame(stdin, self.max_frame_bytes)
        };
        written.map_err(map_err)
    }

    fn close_input(&self) {
        drop(lock(&self.stdin).take());
    }

    fn try_wait(&self) -> std::io::Result<Option<std::process::ExitStatus>> {
        lock(&self.child).try_wait()
    }

    fn has_exited(&self) -> Option<std::process::ExitStatus> {
        self.try_wait().ok().flatten()
    }

    /// Ends the helper at once. Whoever waits on its answer sees it exit.
    fn sever(&self) {
        self.close_input();
        let _ = lock(&self.child).kill();
    }
}

struct LiveWorker {
    generation: u64,
    line: HelperLine,
    pid: u32,
    rx: Receiver<WireMessage>,
    live: LiveSlot,
    reader_thread: Option<JoinHandle<()>>,
    loaded_path: Option<PathBuf>,
    info: Option<LoadedInfo>,
    active_stream: Option<u64>,
}

impl LiveWorker {
    fn spawn(config: &WorkerConfig, generation: u64, voice: KnownVoice) -> Result<Self> {
        let worker_bin = resolve_worker_path(config)?;
        let mut cmd = Command::new(&worker_bin);
        cmd.args(&config.worker_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(if config.inherit_stderr {
                Stdio::inherit()
            } else {
                Stdio::null()
            });

        #[cfg(windows)]
        {
            inflect_core::windows_helper::ensure_parent_error_mode();
            if !config.inherit_stderr {
                inflect_core::windows_helper::hide_console(&mut cmd);
            }
        }

        let mut child = cmd.spawn().map_err(|err| {
            InflectError::Stt(format!(
                "failed to spawn STT worker {}: {err}",
                worker_bin.display()
            ))
        })?;
        #[cfg(windows)]
        inflect_core::windows_helper::assign_to_kill_on_close_job("stt", &child);
        let pid = child.id();
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| InflectError::Stt("STT worker stdin pipe unavailable".to_owned()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| InflectError::Stt("STT worker stdout pipe unavailable".to_owned()))?;

        let (tx, rx) = mpsc::channel::<WireMessage>();
        let live = LiveSlot::default();
        let live_rx = Arc::clone(&live);
        let max_frame_bytes = config.max_frame_bytes;
        let reader_thread = thread::Builder::new()
            .name(format!("inflect-stt-proxy-rx-{pid}"))
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    match read_frame(&mut reader, max_frame_bytes) {
                        Ok(Some(raw)) => match decode_response(&raw) {
                            Ok(Response::StreamLive { stream_id, live }) => {
                                let mut slot = lock(&live_rx);
                                let newer = slot.as_ref().is_none_or(|(id, held)| {
                                    *id != stream_id || held.revision < live.revision
                                });
                                if newer {
                                    *slot = Some((stream_id, live));
                                }
                            }
                            Ok(Response::LearnedVoice { sound }) => *lock(&voice) = sound,
                            Ok(resp) => {
                                if tx.send(Ok(Some(resp))).is_err() {
                                    break;
                                }
                            }
                            Err(err) => {
                                let _ = tx.send(Err(err));
                                break;
                            }
                        },
                        Ok(None) => {
                            let _ = tx.send(Ok(None));
                            break;
                        }
                        Err(err) => {
                            let _ = tx.send(Err(err.into()));
                            break;
                        }
                    }
                }
            })
            .map_err(|err| {
                let _ = child.kill();
                let _ = child.wait();
                InflectError::Stt(format!("failed to start proxy reader thread: {err}"))
            })?;

        Ok(Self {
            generation,
            line: HelperLine {
                stdin: Arc::new(Mutex::new(Some(BufWriter::new(stdin)))),
                child: Arc::new(Mutex::new(child)),
                max_frame_bytes,
            },
            pid,
            rx,
            live,
            reader_thread: Some(reader_thread),
            loaded_path: None,
            info: None,
            active_stream: None,
        })
    }

    fn is_process_running(&mut self) -> bool {
        matches!(lock(&self.line.child).try_wait(), Ok(None))
    }

    fn try_wait_exit_status_briefly(&self) -> Option<std::process::ExitStatus> {
        wait_for_exit_status(EXIT_STATUS_WAIT, || self.line.try_wait())
    }

    /// Only Windows looks at the exit status after a failed write, for a missing DLL.
    fn map_send_error(&self, err: FrameError) -> InflectError {
        #[cfg(windows)]
        if matches!(err, FrameError::Io(_, _))
            && let Some(status) = self.try_wait_exit_status_briefly()
            && is_missing_dll_exit_code(status.code())
        {
            return InflectError::Stt(format_unexpected_exit_message("send", status.code(), None));
        }
        frame_write_error(err)
    }

    fn send(&mut self, request: &Request) -> Result<()> {
        self.line.write(
            |w, max| write_request(w, request, max),
            |err| self.map_send_error(err),
        )
    }

    fn send_stream_feed(&mut self, stream_id: u64, samples: &[f32]) -> Result<()> {
        self.line.write(
            |w, max| write_stream_feed(w, stream_id, samples, max),
            |err| self.map_send_error(err),
        )
    }

    fn send_transcribe_chunk(&mut self, samples: &[f32]) -> Result<()> {
        self.line.write(
            |w, max| write_transcribe_chunk(w, samples, max),
            |err| self.map_send_error(err),
        )
    }

    fn recv(&mut self, timeout: Duration, op: &str) -> Result<Response> {
        match self.recv_answer(timeout, op)? {
            Response::Error(err) => Err(err.into_inflect()),
            resp => Ok(resp),
        }
    }

    /// The next answer, an error from the helper included.
    fn recv_answer(&mut self, timeout: Duration, op: &str) -> Result<Response> {
        let answer = self.rx.recv_timeout(timeout);
        self.answer(answer, timeout, op)
    }

    fn answer(
        &self,
        answer: std::result::Result<WireMessage, RecvTimeoutError>,
        timeout: Duration,
        op: &str,
    ) -> Result<Response> {
        match answer {
            Ok(Ok(Some(resp))) => Ok(resp),
            Ok(Ok(None)) | Err(RecvTimeoutError::Disconnected) => {
                let status = self.try_wait_exit_status_briefly();
                let status_str = status.map(|s| s.to_string());
                let code = status.and_then(|s| s.code());
                Err(InflectError::Stt(format_unexpected_exit_message(
                    op,
                    code,
                    status_str.as_deref(),
                )))
            }
            Ok(Err(err)) => Err(err),
            Err(RecvTimeoutError::Timeout) => Err(InflectError::Stt(format!(
                "STT worker timed out after {} ms during {op}",
                timeout.as_millis()
            ))),
        }
    }

    /// The answer to `TranscribeFinish`. Once `ended` says the pass was interrupted, the helper
    /// has `grace` left to give it.
    fn recv_transcript(
        &mut self,
        timeout: Duration,
        grace: Duration,
        ended: impl Fn() -> bool,
    ) -> Result<Response> {
        const OP: &str = "transcribe_finish";
        let mut deadline = Instant::now() + timeout;
        let mut interrupted = false;
        loop {
            if !interrupted && ended() {
                interrupted = true;
                deadline = deadline.min(Instant::now() + grace);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(InflectError::Stt(if interrupted {
                    "STT worker did not end an interrupted pass".to_owned()
                } else {
                    format!(
                        "STT worker timed out after {} ms during {OP}",
                        timeout.as_millis()
                    )
                }));
            }
            // An answer ends the wait at once. Only an interruption is noticed this late.
            match self.rx.recv_timeout(left.min(INTERRUPT_POLL)) {
                Err(RecvTimeoutError::Timeout) => {}
                answer => return self.answer(answer, timeout, OP),
            }
        }
    }

    fn shutdown(mut self, graceful: bool, grace: Duration) {
        if graceful {
            let _ = self.send(&Request::Shutdown);
        }
        self.line.close_input();

        let mut exited = false;
        if graceful {
            let deadline = Instant::now() + grace;
            while Instant::now() < deadline {
                if self.line.has_exited().is_some() {
                    exited = true;
                    break;
                }
                let rem = deadline.saturating_duration_since(Instant::now());
                let slice = rem.min(Duration::from_millis(10));
                match self.rx.recv_timeout(slice) {
                    Ok(Ok(None)) | Err(RecvTimeoutError::Disconnected) => {
                        // Worker closed stdout; wait briefly for process teardown.
                        let reap_deadline = Instant::now() + rem.min(Duration::from_millis(200));
                        while Instant::now() < reap_deadline {
                            if self.line.has_exited().is_some() {
                                exited = true;
                                break;
                            }
                            thread::sleep(Duration::from_millis(2));
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }

        if !exited {
            let mut child = lock(&self.line.child);
            let _ = child.kill();
            let _ = child.wait();
        }

        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
    }
}

fn own_voice(model: Option<&Path>) -> Request {
    Request::OwnVoice {
        model_path: model.and_then(Path::to_str).map(str::to_owned),
    }
}

fn frame_write_error(err: FrameError) -> InflectError {
    InflectError::Stt(format!("failed sending frame to STT worker: {err}"))
}

struct ProxySlot {
    worker: Option<LiveWorker>,
    next_gen: u64,
    next_stream_id: u64,
}

impl ProxySlot {
    fn new() -> Self {
        Self {
            worker: None,
            next_gen: 1,
            next_stream_id: 1,
        }
    }

    fn take_and_kill_worker(&mut self, graceful: bool, grace: Duration) {
        if let Some(worker) = self.worker.take() {
            worker.shutdown(graceful, grace);
        }
    }
}

/// Out-of-process `SttEngine` proxy that delegates inference to `inflect-stt-worker`.
///
/// The calling process links zero native STT or Metal libraries. `load` spawns the helper and
/// loads the model; `unload` (and `Drop`) terminates the helper and reclaims all GPU memory.
pub struct ProxySttEngine {
    config: WorkerConfig,
    /// The speaker model the helper is to use.
    own_voice: Option<PathBuf>,
    known_voice: KnownVoice,
    slot: Arc<Mutex<ProxySlot>>,
    interrupt: Arc<ProxyInterrupt>,
}

/// Ends a pass on a turn that has ended. A pass registers its helper while it runs, and only
/// then does an interruption write to it, so a stream is never sent one.
#[derive(Default)]
pub struct ProxyInterrupt {
    state: Mutex<InterruptState>,
}

#[derive(Default)]
struct InterruptState {
    turn: u64,
    /// The helper running a pass, while one runs.
    pass: Option<HelperLine>,
    stopped: bool,
}

impl ProxyInterrupt {
    /// Registers a pass begun on `turn`. `false` when that turn has ended.
    fn begin(&self, turn: u64, line: &HelperLine) -> bool {
        let mut state = lock(&self.state);
        if state.stopped || state.turn != turn {
            return false;
        }
        state.pass = Some(line.clone());
        true
    }

    fn ended(&self, turn: u64) -> bool {
        let state = lock(&self.state);
        state.stopped || state.turn != turn
    }

    fn end(&self) {
        lock(&self.state).pass = None;
    }
}

impl SttInterrupt for ProxyInterrupt {
    fn turn(&self) -> u64 {
        lock(&self.state).turn
    }

    fn interrupt(&self) {
        let mut state = lock(&self.state);
        state.turn = state.turn.wrapping_add(1);
        if let Some(line) = &state.pass {
            // The helper reads this beside the pass it runs and ends it. A pass that has not
            // asked for its transcript yet sees the new turn and does not ask.
            let _ = line.write(
                |w, max| write_request(w, &Request::Interrupt, max),
                frame_write_error,
            );
        }
    }

    fn stop(&self) {
        let mut state = lock(&self.state);
        state.stopped = true;
        state.turn = state.turn.wrapping_add(1);
        if let Some(line) = state.pass.take() {
            line.sever();
        }
    }
}

impl std::fmt::Debug for ProxySttEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProxySttEngine")
            .field("config", &self.config)
            .field("loaded", &self.is_loaded())
            .finish()
    }
}

impl Default for ProxySttEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ProxySttEngine {
    fn drop(&mut self) {
        self.unload();
    }
}

impl ProxySttEngine {
    pub fn new() -> Self {
        Self::with_config(WorkerConfig::default())
    }

    pub fn with_config(config: WorkerConfig) -> Self {
        Self {
            config,
            own_voice: None,
            known_voice: KnownVoice::default(),
            slot: Arc::new(Mutex::new(ProxySlot::new())),
            interrupt: Arc::default(),
        }
    }

    pub fn with_worker_path(path: impl Into<PathBuf>) -> Self {
        Self::with_config(WorkerConfig {
            worker_path: Some(path.into()),
            ..WorkerConfig::default()
        })
    }

    /// PID of the currently running helper process, if loaded and alive.
    pub fn worker_pid(&self) -> Option<u32> {
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let alive = guard
            .worker
            .as_mut()
            .is_some_and(LiveWorker::is_process_running);
        if !alive {
            guard.take_and_kill_worker(false, self.config.shutdown_grace);
            return None;
        }
        guard.worker.as_ref().map(|w| w.pid)
    }

    /// Metadata reported by the helper for the currently loaded model.
    pub fn loaded_info(&self) -> Option<LoadedInfo> {
        let guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        guard.worker.as_ref().and_then(|w| w.info.clone())
    }
}

impl SttEngine for ProxySttEngine {
    fn load(&mut self, model_path: &Path) -> Result<()> {
        let path_str = model_path.to_str().ok_or_else(|| {
            InflectError::Stt(format!("non-UTF-8 model path: {}", model_path.display()))
        })?;

        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());

        if let Some(worker) = guard.worker.as_mut() {
            if worker.is_process_running()
                && worker.active_stream.is_none()
                && worker.loaded_path.as_deref() == Some(model_path)
            {
                return Ok(());
            }
            guard.take_and_kill_worker(true, self.config.shutdown_grace);
        }

        let generation = guard.next_gen;
        guard.next_gen = guard.next_gen.wrapping_add(1).max(1);

        let mut worker =
            LiveWorker::spawn(&self.config, generation, Arc::clone(&self.known_voice))?;
        let load_res = (|| -> Result<LoadedInfo> {
            if self.own_voice.is_some() {
                worker.send(&own_voice(self.own_voice.as_deref()))?;
                let sound = lock(&self.known_voice).clone();
                if !sound.is_empty() {
                    worker.send(&Request::KnownVoice { sound })?;
                }
            }
            worker.send(&Request::Load {
                model_path: path_str.to_owned(),
            })?;
            match worker.recv(self.config.load_timeout, "load")? {
                Response::Loaded(info) => Ok(info),
                other => Err(InflectError::Stt(format!(
                    "unexpected response to Load: {other:?}"
                ))),
            }
        })();

        match load_res {
            Ok(info) => {
                worker.loaded_path = Some(model_path.to_path_buf());
                worker.info = Some(info);
                guard.worker = Some(worker);
                Ok(())
            }
            Err(err) => {
                worker.shutdown(false, self.config.shutdown_grace);
                Err(err)
            }
        }
    }

    fn unload(&mut self) {
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        guard.take_and_kill_worker(true, self.config.shutdown_grace);
    }

    fn set_own_voice(&mut self, model: Option<&Path>) {
        if self.own_voice.as_deref() == model {
            return;
        }
        self.own_voice = model.map(Path::to_path_buf);
        if model.is_none() {
            lock(&self.known_voice).clear();
        }
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(worker) = guard.worker.as_mut() {
            // A helper that is gone is noticed by whoever needs it next.
            let _ = worker.send(&own_voice(model));
        }
    }

    fn is_loaded(&self) -> bool {
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let alive = guard
            .worker
            .as_mut()
            .is_some_and(|w| w.info.is_some() && w.is_process_running());
        if !alive && guard.worker.is_some() {
            guard.take_and_kill_worker(false, self.config.shutdown_grace);
        }
        alive
    }

    fn capabilities(&self) -> ModelCapabilities {
        let guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .worker
            .as_ref()
            .and_then(|w| w.info.as_ref())
            .map(|info| info.capabilities)
            .unwrap_or_default()
    }

    fn transcribe(&mut self, audio: &[f32], opts: &SttOptions) -> Result<Transcript> {
        self.pass(audio, opts, None)?.ok_or_else(|| {
            InflectError::Stt("the helper ended a pass nobody interrupted".to_owned())
        })
    }

    fn interrupter(&self) -> Option<Arc<dyn SttInterrupt>> {
        Some(self.interrupt.clone())
    }

    fn transcribe_unless_interrupted(
        &mut self,
        audio: &[f32],
        opts: &SttOptions,
        turn: u64,
    ) -> Result<Option<Transcript>> {
        self.pass(audio, opts, Some(turn))
    }

    fn start_stream(&mut self, opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let stream_id = guard.next_stream_id;
        guard.next_stream_id = guard.next_stream_id.wrapping_add(1).max(1);

        let Some(worker) = guard.worker.as_mut() else {
            return Err(InflectError::NoModel);
        };
        if worker.active_stream.is_some() {
            return Err(InflectError::Stt(
                "a stream is already active on this engine".to_owned(),
            ));
        }
        // Declined here, before the helper is asked. A refusal from the helper is treated as a
        // helper fault and restarts it, which would reload the model.
        if worker
            .info
            .as_ref()
            .is_some_and(|info| !info.streams_while_recording())
        {
            return Err(InflectError::not_implemented("a stream for this model"));
        }

        let generation = worker.generation;
        let timeout = self.config.request_timeout;
        let begin_res = (|| -> Result<()> {
            worker.send(&Request::StreamBegin {
                stream_id,
                opts: opts.clone(),
            })?;
            match worker.recv(timeout, "stream_begin")? {
                Response::StreamBegun { stream_id: got } if got == stream_id => Ok(()),
                other => Err(InflectError::Stt(format!(
                    "unexpected response to StreamBegin: {other:?}"
                ))),
            }
        })();

        match begin_res {
            Ok(()) => {
                worker.active_stream = Some(stream_id);
                Ok(Box::new(ProxySttStream {
                    slot: Arc::clone(&self.slot),
                    live: Arc::clone(&worker.live),
                    worker_gen: generation,
                    stream_id,
                    request_timeout: self.config.request_timeout,
                    fed: 0,
                    shutdown_grace: self.config.shutdown_grace,
                    finished: false,
                }))
            }
            Err(err) => {
                guard.take_and_kill_worker(false, self.config.shutdown_grace);
                Err(err)
            }
        }
    }

    fn warm_up(&mut self, model_path: &Path) -> Result<()> {
        let path_str = model_path.to_str().ok_or_else(|| {
            InflectError::Stt(format!("non-UTF-8 model path: {}", model_path.display()))
        })?;

        let mut worker = LiveWorker::spawn(&self.config, 0, KnownVoice::default())?;
        let res = (|| -> Result<()> {
            worker.send(&Request::WarmUp {
                model_path: path_str.to_owned(),
            })?;
            match worker.recv(self.config.warm_up_timeout, "warm_up")? {
                Response::WarmedUp => Ok(()),
                other => Err(InflectError::Stt(format!(
                    "unexpected response to WarmUp: {other:?}"
                ))),
            }
        })();
        worker.shutdown(res.is_ok(), self.config.shutdown_grace);
        res
    }

    fn worker_pid(&self) -> Option<u32> {
        ProxySttEngine::worker_pid(self)
    }
}

impl ProxySttEngine {
    /// One pass of the helper over `audio`. With a turn, the pass ends early, with `None`, once
    /// that turn ends.
    fn pass(
        &mut self,
        audio: &[f32],
        opts: &SttOptions,
        turn: Option<u64>,
    ) -> Result<Option<Transcript>> {
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let Some(worker) = guard.worker.as_mut() else {
            return Err(InflectError::NoModel);
        };
        if worker.active_stream.is_some() {
            // A pass that may be interrupted gives way to the dictation the stream belongs to.
            if turn.is_some() {
                return Ok(None);
            }
            return Err(InflectError::Stt(
                "cannot call transcribe while a stream is active".to_owned(),
            ));
        }
        if let Some(turn) = turn
            && !self.interrupt.begin(turn, &worker.line)
        {
            return Ok(None);
        }
        // An interruption that reached the helper before `TranscribeBegin` ended nothing there.
        // The pass sees the turn has ended and stops before it asks for its transcript.
        let ended = || turn.is_some_and(|turn| self.interrupt.ended(turn));

        let timeout = self.config.request_timeout;
        let decoded_by = time_to_decode(audio.len(), timeout);
        let grace = self.config.interrupt_grace;
        let result = (|| -> Result<Option<Transcript>> {
            worker.send(&Request::TranscribeBegin { opts: opts.clone() })?;
            expect_ack(worker.recv(timeout, "transcribe_begin")?, "TranscribeBegin")?;

            for chunk in audio.chunks(AUDIO_CHUNK_SAMPLES) {
                if ended() {
                    return Ok(None);
                }
                worker.send_transcribe_chunk(chunk)?;
                expect_ack(worker.recv(timeout, "transcribe_chunk")?, "TranscribeChunk")?;
            }
            if ended() {
                return Ok(None);
            }

            worker.send(&Request::TranscribeFinish)?;
            match worker.recv_transcript(decoded_by, grace, ended)? {
                Response::Transcript(tx) => Ok(Some(tx)),
                Response::Error(WireError {
                    kind: WireErrorKind::Interrupted,
                    ..
                }) => Ok(None),
                Response::Error(err) => Err(err.into_inflect()),
                other => Err(InflectError::Stt(format!(
                    "unexpected response to TranscribeFinish: {other:?}"
                ))),
            }
        })();
        if turn.is_some() {
            self.interrupt.end();
        }

        if let Err(err) = &result {
            let worker_healthy = matches!(err, InflectError::NoModel | InflectError::Audio(_));
            if !worker_healthy {
                guard.take_and_kill_worker(false, self.config.shutdown_grace);
            }
        }
        result
    }
}

/// How long a pass over `samples` may take before the helper counts as hung. A slow computer needs
/// longer than the speaker did.
fn time_to_decode(samples: usize, at_least: Duration) -> Duration {
    at_least + Duration::from_millis(u64::from(samples_to_ms(samples)) * 2)
}

/// Active dictation stream talking to `inflect-stt-worker`.
///
/// Calling `finish` consumes `Box<Self>`, so finishing a stream twice is impossible at compile
/// time:
///
/// ```compile_fail,E0382
/// use inflect_core::{SttEngine, SttOptions};
/// use inflect_stt::TranscribeCppEngine;
///
/// let mut engine = TranscribeCppEngine::new();
/// let stream = engine.start_stream(&SttOptions::default()).unwrap();
/// let _ = stream.finish();
/// let _ = stream.finish();
/// ```
pub struct ProxySttStream {
    slot: Arc<Mutex<ProxySlot>>,
    live: LiveSlot,
    worker_gen: u64,
    stream_id: u64,
    request_timeout: Duration,
    /// Samples the helper has of it.
    fed: usize,
    shutdown_grace: Duration,
    finished: bool,
}

impl ProxySttStream {
    fn active_worker<'a>(&self, guard: &'a mut ProxySlot) -> Result<&'a mut LiveWorker> {
        let Some(worker) = guard.worker.as_mut() else {
            return Err(InflectError::Stt(
                "STT engine was unloaded during active stream".to_owned(),
            ));
        };
        if worker.generation != self.worker_gen || worker.active_stream != Some(self.stream_id) {
            return Err(InflectError::Stt(
                "STT stream is no longer active on the current worker".to_owned(),
            ));
        }
        Ok(worker)
    }

    /// Runs `ask` with the helper of this stream. A helper that fails it is gone afterwards.
    fn with_worker(&self, ask: impl FnOnce(&mut LiveWorker, Duration) -> Result<()>) -> Result<()> {
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let done = self
            .active_worker(&mut guard)
            .and_then(|worker| ask(worker, self.request_timeout));
        if done.is_err()
            && guard
                .worker
                .as_ref()
                .is_some_and(|w| w.generation == self.worker_gen)
        {
            guard.take_and_kill_worker(false, self.shutdown_grace);
        }
        done
    }
}

impl SttStream for ProxySttStream {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        if audio.is_empty() {
            let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
            let _ = self.active_worker(&mut guard)?;
            return Ok(());
        }
        let stream_id = self.stream_id;
        self.fed += audio.len();
        self.with_worker(|worker, timeout| {
            for chunk in audio.chunks(AUDIO_CHUNK_SAMPLES) {
                worker.send_stream_feed(stream_id, chunk)?;
                expect_stream_ack(
                    worker.recv(timeout, "stream_feed")?,
                    stream_id,
                    "StreamFeed",
                )?;
            }
            Ok(())
        })
    }

    fn listen_for(&mut self, names: &[String]) -> Result<()> {
        let stream_id = self.stream_id;
        self.with_worker(|worker, timeout| {
            worker.send(&Request::StreamNames {
                stream_id,
                names: names.to_vec(),
            })?;
            expect_stream_ack(
                worker.recv(timeout, "stream_names")?,
                stream_id,
                "StreamNames",
            )
        })
    }

    fn live(&self) -> LiveText {
        match lock(&self.live).as_ref() {
            Some((id, live)) if *id == self.stream_id => live.clone(),
            _ => LiveText::default(),
        }
    }

    fn finish(mut self: Box<Self>) -> Result<Transcript> {
        self.finished = true;
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let timeout = time_to_decode(self.fed, self.request_timeout);
        let stream_id = self.stream_id;

        let res = (|| -> Result<Transcript> {
            let worker = self.active_worker(&mut guard)?;
            worker.send(&Request::StreamFinish { stream_id })?;
            let tx = match worker.recv(timeout, "stream_finish")? {
                Response::Transcript(tx) => tx,
                other => {
                    return Err(InflectError::Stt(format!(
                        "unexpected response to StreamFinish: {other:?}"
                    )));
                }
            };
            worker.active_stream = None;
            Ok(tx)
        })();

        if let Err(err) = res {
            if guard
                .worker
                .as_ref()
                .is_some_and(|w| w.generation == self.worker_gen)
            {
                guard.take_and_kill_worker(false, self.shutdown_grace);
            }
            return Err(err);
        }
        res
    }
}

impl Drop for ProxySttStream {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let mut guard = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let stream_id = self.stream_id;
        let Some(worker) = guard.worker.as_mut() else {
            return;
        };
        if worker.generation != self.worker_gen || worker.active_stream != Some(stream_id) {
            return;
        }

        let abort_timeout = self.request_timeout.min(Duration::from_secs(2));
        let ok = worker
            .send(&Request::StreamAbort { stream_id })
            .and_then(|()| worker.recv(abort_timeout, "stream_abort"))
            .and_then(|resp| expect_ack(resp, "StreamAbort"))
            .is_ok();
        if ok {
            worker.active_stream = None;
        } else {
            guard.take_and_kill_worker(false, self.shutdown_grace);
        }
    }
}

fn expect_stream_ack(resp: Response, stream_id: u64, label: &str) -> Result<()> {
    match resp {
        Response::StreamAck { stream_id: got } if got == stream_id => Ok(()),
        other => Err(InflectError::Stt(format!(
            "unexpected response to {label}: {other:?}"
        ))),
    }
}

fn expect_ack(resp: Response, label: &str) -> Result<()> {
    match resp {
        Response::Ack => Ok(()),
        other => Err(InflectError::Stt(format!(
            "unexpected response to {label}: {other:?}"
        ))),
    }
}

/// How long the proxy waits for a helper's exit status after its pipe broke. Windows reports a
/// helper it could not load, for want of a DLL, only through its exit status, which can lag the
/// broken pipe. Elsewhere the status is read once.
const EXIT_STATUS_WAIT: Duration = if cfg!(windows) {
    Duration::from_millis(50)
} else {
    Duration::ZERO
};

/// How often a pass looks whether it was interrupted.
const INTERRUPT_POLL: Duration = Duration::from_millis(100);

/// Reads the exit status with `try_wait` until it is known or `wait` has passed. A zero wait
/// reads it once.
fn wait_for_exit_status(
    wait: Duration,
    mut try_wait: impl FnMut() -> std::io::Result<Option<std::process::ExitStatus>>,
) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + wait;
    loop {
        match try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            _ => return None,
        }
    }
}

const WINDOWS_STATUS_DLL_NOT_FOUND: u32 = 0xC000_0135;

fn is_missing_dll_exit_code(code: Option<i32>) -> bool {
    code.is_some_and(|c| c as u32 == WINDOWS_STATUS_DLL_NOT_FOUND)
}

fn format_unexpected_exit_message(
    op: &str,
    exit_code: Option<i32>,
    status_display: Option<&str>,
) -> String {
    if is_missing_dll_exit_code(exit_code) {
        return format!(
            "STT worker failed to start during {op}: a required DLL is missing (exit status: 0xC0000135)"
        );
    }
    match status_display {
        Some(status) => {
            format!("STT worker exited unexpectedly during {op} (exit status: {status})")
        }
        None => format!("STT worker exited unexpectedly during {op}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. Off Windows the proxy waits for the exit status after a broken pipe, which holds every
    //    such error for the whole wait.
    // 2. On Windows it reads the status only once, and a helper that could not load for want of
    //    a DLL is reported without the DLL message.
    // 3. A status that comes in during the wait is dropped.
    #[test]
    fn the_exit_status_is_read_once_off_windows_and_waited_for_on_windows() {
        let mut calls = 0;
        let status = wait_for_exit_status(EXIT_STATUS_WAIT, || {
            calls += 1;
            Ok(None)
        });
        assert_eq!(status, None);
        #[cfg(not(windows))]
        assert_eq!(
            calls, 1,
            "off Windows the exit status must be read once, not waited for"
        );
        #[cfg(windows)]
        assert_eq!(
            EXIT_STATUS_WAIT,
            Duration::from_millis(50),
            "on Windows the proxy waits for the exit status"
        );
    }

    #[test]
    fn a_status_that_comes_in_during_the_wait_is_returned() {
        #[cfg(unix)]
        let exited =
            <std::process::ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(0);
        #[cfg(windows)]
        let exited =
            <std::process::ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(0);
        let mut calls = 0;
        let status = wait_for_exit_status(Duration::from_secs(10), || {
            calls += 1;
            Ok((calls == 2).then_some(exited))
        });
        assert_eq!(status, Some(exited));
        assert_eq!(calls, 2);
    }

    // Failure modes covered:
    // 1. STATUS_DLL_NOT_FOUND (0xC0000135 as i32) is not recognized as a missing required DLL.
    // 2. Normal exit codes or signal-only exits (None) are misclassified as missing DLL.
    // 3. Ordinary unexpected exits lose their existing error message wording.
    #[test]
    fn maps_windows_missing_dll_exit_code_and_preserves_other_exit_messages() {
        let dll_not_found = WINDOWS_STATUS_DLL_NOT_FOUND as i32;
        assert!(is_missing_dll_exit_code(Some(dll_not_found)));
        assert!(!is_missing_dll_exit_code(None));
        assert!(!is_missing_dll_exit_code(Some(0)));
        assert!(!is_missing_dll_exit_code(Some(1)));
        assert!(!is_missing_dll_exit_code(Some(135)));
        assert!(!is_missing_dll_exit_code(Some(-1)));

        let msg = format_unexpected_exit_message("load", Some(dll_not_found), Some("0xc0000135"));
        assert!(msg.contains("required DLL is missing"), "msg={msg}");
        assert!(msg.contains("0xC0000135"), "msg={msg}");
        assert!(msg.contains("load"), "msg={msg}");

        assert_eq!(
            format_unexpected_exit_message("load", Some(9), Some("exit status: 9")),
            "STT worker exited unexpectedly during load (exit status: exit status: 9)"
        );
        assert_eq!(
            format_unexpected_exit_message("transcribe_finish", None, None),
            "STT worker exited unexpectedly during transcribe_finish"
        );
    }
}
