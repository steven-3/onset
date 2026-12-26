use super::CANCEL_POLL_SLICE;
use crate::http::remaining_or_expired;
#[cfg(not(unix))]
use crate::line_reader::{TimedLine, TimedLineReader};
use crate::worker_protocol::WorkerRequest;
use inflect_core::{InflectError, LlmCancel, Result};
#[cfg(unix)]
use std::io::Read;
use std::io::Write;
use std::process::{ChildStdin, ChildStdout};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub(super) enum SendError {
    BeforeWrite(InflectError),
    Dirty(InflectError),
    /// Windows: the watchdog stopped the write at the deadline or after a cancel. The pipe is
    /// dirty, and the helper was alive when it was stopped.
    #[cfg(windows)]
    Stopped(InflectError),
}

#[derive(Debug)]
pub(super) enum CancelWrite {
    Sent,
    #[cfg(unix)]
    WouldBlock,
    Dirty,
    /// Windows: the Cancel line was still blocked at the request deadline, and the pipe is dirty.
    #[cfg(windows)]
    Expired,
}

#[derive(Debug)]
pub(super) enum LineRead {
    Line(String),
    Eof,
    TimedOut,
}

pub(super) struct WorkerStdin {
    pub(super) pipe: Mutex<Option<ChildStdin>>,
    /// The helper's pid, for the write watchdog's last resort. Every write runs while its caller
    /// holds the helper's `Child`, so the pid cannot name another process during a write.
    #[cfg(windows)]
    pid: u32,
}

impl WorkerStdin {
    #[cfg(unix)]
    pub(super) fn new(stdin: ChildStdin) -> Self {
        Self {
            pipe: Mutex::new(Some(stdin)),
        }
    }

    #[cfg(windows)]
    pub(super) fn new(stdin: ChildStdin, pid: u32) -> Self {
        Self {
            pipe: Mutex::new(Some(stdin)),
            pid,
        }
    }

    pub(super) fn close(&self) {
        let mut pipe = self.pipe.lock().unwrap_or_else(|e| e.into_inner());
        *pipe = None;
    }

    pub(super) fn try_close(&self) {
        if let Ok(mut pipe) = self.pipe.try_lock() {
            *pipe = None;
        }
    }

    /// A cancellable request gives up a blocked write as soon as `cancel` is set. On Windows it
    /// gives it up once the write has stayed blocked `CANCELLED_WRITE_GRACE` after the cancel.
    pub(super) fn write_request(
        &self,
        request: &WorkerRequest,
        deadline: Instant,
        cancel: Option<&LlmCancel>,
    ) -> std::result::Result<(), SendError> {
        let _ = remaining_or_expired(deadline).map_err(SendError::BeforeWrite)?;

        let mut line = serde_json::to_string(request).map_err(|err| {
            SendError::BeforeWrite(InflectError::Llm(format!(
                "failed to serialize worker request: {err}"
            )))
        })?;
        line.push('\n');

        let mut guard = self.pipe.lock().unwrap_or_else(|e| e.into_inner());
        let Some(stdin) = guard.as_mut() else {
            return Err(SendError::Dirty(InflectError::Llm(
                "local llama worker stdin closed".to_owned(),
            )));
        };

        #[cfg(unix)]
        {
            write_all_until(stdin, line.as_bytes(), deadline, cancel)
        }
        #[cfg(windows)]
        {
            write_all_watched(stdin, line.as_bytes(), deadline, cancel, self.pid)
        }
    }

    /// On Unix the pipe never blocks the Cancel line: a full pipe gives `WouldBlock` and the
    /// owner tries again on its next pass. On Windows a write blocks while the pipe is full, so
    /// the Cancel line may take until `deadline` and no longer.
    pub(super) fn try_write_cancel(&self, id: u64, deadline: Instant) -> CancelWrite {
        let Ok(mut line) = serde_json::to_string(&WorkerRequest::Cancel { id }) else {
            return CancelWrite::Dirty;
        };
        line.push('\n');

        let mut guard = self.pipe.lock().unwrap_or_else(|e| e.into_inner());
        let Some(stdin) = guard.as_mut() else {
            return CancelWrite::Dirty;
        };

        #[cfg(unix)]
        {
            let _ = deadline;
            try_write_nonblocking(stdin, line.as_bytes())
        }
        #[cfg(windows)]
        {
            match watched_write(stdin, line.as_bytes(), deadline, None, self.pid) {
                Ok(()) if flush_stdin(stdin).is_ok() => {
                    #[cfg(test)]
                    std::thread::sleep(CANCEL_WRITE_TAKES.with(std::cell::Cell::get));
                    CancelWrite::Sent
                }
                Ok(()) | Err(WatchedWriteError::Io(_)) => CancelWrite::Dirty,
                Err(WatchedWriteError::Stopped(_)) => CancelWrite::Expired,
            }
        }
    }
}

