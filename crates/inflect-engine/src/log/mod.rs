mod format;

pub use format::format_log_event;

use inflect_core::{
    CancelReason, DiagnosticsProcess, DictationOutcome, FailureReason, HotkeyArmState,
    HotkeyTapKind, HotkeyTimestampUnit, LastDelivery, Made, ReadinessSnapshot, RecordingTrigger,
    SecretField, Style,
};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const DEFAULT_LOG_MAX_BYTES: u64 = 1_048_576;
pub const DEFAULT_LOG_CHANNEL_CAPACITY: usize = 256;
pub const DEFAULT_LOG_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogMode {
    #[default]
    Disabled,
    File,
}

impl LogMode {
    pub const fn process(self) -> DiagnosticsProcess {
        match self {
            Self::File => DiagnosticsProcess::App,
            Self::Disabled => DiagnosticsProcess::Cli,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyLogAction {
    Down,
    Up,
    DoubleTap,
    Cancel,
}

impl HotkeyLogAction {
    pub const fn event_name(self) -> &'static str {
        match self {
            Self::Down | Self::DoubleTap => "hotkey.press",
            Self::Up => "hotkey.release",
            Self::Cancel => "hotkey.cancel",
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::DoubleTap => "double_tap",
            Self::Cancel => "cancel",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelLoadKind {
    Speech,
    Llm,
}

impl ModelLoadKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Speech => "speech",
            Self::Llm => "llm",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeliveredLogPayload {
    pub at_ms: u64,
    pub session: u64,
    pub audio_ms: u32,
    pub stt_ms: Option<u32>,
    pub polish_ms: Option<u32>,
    pub deliver_ms: u32,
    pub release_to_insert_ms: Option<u32>,
    pub char_count: u32,
    pub delivery: LastDelivery,
}

#[derive(Debug, Clone)]
pub struct FailedDictationLogPayload {
    pub at_ms: u64,
    pub session: u64,
    pub stage: &'static str,
    pub audio_ms: u32,
    pub delivery: LastDelivery,
    pub reason: FailureReason,
}

#[derive(Debug, Clone)]
pub struct TapCreatedLogPayload {
    pub at_ms: u64,
    pub tap_kind: HotkeyTapKind,
    pub binding: String,
}

#[derive(Debug, Clone)]
pub struct ModelLoadedLogPayload {
    pub at_ms: u64,
    pub kind: ModelLoadKind,
    pub model_id: Option<String>,
    pub load_ms: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct ModelLoadFailedLogPayload {
    pub at_ms: u64,
    pub kind: ModelLoadKind,
    pub model_id: Option<String>,
    pub reason: FailureReason,
}

#[derive(Debug, Clone)]
pub struct ModelUnloadedLogPayload {
    pub at_ms: u64,
    pub kind: ModelLoadKind,
    pub model_id: Option<String>,
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
pub struct ReasonLogPayload {
    pub at_ms: u64,
    pub reason: FailureReason,
}

#[derive(Debug, Clone)]
pub struct ArmStateLogPayload {
    pub at_ms: u64,
    pub state: HotkeyArmState,
    pub reason: Option<FailureReason>,
}

/// One step of the app's updater, as named in the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStep {
    Waiting,
    Checking,
    UpToDate,
    CheckFailed,
    NewerFormat,
    Downloading,
    DownloadFailed,
    Ready,
    Installing,
    Refused,
    InstallFailed,
    Installed,
    Done,
}

impl UpdateStep {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Checking => "checking",
            Self::UpToDate => "up_to_date",
            Self::CheckFailed => "check_failed",
            Self::NewerFormat => "newer_format",
            Self::Downloading => "downloading",
            Self::DownloadFailed => "download_failed",
            Self::Ready => "ready",
            Self::Installing => "installing",
            Self::Refused => "refused",
            Self::InstallFailed => "install_failed",
            Self::Installed => "installed",
            Self::Done => "done",
        }
    }
}

#[derive(Debug, Clone)]
pub struct UpdateLogPayload {
    pub at_ms: u64,
    pub step: UpdateStep,
    pub version: Option<String>,
    pub reason: Option<FailureReason>,
}

/// The style an app rule chose, or the selected mode. Names the app by its bundle id only.
#[derive(Debug, Clone)]
pub struct StyleLogPayload {
    pub at_ms: u64,
    pub session: u64,
    pub style: Option<Style>,
    pub rule: Option<String>,
    pub mode: String,
    pub bundle_id: Option<String>,
}

/// Why the words of a dictation count as meant for a password field, or that they no longer do.
#[derive(Debug, Clone)]
pub struct SecretFieldLogPayload {
    pub at_ms: u64,
    pub session: u64,
    /// The look that found it.
    pub moment: &'static str,
    pub field: Option<SecretField>,
}

/// What made a dictation: the version, the microphone, the speech model and the language.
#[derive(Debug, Clone)]
pub struct MadeLogPayload {
    pub at_ms: u64,
    pub session: u64,
    pub model: String,
    pub made: Made,
}

/// A rewrite by a language model was not used and the rules' text went out instead.
#[derive(Debug, Clone)]
pub struct FallbackLogPayload {
    pub at_ms: u64,
    pub session: u64,
    pub mode: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub enum LogEvent {
    Readiness {
        at_ms: u64,
        trigger: &'static str,
        readiness: ReadinessSnapshot,
    },
    HotkeyTapCreated(Box<TapCreatedLogPayload>),
    HotkeyTapFailed(Box<ReasonLogPayload>),
    HotkeyTapStopped {
        at_ms: u64,
    },
    HotkeyFirstEvent {
        at_ms: u64,
        tap_kind: HotkeyTapKind,
        timestamp_unit: HotkeyTimestampUnit,
    },
    HotkeyReenabled {
        at_ms: u64,
        tap_reenable_count: u64,
    },
    HotkeyAction {
        at_ms: u64,
        action: HotkeyLogAction,
    },
    HotkeyArmTransition(Box<ArmStateLogPayload>),
    Update(Box<UpdateLogPayload>),
    DictationStarted {
        at_ms: u64,
        session: u64,
        trigger: RecordingTrigger,
    },
    DictationFirstAudio {
        at_ms: u64,
        session: u64,
        key_down_to_first_sample_ms: Option<u32>,
    },
    DictationReleased {
        at_ms: u64,
        session: u64,
    },
    DictationTranscribed {
        at_ms: u64,
        session: u64,
        audio_ms: u32,
        stt_ms: u32,
        char_count: u32,
    },
    DictationPolished {
        at_ms: u64,
        session: u64,
        polish_ms: u32,
        char_count: u32,
    },
    DictationStyle(Box<StyleLogPayload>),
    DictationSecretField(Box<SecretFieldLogPayload>),
    DictationMade(Box<MadeLogPayload>),
    RewriteFellBack(Box<FallbackLogPayload>),
    DictationDelivered(Box<DeliveredLogPayload>),
    DictationCancelled {
        at_ms: u64,
        session: u64,
        outcome: DictationOutcome,
        reason: CancelReason,
    },
    DictationFailed(Box<FailedDictationLogPayload>),
    ModelLoaded(Box<ModelLoadedLogPayload>),
    ModelLoadFailed(Box<ModelLoadFailedLogPayload>),
    ModelUnloaded(Box<ModelUnloadedLogPayload>),
    ObserverError(Box<ReasonLogPayload>),
    /// History could not be tidied. Saves are reported on their own.
    HistoryError(Box<ReasonLogPayload>),
    /// Audio of a cancelled dictation was given up before it was transcribed for History.
    KeptAudioDropped {
        at_ms: u64,
        audio_ms: u32,
        reason: &'static str,
    },
}

enum LogCmd {
    Event(LogEvent),
    Shutdown,
}

struct LogSenderInner {
    tx: mpsc::SyncSender<LogCmd>,
    dropped: Arc<AtomicU64>,
    shutdown: Arc<AtomicBool>,
}

#[derive(Clone, Default)]
pub struct LogSender {
    inner: Option<Arc<LogSenderInner>>,
}

impl LogSender {
    pub fn noop() -> Self {
        Self { inner: None }
    }

    pub fn emit(&self, event: LogEvent) {
        let Some(inner) = &self.inner else {
            return;
        };
        match inner.tx.try_send(LogCmd::Event(event)) {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(_)) => {
                inner.dropped.fetch_add(1, Ordering::Relaxed);
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {}
        }
    }

    pub fn shutdown(&self) {
        let Some(inner) = &self.inner else {
            return;
        };
        inner.shutdown.store(true, Ordering::Release);
        let _ = inner.tx.try_send(LogCmd::Shutdown);
    }
}

pub struct LogHandle {
    pub sender: LogSender,
    thread: Option<JoinHandle<()>>,
    done: Arc<(Mutex<bool>, Condvar)>,
}

impl LogHandle {
    pub fn disabled() -> Self {
        Self {
            sender: LogSender::noop(),
            thread: None,
            done: Arc::new((Mutex::new(true), Condvar::new())),
        }
    }

    /// Signals shutdown and waits up to `timeout` for the background writer to
    /// flush and exit. Returns `true` if flushed cleanly within `timeout`; on
    /// timeout it detaches the thread so quitting can never hang on a slow disk.
    pub fn finish(&mut self, timeout: Duration) -> bool {
        self.sender.shutdown();
        let Some(handle) = self.thread.take() else {
            return true;
        };
        if handle.thread().id() == thread::current().id() {
            return true;
        }

        let deadline = Instant::now() + timeout;
        let (lock, cvar) = &*self.done;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*guard {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (next, wait_res) = cvar
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            guard = next;
            if wait_res.timed_out() && !*guard {
                return false;
            }
        }
        drop(guard);
        let _ = handle.join();
        true
    }
}

trait LineSink: Send {
    fn write_line(&mut self, line: &str, rotation_header: Option<&str>) -> bool;
    fn flush(&mut self);
}

struct DoneNotifier(Arc<(Mutex<bool>, Condvar)>);

impl Drop for DoneNotifier {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.0;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        *guard = true;
        cvar.notify_all();
    }
}

pub fn open_log_handle(path: PathBuf, mode: LogMode) -> std::io::Result<LogHandle> {
    match mode {
        LogMode::Disabled => Ok(LogHandle::disabled()),
        LogMode::File => spawn_log_writer(path),
    }
}

pub fn spawn_log_writer(path: PathBuf) -> std::io::Result<LogHandle> {
    spawn_log_writer_with_options(path, DEFAULT_LOG_MAX_BYTES, DEFAULT_LOG_CHANNEL_CAPACITY)
}

pub fn spawn_log_writer_with_limit(path: PathBuf, max_bytes: u64) -> std::io::Result<LogHandle> {
    spawn_log_writer_with_options(path, max_bytes, DEFAULT_LOG_CHANNEL_CAPACITY)
}

pub fn spawn_log_writer_with_options(
    path: PathBuf,
    max_bytes: u64,
    capacity: usize,
) -> std::io::Result<LogHandle> {
    let sink = RotatingFileWriter::new(path, max_bytes.max(1));
    spawn_log_writer_with_sink(sink, capacity)
}

fn spawn_log_writer_with_sink<S: LineSink + 'static>(
    mut sink: S,
    capacity: usize,
) -> std::io::Result<LogHandle> {
    let (tx, rx) = mpsc::sync_channel::<LogCmd>(capacity.max(1));
    let dropped = Arc::new(AtomicU64::new(0));
    let shutdown = Arc::new(AtomicBool::new(false));
    let done = Arc::new((Mutex::new(false), Condvar::new()));

    let dropped_for_thread = Arc::clone(&dropped);
    let shutdown_for_thread = Arc::clone(&shutdown);
    let done_for_thread = Arc::clone(&done);

    let thread = thread::Builder::new()
        .name("inflect-log".to_owned())
        .spawn(move || {
            let _done_guard = DoneNotifier(done_for_thread);
            let mut line_buf = String::with_capacity(256);
            let mut latest_readiness_line: Option<String> = None;

            let mut write_event = |event: LogEvent| {
                let is_readiness = matches!(event, LogEvent::Readiness { .. });
                line_buf.clear();
                format_log_event(&event, &mut line_buf);
                if is_readiness {
                    let mut header = String::with_capacity(line_buf.len() + 1);
                    header.push_str(&line_buf);
                    header.push('\n');
                    latest_readiness_line = Some(header);
                }
                let dropped_now = dropped_for_thread.swap(0, Ordering::AcqRel);
                if dropped_now > 0 {
                    let _ = write!(line_buf, " dropped={dropped_now}");
                }
                line_buf.push('\n');
                let rotation_header = if is_readiness {
                    None
                } else {
                    latest_readiness_line.as_deref()
                };
                if !sink.write_line(&line_buf, rotation_header) && dropped_now > 0 {
                    dropped_for_thread.fetch_add(dropped_now, Ordering::Relaxed);
                }
            };

            loop {
                match rx.try_recv() {
                    Ok(LogCmd::Event(event)) => write_event(event),
                    Ok(LogCmd::Shutdown) | Err(mpsc::TryRecvError::Disconnected) => break,
                    Err(mpsc::TryRecvError::Empty) => {
                        if shutdown_for_thread.load(Ordering::Acquire) {
                            break;
                        }
                        match rx.recv() {
                            Ok(LogCmd::Event(event)) => write_event(event),
                            Ok(LogCmd::Shutdown) | Err(_) => break,
                        }
                    }
                }
            }
            sink.flush();
        })?;

    Ok(LogHandle {
        sender: LogSender {
            inner: Some(Arc::new(LogSenderInner {
                tx,
                dropped,
                shutdown,
            })),
        },
        thread: Some(thread),
        done,
    })
}

struct RotatingFileWriter {
    path: PathBuf,
    rotated_path: PathBuf,
    max_bytes: u64,
    next_rotate_at: u64,
    current_size: u64,
    file: Option<BufWriter<File>>,
}

impl RotatingFileWriter {
    fn new(path: PathBuf, max_bytes: u64) -> Self {
        let rotated_path = rotated_log_path(&path);
        Self {
            path,
            rotated_path,
            max_bytes,
            next_rotate_at: max_bytes,
            current_size: 0,
            file: None,
        }
    }

    fn ensure_open(&mut self) -> bool {
        if self.file.is_some() {
            return true;
        }
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
            && !create_private_dir(parent)
        {
            return false;
        }
        let Ok(file) = open_private_log_file(&self.path) else {
            return false;
        };
        self.current_size = file
            .metadata()
            .map(|m| m.len())
            .unwrap_or(self.current_size);
        self.file = Some(BufWriter::new(file));
        true
    }

    fn rotate(&mut self, rotation_header: Option<&str>) {
        if let Some(mut writer) = self.file.take() {
            let _ = writer.flush();
        }
        match fs::rename(&self.path, &self.rotated_path) {
            Ok(()) => {
                self.current_size = 0;
                self.next_rotate_at = self.max_bytes;
                if self.ensure_open()
                    && let Some(header) = rotation_header
                    && let Some(writer) = self.file.as_mut()
                    && writer.write_all(header.as_bytes()).is_ok()
                    && writer.flush().is_ok()
                {
                    self.current_size = self.current_size.saturating_add(header.len() as u64);
                }
            }
            Err(_) => {
                if self.ensure_open() {
                    self.next_rotate_at = self.current_size.saturating_add(self.max_bytes);
                }
            }
        }
    }
}

impl LineSink for RotatingFileWriter {
    fn write_line(&mut self, line: &str, rotation_header: Option<&str>) -> bool {
        if !self.ensure_open() {
            return false;
        }
        let line_len = line.len() as u64;
        if self.current_size > 0 && self.current_size.saturating_add(line_len) > self.next_rotate_at
        {
            self.rotate(rotation_header);
        }
        let Some(writer) = self.file.as_mut() else {
            return false;
        };
        if writer.write_all(line.as_bytes()).is_ok() && writer.flush().is_ok() {
            self.current_size = self.current_size.saturating_add(line_len);
            true
        } else {
            self.file = None;
            false
        }
    }

    fn flush(&mut self) {
        if let Some(writer) = self.file.as_mut() {
            let _ = writer.flush();
        }
    }
}

fn create_private_dir(dir: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        if fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .is_err()
        {
            return false;
        }
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        true
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir).is_ok()
    }
}

fn open_private_log_file(path: &Path) -> std::io::Result<File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)?;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        OpenOptions::new().create(true).append(true).open(path)
    }
}

