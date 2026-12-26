//! Test-only fake `inflect-llm-worker` binary for the rewrite helper tests in
//! `crates/inflect-llm/tests/local_llama.rs` and `crates/inflect-llm/src/local/tests.rs`.
//!
//! Built as a Cargo example so `cargo test` builds it alongside the test suite while release
//! binary builds (`cargo build --release --bins` / `cargo build --release --workspace`) exclude it.
//!
//! The file name it is started under picks its behavior (see `Mode`). Marker files go in
//! the folder of the `--model` path, which each test makes for itself.

use inflect_llm::worker_protocol::{WorkerEvent, WorkerRequest};
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    StallStartup,
    StallMidstream,
    /// Answers every request with one token.
    Simple,
    /// Marks `req_received`, then waits up to 5 s for a cancel.
    PostWriteCancel,
    /// Marks `req_active`, then waits up to 10 s for a cancel or `release_req`.
    GatedActive,
    /// A prompt with "final" marks `final_started` and waits up to 10 s for a cancel or
    /// `release_final`. Any other prompt finishes at once.
    Cancellable,
    /// Records each cancel in `cancel_received`. A "speculative" prompt marks
    /// `spec_done_emitted` after it finishes.
    IdProtocol,
    /// The prompt "second" marks `req2_started` and waits up to 5 s for a cancel.
    MonotonicCancel,
    /// Reads nothing until its stdin holds bytes, marks `pipe_filled`, and waits for
    /// `drain_pipe` before it reads. Then each request waits 0.4 s for a cancel.
    DelayedDrain,
    /// Reads one byte of stdin, marks `write_started`, then reads nothing more until
    /// `stop_worker` exists or 15 s pass.
    NonReading,
    /// Appends its pid to `pids.log`, then answers every request with one token.
    PidLogging,
    /// Appends the instructions of each request to `requests.log`, then answers with one token.
    /// Says it was cancelled when they are "sys-b".
    RequestLogging,
    /// Sends one token right after Ready and never reads stdin. Waits for `stop_worker` or
    /// 15 s. Whatever the parent writes stays in the pipe.
    NeverDraining,
    /// Answers a request with tokens as fast as it can until `stop_worker` exists or 10 s
    /// pass, then with Done.
    Flood,
}

const EXACT_MODES: &[(&str, Mode)] = &[
    ("simple-worker", Mode::Simple),
    ("post-write-cancel-worker", Mode::PostWriteCancel),
    ("gated-active-worker", Mode::GatedActive),
    ("cancellable-worker", Mode::Cancellable),
    ("id-protocol-worker", Mode::IdProtocol),
    ("monotonic-cancel-worker", Mode::MonotonicCancel),
    ("delayed-drain-worker", Mode::DelayedDrain),
    ("non-reading-worker", Mode::NonReading),
    ("pid-logging-worker", Mode::PidLogging),
    ("request-logging-worker", Mode::RequestLogging),
    ("never-draining-worker", Mode::NeverDraining),
    ("flood-worker", Mode::Flood),
];

fn parse_mode_name(raw: &str) -> Option<Mode> {
    let lower = raw.to_ascii_lowercase();
    if let Some((_, mode)) = EXACT_MODES.iter().find(|(name, _)| *name == lower) {
        return Some(*mode);
    }
    if lower.contains("stall-startup") || lower.contains("stall_startup") {
        Some(Mode::StallStartup)
    } else if lower.contains("stall-midstream") || lower.contains("stall_midstream") {
        Some(Mode::StallMidstream)
    } else if lower.contains("normal") {
        Some(Mode::Normal)
    } else {
        None
    }
}

fn detect_mode(args: &[String]) -> Mode {
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--fake-mode"
            && let Some(val) = args.get(i + 1)
            && let Some(mode) = parse_mode_name(val)
        {
            return mode;
        }
        i += 1;
    }

    if let Some(arg0) = args.first()
        && let Some(stem) = Path::new(arg0).file_stem().and_then(|s| s.to_str())
        && let Some(mode) = parse_mode_name(stem)
    {
        return mode;
    }

    if let Ok(exe) = env::current_exe()
        && let Some(stem) = exe.file_stem().and_then(|s| s.to_str())
        && let Some(mode) = parse_mode_name(stem)
    {
        return mode;
    }

    Mode::Normal
}

fn parse_idle_timeout(args: &[String]) -> Option<Duration> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--idle-timeout-ms"
            && let Some(val) = args.get(i + 1)
            && let Ok(ms) = val.parse::<u64>()
        {
            return Some(Duration::from_millis(ms));
        }
        i += 1;
    }
    None
}