#[cfg(unix)]
fn classify_write_err(written: usize, err: InflectError) -> SendError {
    if written == 0 {
        SendError::BeforeWrite(err)
    } else {
        SendError::Dirty(err)
    }
}

#[cfg(unix)]
pub(super) fn write_all_until(
    stdin: &mut ChildStdin,
    bytes: &[u8],
    deadline: Instant,
    cancel: Option<&LlmCancel>,
) -> std::result::Result<(), SendError> {
    let mut written = 0usize;
    while written < bytes.len() {
        let remaining = match remaining_or_expired(deadline) {
            Ok(rem) => rem,
            Err(err) => return Err(classify_write_err(written, err)),
        };
        if cancel.is_some_and(LlmCancel::is_cancelled) {
            return Err(classify_write_err(
                written,
                InflectError::Llm("local llama request cancelled".to_owned()),
            ));
        }

        match stdin.write(&bytes[written..]) {
            Ok(0) => {
                return Err(SendError::Dirty(InflectError::Llm(
                    "failed to write to llama worker: write returned 0".to_owned(),
                )));
            }
            Ok(n) => written += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                let wait = match cancel {
                    Some(_) => remaining.min(CANCEL_POLL_SLICE),
                    None => remaining,
                };
                // A wait that times out loops back to the deadline and cancel checks above.
                if let Err(err) = wait_stdin_writable(stdin, wait) {
                    return Err(SendError::Dirty(err));
                }
            }
            Err(err) => {
                return Err(SendError::Dirty(InflectError::Llm(format!(
                    "failed to write to llama worker: {err}"
                ))));
            }
        }
    }
    flush_stdin(stdin).map_err(SendError::Dirty)
}

#[cfg(unix)]
pub(super) fn try_write_nonblocking(writer: &mut impl Write, bytes: &[u8]) -> CancelWrite {
    let mut written = 0usize;
    while written < bytes.len() {
        match writer.write(&bytes[written..]) {
            Ok(0) => return CancelWrite::Dirty,
            Ok(n) => written += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                return if written == 0 {
                    CancelWrite::WouldBlock
                } else {
                    CancelWrite::Dirty
                };
            }
            Err(_) => return CancelWrite::Dirty,
        }
    }
    CancelWrite::Sent
}

/// A cancelled request's write that is still blocked this long after the watchdog first sees
/// the cancel is given up. A helper that reads its stdin takes a line in well under a
/// millisecond, so a write still blocked after about six ticks of the Windows timer is with a
/// helper that stopped reading. A helper that is only briefly slow keeps its request.
#[cfg(windows)]
const CANCELLED_WRITE_GRACE: Duration = Duration::from_millis(100);

/// How long the watchdog keeps cancelling a write that does not return before it ends the
/// helper, so the pipe breaks and the write fails. `CancelIoEx` frees a pipe write at once
/// where it works, so this only runs where it does not.
#[cfg(windows)]
const STUCK_WRITE_GRACE: Duration = Duration::from_millis(100);

/// Why the watchdog stopped a Windows write.
#[cfg(windows)]
#[derive(Debug, Clone, Copy)]
enum Stop {
    Deadline,
    Cancelled,
}

#[cfg(windows)]
#[derive(Debug)]
enum WatchedWriteError {
    Stopped(Stop),
    Io(std::io::Error),
}

#[cfg(windows)]
fn write_all_watched(
    stdin: &mut ChildStdin,
    bytes: &[u8],
    deadline: Instant,
    cancel: Option<&LlmCancel>,
    pid: u32,
) -> std::result::Result<(), SendError> {
    // The check in `write_request` ran before the pipe lock, which can take a while to get.
    let _ = remaining_or_expired(deadline).map_err(SendError::BeforeWrite)?;
    if cancel.is_some_and(LlmCancel::is_cancelled) {
        return Err(SendError::BeforeWrite(InflectError::Llm(
            "local llama request cancelled".to_owned(),
        )));
    }
    match watched_write(stdin, bytes, deadline, cancel, pid) {
        Ok(()) => flush_stdin(stdin).map_err(SendError::Dirty),
        Err(WatchedWriteError::Stopped(Stop::Deadline)) => Err(SendError::Stopped(
            InflectError::Network("request deadline expired".to_owned()),
        )),
        Err(WatchedWriteError::Stopped(Stop::Cancelled)) => Err(SendError::Stopped(
            InflectError::Llm("local llama request cancelled".to_owned()),
        )),
        Err(WatchedWriteError::Io(err)) => Err(SendError::Dirty(InflectError::Llm(format!(
            "failed to write to llama worker: {err}"
        )))),
    }
}