pub fn rotated_log_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".1");
    PathBuf::from(os)
}

#[cfg(test)]
mod tests {
    use super::format::write_ts;
    use super::*;
    use inflect_core::{FailureKind, PermissionState};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_log_path(label: &str) -> PathBuf {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!(
                "inflect-log-test-{label}-{}-{nanos}-{seq}",
                std::process::id()
            ))
            .join("logs")
            .join("inflect.log")
    }

    // Failure modes covered:
    // 1. Leap-day / epoch timestamp math drifts by a day or formats invalid ISO-8601.
    // 2. Multiline failure detail splits into multiple lines and breaks line-oriented parsing.
    // 3. Invalid latency prints a bogus number (like u32::MAX) instead of `invalid`.

    #[test]
    fn an_update_step_is_one_line_without_the_home_folder() {
        let mut out = String::new();
        format_log_event(
            &LogEvent::Update(Box::new(UpdateLogPayload {
                at_ms: 0,
                step: UpdateStep::InstallFailed,
                version: Some("0.2.0-nightly.20261222".to_owned()),
                reason: Some(FailureReason::new_with_homes(
                    inflect_core::FailureKind::Other,
                    "/Users/someone/Applications\nis not writable",
                    &[Path::new("/Users/someone")],
                )),
            })),
            &mut out,
        );
        assert!(out.contains(
            " event=update step=install_failed version=0.2.0-nightly.20261222 reason_kind=other reason="
        ));
        assert!(!out.contains("someone") && !out.contains('\n'), "{out}");
    }

    #[test]
    fn formats_iso_utc_timestamps_single_line_reasons_and_invalid_latencies() {
        let mut s = String::new();
        write_ts(&mut s, 0);
        assert_eq!(s, "1970-01-01T00:00:00.000Z");

        s.clear();
        write_ts(&mut s, 1_709_251_199_999);
        assert_eq!(s, "2024-02-29T23:59:59.999Z");

        let mut line = String::new();
        format_log_event(
            &LogEvent::ObserverError(Box::new(ReasonLogPayload {
                at_ms: 0,
                reason: FailureReason::new(FailureKind::Io, "line one\nline \"two\"\r\nline three"),
            })),
            &mut line,
        );
        assert!(!line.contains('\n') && !line.contains('\r'));
        assert!(line.contains("reason_kind=io"));
        assert!(line.contains("reason=\"line one line 'two' line three\""));

        let mut first_audio = String::new();
        format_log_event(
            &LogEvent::DictationFirstAudio {
                at_ms: 1_000,
                session: 7,
                key_down_to_first_sample_ms: None,
            },
            &mut first_audio,
        );
        assert!(first_audio.contains("key_down_to_first_sample_ms=invalid"));

        let mut delivered = String::new();
        format_log_event(
            &LogEvent::DictationDelivered(Box::new(DeliveredLogPayload {
                at_ms: 2_000,
                session: 7,
                audio_ms: 900,
                stt_ms: Some(10),
                polish_ms: Some(2),
                deliver_ms: 1,
                release_to_insert_ms: None,
                char_count: 5,
                delivery: LastDelivery::Pasted,
            })),
            &mut delivered,
        );
        assert!(delivered.contains("release_to_insert_ms=invalid"));
    }

    // Failure modes covered:
    // 1. Logs directory is created with world/group-readable mode instead of 0700.
    // 2. Log file or post-rotation file is created with mode other than 0600.
    // 3. Rotation leaves more than one backup or ignores pre-existing file size across restarts.

    #[test]
    fn creates_private_permissions_rotates_once_and_preserves_cap_across_restarts() {
        let log_path = temp_log_path("rotate-perms");
        let rotated = rotated_log_path(&log_path);
        let logs_dir = log_path.parent().unwrap().to_path_buf();
        let root = logs_dir.parent().unwrap().to_path_buf();

        let mut handle = spawn_log_writer_with_limit(log_path.clone(), 200).expect("spawn writer");
        for idx in 0..8 {
            handle.sender.emit(LogEvent::Readiness {
                at_ms: idx * 1_000,
                trigger: if idx == 0 { "launch" } else { "changed" },
                readiness: ReadinessSnapshot {
                    microphone: PermissionState::Granted,
                    accessibility_trusted: true,
                    listen_event_access: true,
                    post_event_access: true,
                    secure_keyboard_input: idx % 2 == 1,
                },
            });
        }
        assert!(handle.finish(Duration::from_secs(2)));

        assert!(log_path.is_file());
        assert!(rotated.is_file());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::metadata(&logs_dir).unwrap().permissions().mode() & 0o777;
            let active_mode = fs::metadata(&log_path).unwrap().permissions().mode() & 0o777;
            let rotated_mode = fs::metadata(&rotated).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700, "logs dir must be 0700");
            assert_eq!(active_mode, 0o600, "active log must be 0600");
            assert_eq!(rotated_mode, 0o600, "rotated log must be 0600");
        }

        let entries: Vec<_> = fs::read_dir(&logs_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 2, "must keep at most one rotated file");

        let mut h2 = spawn_log_writer_with_limit(log_path.clone(), 160).expect("spawn 2");
        for i in 2..=6 {
            h2.sender.emit(LogEvent::HotkeyFirstEvent {
                at_ms: i * 1_000,
                tap_kind: HotkeyTapKind::Active,
                timestamp_unit: HotkeyTimestampUnit::MachTicks,
            });
        }
        assert!(h2.finish(Duration::from_secs(2)));
        assert!(rotated.is_file());

        let _ = fs::remove_dir_all(&root);
    }

    // Failure modes covered:
    // 1. Multiple log rotations overwrite `.1` and lose the latest readiness snapshot completely.
    // 2. Rotated file does not place the latest readiness line first or replays a stale readiness line.

    #[test]
    fn latest_readiness_line_survives_multiple_rotations_as_first_line() {
        let log_path = temp_log_path("readiness-survives");
        let root = log_path.parent().unwrap().parent().unwrap().to_path_buf();

        let mut handle = spawn_log_writer_with_limit(log_path.clone(), 240).expect("spawn writer");
        handle.sender.emit(LogEvent::Readiness {
            at_ms: 1_000,
            trigger: "launch",
            readiness: ReadinessSnapshot {
                microphone: PermissionState::NotDetermined,
                accessibility_trusted: false,
                listen_event_access: false,
                post_event_access: false,
                secure_keyboard_input: false,
            },
        });
        handle.sender.emit(LogEvent::Readiness {
            at_ms: 2_000,
            trigger: "changed",
            readiness: ReadinessSnapshot {
                microphone: PermissionState::Granted,
                accessibility_trusted: true,
                listen_event_access: false,
                post_event_access: true,
                secure_keyboard_input: false,
            },
        });
        for i in 0..20 {
            handle.sender.emit(LogEvent::HotkeyFirstEvent {
                at_ms: 3_000 + i * 1_000,
                tap_kind: HotkeyTapKind::Active,
                timestamp_unit: HotkeyTimestampUnit::Nanoseconds,
            });
        }
        assert!(handle.finish(Duration::from_secs(2)));

        let active = fs::read_to_string(&log_path).expect("read active log");
        let first_line = active.lines().next().expect("non-empty active log");
        assert!(
            first_line.contains(
                "event=readiness trigger=changed microphone=granted accessibility_trusted=true"
            ),
            "expected latest readiness line as first line after rotations, got:\n{active}"
        );
        assert!(
            !first_line.contains("dropped="),
            "replayed readiness header must not carry dropped counter: {first_line}"
        );

        let _ = fs::remove_dir_all(&root);
    }

    // Failure modes covered:
    // 1. Channel blocks the caller when full instead of dropping immediately.
    // 2. Dropped events are lost silently instead of reported on the next written line.
    // 3. Shutdown hangs when the writer is blocked on a slow disk instead of leaving after timeout.

    struct GatedSink {
        gate: Arc<(Mutex<bool>, Condvar)>,
        entered_first_write: Arc<AtomicBool>,
        lines: Arc<Mutex<Vec<String>>>,
    }

    impl LineSink for GatedSink {
        fn write_line(&mut self, line: &str, _rotation_header: Option<&str>) -> bool {
            self.entered_first_write.store(true, Ordering::Release);
            let (lock, cvar) = &*self.gate;
            let mut open = lock.lock().unwrap();
            while !*open {
                open = cvar.wait(open).unwrap();
            }
            self.lines.lock().unwrap().push(line.to_owned());
            true
        }

        fn flush(&mut self) {}
    }

    #[test]
    fn bounded_channel_drops_without_blocking_and_reports_count_on_next_line() {
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let entered = Arc::new(AtomicBool::new(false));
        let lines = Arc::new(Mutex::new(Vec::new()));

        let mut handle = spawn_log_writer_with_sink(
            GatedSink {
                gate: Arc::clone(&gate),
                entered_first_write: Arc::clone(&entered),
                lines: Arc::clone(&lines),
            },
            2,
        )
        .expect("spawn gated sink");

        handle.sender.emit(LogEvent::HotkeyTapStopped { at_ms: 1 });
        let wait_deadline = Instant::now() + Duration::from_secs(2);
        while !entered.load(Ordering::Acquire) {
            assert!(Instant::now() < wait_deadline, "writer never entered sink");
            thread::sleep(Duration::from_millis(2));
        }

        let started = Instant::now();
        for i in 2..=8 {
            handle.sender.emit(LogEvent::HotkeyTapStopped { at_ms: i });
        }
        assert!(
            started.elapsed() < Duration::from_millis(100),
            "emit must never block when channel is full"
        );

        {
            let (lock, cvar) = &*gate;
            *lock.lock().unwrap() = true;
            cvar.notify_all();
        }
        thread::sleep(Duration::from_millis(20));
        handle.sender.emit(LogEvent::HotkeyTapStopped { at_ms: 99 });
        assert!(handle.finish(Duration::from_secs(2)));

        let written = lines.lock().unwrap();
        let reported_drops: u64 = written
            .iter()
            .filter_map(|l| {
                l.split_whitespace()
                    .find_map(|tok| tok.strip_prefix("dropped="))
                    .and_then(|n| n.parse::<u64>().ok())
            })
            .sum();
        assert_eq!(
            reported_drops, 5,
            "expected 5 dropped events reported in lines: {written:?}"
        );
    }

    #[test]
    fn shutdown_returns_after_fixed_timeout_when_disk_stalls() {
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let entered = Arc::new(AtomicBool::new(false));
        let lines = Arc::new(Mutex::new(Vec::new()));

        let mut handle = spawn_log_writer_with_sink(
            GatedSink {
                gate: Arc::clone(&gate),
                entered_first_write: Arc::clone(&entered),
                lines,
            },
            4,
        )
        .expect("spawn stalled sink");

        handle.sender.emit(LogEvent::HotkeyTapStopped { at_ms: 1 });
        let wait_deadline = Instant::now() + Duration::from_secs(2);
        while !entered.load(Ordering::Acquire) {
            assert!(Instant::now() < wait_deadline, "writer never entered sink");
            thread::sleep(Duration::from_millis(2));
        }

        let started = Instant::now();
        let finished_cleanly = handle.finish(Duration::from_millis(60));
        let elapsed = started.elapsed();
        assert!(!finished_cleanly, "stalled sink must time out");
        assert!(
            elapsed < Duration::from_millis(400),
            "shutdown must not hang on slow disk (took {elapsed:?})"
        );

        let (lock, cvar) = &*gate;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }

    #[test]
    fn failed_rotation_keeps_real_length_avoids_header_spam_and_retries_at_next_limit() {
        let log_path = temp_log_path("rotate-fail-recover");
        let rotated = rotated_log_path(&log_path);
        let logs_dir = log_path.parent().unwrap().to_path_buf();
        let root = logs_dir.parent().unwrap().to_path_buf();

        // Placing a non-empty directory at `.1` causes `fs::rename` to fail on every OS.
        fs::create_dir_all(&rotated).expect("create blocking dir");
        fs::write(rotated.join("blocker"), b"lock").expect("populate blocking dir");

        let mut writer = RotatingFileWriter::new(log_path.clone(), 120);
        let readiness_header = "2026-12-19T10:00:00.000Z event=readiness trigger=launch\n";
        let payload_line = "2026-12-19T10:00:01.000Z event=hotkey.action action=down\n";

        assert!(writer.write_line(readiness_header, None));
        // Cross 120 bytes: rename fails, file stays open with its real size, no duplicate header.
        assert!(writer.write_line(payload_line, Some(readiness_header)));
        assert!(writer.write_line(payload_line, Some(readiness_header)));

        let actual_len = fs::metadata(&log_path).expect("log metadata").len();
        assert_eq!(
            writer.current_size, actual_len,
            "current_size must match real file length after failed rotation"
        );
        assert!(
            writer.next_rotate_at > actual_len,
            "next_rotate_at must advance past current length to prevent per-line rename storms"
        );
        let contents_while_blocked = fs::read_to_string(&log_path).expect("read active log");
        let readiness_count = contents_while_blocked
            .lines()
            .filter(|l| l.contains("event=readiness"))
            .count();
        assert_eq!(
            readiness_count, 1,
            "failed rotation must not append duplicate readiness headers:\n{contents_while_blocked}"
        );

        // Remove the blocker and keep writing until the next limit triggers a real rotation.
        fs::remove_dir_all(&rotated).expect("clear blocking dir");
        for _ in 0..4 {
            assert!(writer.write_line(payload_line, Some(readiness_header)));
        }

        assert!(
            rotated.is_file(),
            "rotation must succeed once the blocker is gone and the next limit is reached"
        );
        assert_eq!(
            writer.next_rotate_at, 120,
            "next_rotate_at must reset to max_bytes after a successful rotation"
        );
        let active_after = fs::read_to_string(&log_path).expect("read rotated active log");
        assert!(
            active_after
                .lines()
                .next()
                .is_some_and(|l| l.contains("event=readiness")),
            "fresh active log after successful rotation must lead with readiness header:\n{active_after}"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hot_path_log_event_size_stays_compact() {
        assert!(
            std::mem::size_of::<LogEvent>() <= 40,
            "LogEvent grew to {} bytes",
            std::mem::size_of::<LogEvent>()
        );
    }
}