/// The folder of the `--model` path.
fn model_dir(args: &[String]) -> PathBuf {
    args.windows(2)
        .find(|pair| pair[0] == "--model")
        .and_then(|pair| Path::new(&pair[1]).parent().map(Path::to_path_buf))
        .unwrap_or_else(env::temp_dir)
}

/// Writes `name` in `dir` so a reader never sees it half written.
fn write_marker(dir: &Path, name: &str, contents: &str) {
    let tmp = dir.join(format!("{name}.tmp"));
    let _ = fs::write(&tmp, contents);
    let _ = fs::rename(&tmp, dir.join(name));
}

fn append_line(path: &Path, line: &str) {
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open log");
    writeln!(log, "{line}").expect("write log");
}

fn send_event(writer: &mut impl Write, event: &WorkerEvent) {
    let line = serde_json::to_string(event).expect("serialize worker event");
    if writeln!(writer, "{line}").is_err() || writer.flush().is_err() {
        process::exit(0);
    }
}

fn token(writer: &mut impl Write, text: &str) {
    send_event(
        writer,
        &WorkerEvent::Token {
            text: text.to_owned(),
        },
    );
}

fn done(writer: &mut impl Write, infer_ms: u32, prompt_tokens: u32, completion_tokens: u32) {
    send_event(
        writer,
        &WorkerEvent::Done {
            infer_ms,
            prompt_tokens: Some(prompt_tokens),
            completion_tokens: Some(completion_tokens),
        },
    );
}

/// Requests other than `Cancel`, read on their own thread as the real helper does. A cancel
/// only raises `cancelled_up_to`. `None` means stdin closed.
struct Requests {
    rx: mpsc::Receiver<Option<WorkerRequest>>,
    cancelled_up_to: Arc<AtomicU64>,
}

impl Requests {
    fn spawn(on_cancel: impl Fn(u64) + Send + 'static) -> Self {
        let cancelled_up_to = Arc::new(AtomicU64::new(0));
        let seen = Arc::clone(&cancelled_up_to);
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(io::stdin().lock());
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if line.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<WorkerRequest>(line.trim()) {
                    Ok(WorkerRequest::Cancel { id }) => {
                        let now = seen.fetch_max(id, Ordering::SeqCst).max(id);
                        on_cancel(now);
                    }
                    Ok(req) => {
                        if tx.send(Some(req)).is_err() {
                            return;
                        }
                    }
                    Err(_) => process::exit(1),
                }
            }
            let _ = tx.send(None);
        });
        Self {
            rx,
            cancelled_up_to,
        }
    }

    /// The next `Complete`, as `(id, user_prompt)`. Exits on `Shutdown` or a closed stdin.
    fn next_complete(&self) -> (u64, String) {
        match self.rx.recv() {
            Ok(Some(WorkerRequest::Complete {
                id, user_prompt, ..
            })) => (id, user_prompt),
            _ => process::exit(0),
        }
    }

    fn is_cancelled(&self, id: u64) -> bool {
        self.cancelled_up_to.load(Ordering::SeqCst) >= id
    }

    /// Waits up to `timeout` for a cancel of `id` or for `release` to exist.
    fn wait(&self, id: u64, timeout: Duration, release: Option<&Path>) -> Wait {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if self.is_cancelled(id) {
                return Wait::Cancelled;
            }
            if release.is_some_and(Path::exists) {
                return Wait::Released;
            }
            thread::sleep(Duration::from_millis(5));
        }
        Wait::TimedOut
    }
}

enum Wait {
    Cancelled,
    Released,
    TimedOut,
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = detect_mode(&args);
    let dir = model_dir(&args);
    let stdout = io::stdout();
    let mut writer = stdout.lock();