#[cfg(all(test, windows))]
thread_local! {
    /// Set on a request's thread, its writes skip `CancelIoEx`, as if the cancel did not
    /// reach the write. Tests use it to reach the watchdog's last resort.
    pub(super) static IGNORE_CANCEL_IO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Set on a request's thread, a Cancel line that went in returns this much later, as if its
    /// write had blocked that long. Tests use it to end a Cancel write at the deadline.
    pub(super) static CANCEL_WRITE_TAKES: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
}

/// Writes all of `bytes` to the helper while a watchdog thread watches the write. A Windows
/// pipe write blocks until the helper takes the bytes. The watchdog stops it with `CancelIoEx`
/// at `deadline`, or once `cancel` has stayed set for `CANCELLED_WRITE_GRACE`, and cancels
/// again every slice until the write returns. A write still there `STUCK_WRITE_GRACE` after the
/// first cancel makes the watchdog end the helper `pid`, trying again every slice until Windows
/// ends it. How much of a stopped write went in is unknown, so the pipe is dirty. A write that
/// went in whole wins over a stop that came after, unless the watchdog began to end the helper
/// first: `state` records which came first. A slice lasts about 16 ms on Windows (see
/// `CANCEL_POLL_SLICE`).
#[cfg(windows)]
fn watched_write(
    stdin: &mut ChildStdin,
    bytes: &[u8],
    deadline: Instant,
    cancel: Option<&LlmCancel>,
    pid: u32,
) -> std::result::Result<(), WatchedWriteError> {
    use std::os::windows::io::AsRawHandle;
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::mpsc::{self, RecvTimeoutError};

    #[cfg(test)]
    let cancel_io = !IGNORE_CANCEL_IO.with(std::cell::Cell::get);
    #[cfg(not(test))]
    let cancel_io = true;
    const WRITING: u8 = 0;
    const WROTE: u8 = 1;
    const ENDING_HELPER: u8 = 2;
    let state = AtomicU8::new(WRITING);
    let handle = stdin.as_raw_handle() as usize;
    let (done_tx, done_rx) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let state = &state;
        let watchdog = scope.spawn(move || {
            let mut cancel_seen: Option<Instant> = None;
            let mut stopped: Option<(Stop, Instant)> = None;
            let mut ended = false;
            loop {
                let wait = if stopped.is_some() || cancel.is_some() {
                    CANCEL_POLL_SLICE
                } else {
                    deadline.saturating_duration_since(Instant::now())
                };
                if !matches!(done_rx.recv_timeout(wait), Err(RecvTimeoutError::Timeout)) {
                    return stopped.map(|(stop, _)| stop);
                }
                let now = Instant::now();
                if stopped.is_none() {
                    if now >= deadline {
                        stopped = Some((Stop::Deadline, now));
                    } else if cancel.is_some_and(LlmCancel::is_cancelled) {
                        let seen = *cancel_seen.get_or_insert(now);
                        if now.duration_since(seen) >= CANCELLED_WRITE_GRACE {
                            stopped = Some((Stop::Cancelled, now));
                        }
                    }
                }
                let Some((_, since)) = stopped else {
                    continue;
                };
                if cancel_io {
                    inflect_core::windows_helper::cancel_pending_io(handle);
                }
                // Ends the helper unless the write went in first. The state stays
                // ENDING_HELPER once claimed, so a failed attempt is tried again next slice.
                if !ended
                    && now.duration_since(since) >= STUCK_WRITE_GRACE
                    && state.compare_exchange(
                        WRITING,
                        ENDING_HELPER,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ) != Err(WROTE)
                {
                    ended = inflect_core::windows_helper::terminate_process(pid);
                }
            }
        });
        let wrote = stdin.write_all(bytes);
        let wrote_first = state
            .compare_exchange(WRITING, WROTE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok();
        drop(done_tx);
        let stopped = watchdog.join().unwrap_or(Some(Stop::Deadline));
        match stopped {
            _ if wrote.is_ok() && wrote_first => Ok(()),
            Some(stop) => Err(WatchedWriteError::Stopped(stop)),
            None => wrote.map_err(WatchedWriteError::Io),
        }
    })
}

#[cfg(unix)]
fn timeout_ms_ceil(remaining: Duration) -> libc::c_int {
    let ms =
        remaining.as_millis() + u128::from(!remaining.subsec_nanos().is_multiple_of(1_000_000));
    i32::try_from(ms).unwrap_or(i32::MAX).max(1)
}

/// Returns when the pipe can take more bytes or `timeout` has passed.
#[cfg(unix)]
fn wait_stdin_writable(stdin: &ChildStdin, timeout: Duration) -> Result<()> {
    use std::os::fd::AsRawFd;
    let mut pfd = libc::pollfd {
        fd: stdin.as_raw_fd(),
        events: libc::POLLOUT,
        revents: 0,
    };
    let ready = unsafe { libc::poll(&mut pfd, 1, timeout_ms_ceil(timeout)) };
    if ready < 0 {
        let poll_err = std::io::Error::last_os_error();
        if poll_err.kind() == std::io::ErrorKind::Interrupted {
            return Ok(());
        }
        return Err(InflectError::Io(format!(
            "poll on llama worker stdin failed: {poll_err}"
        )));
    }
    if ready > 0 && pfd.revents & libc::POLLNVAL != 0 {
        return Err(InflectError::Llm(
            "failed to write to llama worker: invalid pipe fd".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn flush_stdin(_stdin: &mut ChildStdin) -> Result<()> {
    Ok(())
}

#[cfg(not(unix))]
fn flush_stdin(stdin: &mut ChildStdin) -> Result<()> {
    stdin
        .flush()
        .map_err(|err| InflectError::Llm(format!("failed to write to llama worker: {err}")))
}

#[cfg(unix)]
pub(super) fn configure_pipes(stdin: &ChildStdin, stdout: &ChildStdout) -> Result<()> {
    set_nonblocking(stdin)?;
    set_nonblocking(stdout)
}

#[cfg(not(unix))]
pub(super) fn configure_pipes(_stdin: &ChildStdin, _stdout: &ChildStdout) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
pub(super) fn read_line_until(
    stdout: &mut ChildStdout,
    read_buf: &mut Vec<u8>,
    deadline: Instant,
) -> Result<LineRead> {
    loop {
        if let Some(pos) = read_buf.iter().position(|&b| b == b'\n') {
            let mut line_bytes: Vec<u8> = read_buf.drain(..=pos).collect();
            while matches!(line_bytes.last(), Some(b'\n' | b'\r')) {
                line_bytes.pop();
            }
            let line = String::from_utf8(line_bytes).map_err(|err| {
                InflectError::Llm(format!("invalid UTF-8 from llama worker: {err}"))
            })?;
            return Ok(LineRead::Line(line));
        }

        let Some(remaining) = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
        else {
            return Ok(LineRead::TimedOut);
        };

        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let mut pfd = libc::pollfd {
                fd: stdout.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let ready = unsafe { libc::poll(&mut pfd, 1, timeout_ms_ceil(remaining)) };
            if ready == 0 {
                return Ok(LineRead::TimedOut);
            }
            if ready < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(InflectError::Io(format!(
                    "poll on llama worker failed: {err}"
                )));
            }

            let mut chunk = [0u8; 4096];
            match stdout.read(&mut chunk) {
                Ok(0) => {
                    if read_buf.is_empty() {
                        return Ok(LineRead::Eof);
                    }
                    let tail = std::mem::take(read_buf);
                    let line = String::from_utf8(tail).map_err(|err| {
                        InflectError::Llm(format!("invalid UTF-8 from llama worker: {err}"))
                    })?;
                    return Ok(LineRead::Line(line));
                }
                Ok(n) => read_buf.extend_from_slice(&chunk[..n]),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(err) => {
                    return Err(InflectError::Io(format!(
                        "failed reading llama worker output: {err}"
                    )));
                }
            }
        }
    }
}

/// Windows pipes have no poll. A thread reads the helper's lines, so a read can stop at its
/// deadline and the request owner gets to send a cancel.
#[cfg(not(unix))]
pub(super) fn read_line_until(stdout: &mut TimedLineReader, deadline: Instant) -> Result<LineRead> {
    Ok(match stdout.read_line_until(deadline)? {
        TimedLine::Line(line) => LineRead::Line(line),
        TimedLine::Eof => LineRead::Eof,
        TimedLine::TimedOut => LineRead::TimedOut,
    })
}

#[cfg(unix)]
pub(super) fn set_nonblocking<T: std::os::fd::AsRawFd>(stream: &T) -> Result<()> {
    let fd = stream.as_raw_fd();
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 {
            return Err(InflectError::Io(format!(
                "fcntl(F_GETFL) failed: {}",
                std::io::Error::last_os_error()
            )));
        }
        if libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(InflectError::Io(format!(
                "fcntl(F_SETFL) failed: {}",
                std::io::Error::last_os_error()
            )));
        }
    }
    Ok(())
}