    match mode {
        Mode::StallStartup => {
            thread::sleep(Duration::from_secs(15));
        }
        Mode::StallMidstream => {
            send_event(&mut writer, &WorkerEvent::Ready { load_ms: 1 });
            write_marker(&dir, "midstream_waiting", "1");
            let mut line = String::new();
            let _ = io::stdin().read_line(&mut line);
            token(&mut writer, "Hello ");
            write_marker(&dir, "midstream_token_sent", "1");
            thread::sleep(Duration::from_secs(15));
        }
        Mode::Normal => run_normal(&args, &mut writer),
        Mode::NonReading => {
            send_event(&mut writer, &WorkerEvent::Ready { load_ms: 1 });
            let mut byte = [0u8; 1];
            if raw_stdin().read(&mut byte).is_ok_and(|n| n == 1) {
                write_marker(&dir, "write_started", "1");
            }
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline && !dir.join("stop_worker").exists() {
                thread::sleep(Duration::from_millis(10));
            }
        }
        Mode::NeverDraining => {
            send_event(&mut writer, &WorkerEvent::Ready { load_ms: 1 });
            token(&mut writer, "first");
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline && !dir.join("stop_worker").exists() {
                thread::sleep(Duration::from_millis(10));
            }
        }
        Mode::PidLogging => {
            append_line(&dir.join("pids.log"), &process::id().to_string());
            let requests = Requests::spawn(|_| {});
            send_event(&mut writer, &WorkerEvent::Ready { load_ms: 1 });
            loop {
                let _ = requests.next_complete();
                token(&mut writer, "tok");
                done(&mut writer, 1, 1, 1);
            }
        }
        Mode::RequestLogging => {
            let requests = Requests::spawn(|_| {});
            send_event(&mut writer, &WorkerEvent::Ready { load_ms: 1 });
            while let Ok(Some(WorkerRequest::Complete { system_prompt, .. })) = requests.rx.recv() {
                append_line(&dir.join("requests.log"), &system_prompt);
                if system_prompt == "sys-b" {
                    send_event(&mut writer, &WorkerEvent::Cancelled);
                } else {
                    token(&mut writer, "Polished.");
                    done(&mut writer, 1, 5, 1);
                }
            }
        }
        Mode::DelayedDrain => {
            send_event(&mut writer, &WorkerEvent::Ready { load_ms: 1 });
            // Watch for bytes without taking one, so the pipe stays as full as the parent made it.
            if wait_stdin_has_bytes(Duration::from_secs(10)) {
                write_marker(&dir, "pipe_filled", "1");
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline && !dir.join("drain_pipe").exists() {
                thread::sleep(Duration::from_millis(5));
            }
            let requests = Requests::spawn(|_| {});
            loop {
                let (id, _) = requests.next_complete();
                match requests.wait(id, Duration::from_millis(400), None) {
                    Wait::Cancelled => send_event(&mut writer, &WorkerEvent::Cancelled),
                    _ => {
                        write_marker(&dir, "ran_to_end", "1");
                        token(&mut writer, "Should have cancelled");
                        done(&mut writer, 400, 1, 1);
                    }
                }
            }
        }
        Mode::IdProtocol => {
            let marker_dir = dir.clone();
            let requests = Requests::spawn(move |up_to| {
                write_marker(&marker_dir, "cancel_received", &up_to.to_string());
            });
            send_event(&mut writer, &WorkerEvent::Ready { load_ms: 1 });
            loop {
                let (id, prompt) = requests.next_complete();
                if requests.is_cancelled(id) {
                    send_event(&mut writer, &WorkerEvent::Cancelled);
                } else if prompt.contains("speculative") {
                    token(&mut writer, "Spec.");
                    done(&mut writer, 5, 4, 1);
                    write_marker(&dir, "spec_done_emitted", "1");
                } else {
                    token(&mut writer, "Final answer.");
                    done(&mut writer, 5, 4, 2);
                }
            }
        }
        _ => {
            let requests = Requests::spawn(|_| {});
            send_event(&mut writer, &WorkerEvent::Ready { load_ms: 1 });
            loop {
                let (id, prompt) = requests.next_complete();
                answer(mode, &dir, &requests, id, &prompt, &mut writer);
            }
        }
    }
}

/// One request for the modes that share the plain request loop.
fn answer(
    mode: Mode,
    dir: &Path,
    requests: &Requests,
    id: u64,
    prompt: &str,
    writer: &mut impl Write,
) {
    match mode {
        Mode::Simple => {
            token(writer, "ok");
            done(writer, 1, 1, 1);
        }
        Mode::PostWriteCancel => {
            write_marker(dir, "req_received", "1");
            match requests.wait(id, Duration::from_secs(5), None) {
                Wait::Cancelled => send_event(writer, &WorkerEvent::Cancelled),
                _ => {
                    write_marker(dir, "ran_to_end", "1");
                    token(writer, "late");
                    done(writer, 5000, 1, 1);
                }
            }
        }
        Mode::GatedActive => {
            write_marker(dir, "req_active", "1");
            let release = dir.join("release_req");
            match requests.wait(id, Duration::from_secs(10), Some(&release)) {
                Wait::Cancelled => send_event(writer, &WorkerEvent::Cancelled),
                Wait::Released => {
                    token(writer, "done");
                    done(writer, 1, 1, 1);
                }
                Wait::TimedOut => {}
            }
        }
        Mode::Cancellable if prompt.contains("final") => {
            write_marker(dir, "final_started", "1");
            let release = dir.join("release_final");
            match requests.wait(id, Duration::from_secs(10), Some(&release)) {
                Wait::Cancelled => send_event(writer, &WorkerEvent::Cancelled),
                Wait::Released => {
                    token(writer, "Final answer.");
                    done(writer, 5, 5, 2);
                }
                Wait::TimedOut => {}
            }
        }
        Mode::Cancellable => {
            token(writer, "Speculative.");
            done(writer, 5, 5, 1);
        }
        Mode::MonotonicCancel if prompt == "second" => {
            write_marker(dir, "req2_started", "1");
            match requests.wait(id, Duration::from_secs(5), None) {
                Wait::Cancelled => send_event(writer, &WorkerEvent::Cancelled),
                _ => {
                    write_marker(dir, "ran_to_end", "1");
                    token(writer, "Should have cancelled");
                    done(writer, 5000, 1, 1);
                }
            }
        }
        Mode::Flood => {
            let stop = dir.join("stop_worker");
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline && !stop.exists() {
                for _ in 0..100 {
                    token(writer, "x");
                }
            }
            done(writer, 1, 1, 1);
        }
        Mode::MonotonicCancel => {
            if requests.is_cancelled(id) {
                send_event(writer, &WorkerEvent::Cancelled);
            } else {
                token(writer, &format!("ok:{prompt}"));
                done(writer, 1, 1, 1);
            }
        }
        Mode::Normal
        | Mode::StallStartup
        | Mode::StallMidstream
        | Mode::DelayedDrain
        | Mode::IdProtocol
        | Mode::NonReading
        | Mode::PidLogging
        | Mode::RequestLogging
        | Mode::NeverDraining => unreachable!("{mode:?} has its own loop"),
    }
}

fn run_normal(args: &[String], writer: &mut impl Write) {
    let idle_timeout = parse_idle_timeout(args);
    let pid = process::id();
    send_event(writer, &WorkerEvent::Ready { load_ms: 5 });

    let (tx, rx) = mpsc::channel::<Option<String>>();
    thread::spawn(move || {
        let stdin = io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => {
                    let _ = tx.send(None);
                    break;
                }
                Ok(_) => {
                    if tx.send(Some(line)).is_err() {
                        break;
                    }
                }
            }
        }
    });

    loop {
        let line = match idle_timeout {
            Some(timeout) => match rx.recv_timeout(timeout) {
                Ok(Some(line)) => line,
                Ok(None) | Err(_) => process::exit(0),
            },
            None => match rx.recv() {
                Ok(Some(line)) => line,
                Ok(None) | Err(_) => process::exit(0),
            },
        };

        let req: WorkerRequest = match serde_json::from_str(&line) {
            Ok(req) => req,
            Err(_) => process::exit(1),
        };

        match req {
            WorkerRequest::Shutdown => process::exit(0),
            WorkerRequest::Cancel { .. } => {}
            WorkerRequest::Complete { .. } => {
                token(writer, &format!("pid={pid}: "));
                thread::sleep(Duration::from_millis(10));
                token(writer, "Ship it.");
                done(writer, 12, 9, 3);
            }
        }
    }
}

/// True once stdin holds at least one unread byte, without reading it.
#[cfg(unix)]
fn wait_stdin_has_bytes(timeout: Duration) -> bool {
    let mut pfd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: `pfd` is a valid pollfd for fd 0, which this process owns.
    unsafe { libc::poll(&mut pfd, 1, ms) > 0 }
}

/// True once stdin holds at least one unread byte, without reading it.
#[cfg(windows)]
fn wait_stdin_has_bytes(timeout: Duration) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;

    let handle = io::stdin().as_raw_handle();
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let mut available = 0u32;
        // SAFETY: `handle` is this process's stdin pipe; no buffer is read into.
        let ok = unsafe {
            PeekNamedPipe(
                handle,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return false;
        }
        if available > 0 {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    false
}

/// Stdin without the buffer `io::stdin` keeps, so a read of one byte takes one byte.
#[cfg(unix)]
fn raw_stdin() -> std::mem::ManuallyDrop<fs::File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    // SAFETY: fd 0 stays open for the life of the process; ManuallyDrop never closes it.
    std::mem::ManuallyDrop::new(unsafe { fs::File::from_raw_fd(io::stdin().as_raw_fd()) })
}

/// Stdin without the buffer `io::stdin` keeps, so a read of one byte takes one byte.
#[cfg(windows)]
fn raw_stdin() -> std::mem::ManuallyDrop<fs::File> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    // SAFETY: the stdin handle stays open for the life of the process; ManuallyDrop never
    // closes it.
    std::mem::ManuallyDrop::new(unsafe { fs::File::from_raw_handle(io::stdin().as_raw_handle()) })
}
