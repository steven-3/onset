use inflect_core::{InflectError, SttEngine, SttOptions, Transcript};
use inflect_stt::{TranscribeCppEngine, WorkerConfig};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

/// The `fake_stt_worker` example from this build, in `examples/` beside the `deps/` folder that
/// holds this test. `cargo test -p inflect-stt` builds it. A targeted `cargo test --test
/// proxy_failures` does not, and would find a missing or older binary, so the fake must start and
/// report the hash of the source this test was built with.
fn fake_worker_bin() -> PathBuf {
    static CHECKED: OnceLock<PathBuf> = OnceLock::new();
    CHECKED
        .get_or_init(|| {
            let bin_name = format!("fake_stt_worker{}", std::env::consts::EXE_SUFFIX);
            let exe = std::env::current_exe().expect("test executable path");
            let path = exe
                .parent()
                .and_then(Path::parent)
                .expect("target profile folder")
                .join("examples")
                .join(&bin_name);
            let rebuild = concat!(
                "build it with `cargo build -p inflect-stt --example fake_stt_worker`, ",
                "or run `cargo test -p inflect-stt`"
            );
            assert!(path.is_file(), "{} is missing; {rebuild}", path.display());
            let out = Command::new(&path)
                .arg("--self-check")
                .output()
                .unwrap_or_else(|err| panic!("{} did not start: {err}", path.display()));
            let expected = format!(
                "ready {:016x}",
                source_hash(include_bytes!("../examples/fake_stt_worker.rs"))
            );
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && said.trim() == expected,
                "{} did not start as expected: {}, stdout {:?}, stderr {:?}. A binary built from \
                 other source reports another hash; {rebuild}",
                path.display(),
                out.status,
                said.trim(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
            path
        })
        .clone()
}

/// FNV-1a, as the fake computes it.
fn source_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "inflect-stt-test-{label}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn config_for(worker: &Path, mode: &str) -> WorkerConfig {
    WorkerConfig {
        worker_path: Some(worker.to_path_buf()),
        worker_args: vec![mode.to_owned()],
        load_timeout: Duration::from_secs(2),
        request_timeout: Duration::from_millis(400),
        warm_up_timeout: Duration::from_secs(2),
        shutdown_grace: Duration::from_millis(300),
        interrupt_grace: Duration::from_secs(20),
        max_frame_bytes: 64 * 1024,
        inherit_stderr: false,
    }
}

#[cfg(unix)]
fn process_exists(pid: u32) -> bool {
    // SAFETY: `kill(pid, 0)` only checks existence/permission without delivering a signal.
    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if rc == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(windows)]
fn process_exists(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, GetLastError, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
    };

    // SAFETY: Queries process existence for `pid`; handle is closed before returning.
    let handle = unsafe { OpenProcess(SYNCHRONIZATION_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        // SAFETY: Reads calling thread's last Win32 error immediately after `OpenProcess`.
        return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
    }
    // SAFETY: `handle` is valid and owned locally; zero timeout checks liveness without blocking.
    let state = unsafe { WaitForSingleObject(handle, 0) };
    // SAFETY: `handle` is uniquely owned here and closed once.
    unsafe {
        CloseHandle(handle);
    }
    state == WAIT_TIMEOUT
}

/// Options for a stream that shows live words.
fn previews() -> SttOptions {
    SttOptions {
        live_preview: true,
        ..SttOptions::default()
    }
}

#[test]
fn partial_frame_from_helper_fails_load_and_stream() {
    let worker = fake_worker_bin();

    let mut engine =
        TranscribeCppEngine::with_worker_config(config_for(&worker, "partial_on_load"));
    let err = engine
        .load(Path::new("/tmp/fake.gguf"))
        .expect_err("partial frame on load must fail");
    assert!(matches!(err, InflectError::Stt(_)), "got {err:?}");
    assert!(!engine.is_loaded());

    let mut engine2 =
        TranscribeCppEngine::with_worker_config(config_for(&worker, "partial_on_feed"));
    engine2.load(Path::new("/tmp/fake.gguf")).expect("load ok");
    let mut stream = engine2.start_stream(&SttOptions::default()).expect("begin");
    let err = stream
        .feed(&[0.1; 160])
        .expect_err("partial frame on feed must fail");
    assert!(matches!(err, InflectError::Stt(_)), "got {err:?}");
    assert!(!engine2.is_loaded());
}

#[test]
fn oversized_frame_from_helper_is_rejected_without_allocating() {
    let worker = fake_worker_bin();

    let mut engine =
        TranscribeCppEngine::with_worker_config(config_for(&worker, "oversized_on_load"));
    let err = engine
        .load(Path::new("/tmp/fake.gguf"))
        .expect_err("oversized frame on load must fail");
    assert!(matches!(err, InflectError::Stt(_)), "got {err:?}");
    assert!(!engine.is_loaded());

    let mut engine2 =
        TranscribeCppEngine::with_worker_config(config_for(&worker, "oversized_on_feed"));
    engine2.load(Path::new("/tmp/fake.gguf")).expect("load ok");
    let mut stream = engine2.start_stream(&SttOptions::default()).expect("begin");
    let err = stream
        .feed(&[0.2; 160])
        .expect_err("oversized frame on feed must fail");
    assert!(matches!(err, InflectError::Stt(_)), "got {err:?}");
    assert!(!engine2.is_loaded());
}

#[test]
fn helper_dying_mid_dictation_errors_and_next_load_starts_fresh_worker() {
    let worker = fake_worker_bin();

    let mut engine =
        TranscribeCppEngine::with_worker_config(config_for(&worker, "die_mid_dictation"));
    engine.load(Path::new("/tmp/fake.gguf")).expect("load");
    let first_pid = engine.worker_pid().expect("worker pid");

    let mut stream = engine.start_stream(&SttOptions::default()).expect("begin");
    stream.feed(&[0.1; 320]).expect("first feed ok");
    let err = stream
        .feed(&[0.2; 320])
        .expect_err("helper crash on second feed must surface error");
    assert!(matches!(err, InflectError::Stt(_)), "got {err:?}");
    assert!(!engine.is_loaded(), "dead worker must clear loaded state");

    // Reloading starts a fresh worker process with a new PID.
    engine.load(Path::new("/tmp/fake.gguf")).expect("reload");
    let second_pid = engine.worker_pid().expect("fresh worker pid");
    assert_ne!(first_pid, second_pid);

    let mut stream2 = engine
        .start_stream(&SttOptions::default())
        .expect("begin 2");
    stream2.feed(&[0.3; 400]).expect("single feed succeeds");
    let transcript = stream2.finish().expect("finish succeeds on fresh worker");
    assert_eq!(transcript.text, "stream=400");

    engine.unload();
    assert!(!process_exists(second_pid));
}

#[test]
fn unload_during_stream_stops_worker_and_fails_subsequent_stream_calls() {
    let worker = fake_worker_bin();

    let mut engine = TranscribeCppEngine::with_worker_config(config_for(&worker, "happy"));
    engine.load(Path::new("/tmp/fake.gguf")).expect("load");
    let pid = engine.worker_pid().expect("pid");

    let mut stream = engine.start_stream(&previews()).expect("begin");
    stream.feed(&[0.1; 320]).expect("feed before unload");
    assert_eq!(stream.live().shown.as_deref(), Some("live:320"));

    engine.unload();
    assert!(!engine.is_loaded());
    assert!(engine.worker_pid().is_none());
    assert!(!process_exists(pid), "worker must exit after unload");

    assert!(matches!(
        stream.feed(&[0.1; 320]),
        Err(InflectError::Stt(_))
    ));
    assert!(matches!(stream.finish(), Err(InflectError::Stt(_))));
}

#[test]
fn helper_that_never_answers_times_out_and_is_killed() {
    let worker = fake_worker_bin();

    // Hang during load.
    let mut cfg = config_for(&worker, "hang_on_load");
    cfg.load_timeout = Duration::from_millis(300);
    let mut engine = TranscribeCppEngine::with_worker_config(cfg);
    let t0 = Instant::now();
    let err = engine
        .load(Path::new("/tmp/fake.gguf"))
        .expect_err("hung load must time out");
    assert!(matches!(err, InflectError::Stt(_)), "got {err:?}");
    assert!(
        t0.elapsed() < Duration::from_secs(3),
        "timeout took too long: {:?}",
        t0.elapsed()
    );
    assert!(!engine.is_loaded());

    // Hang during stream finish.
    let mut engine2 =
        TranscribeCppEngine::with_worker_config(config_for(&worker, "hang_on_finish"));
    engine2.load(Path::new("/tmp/fake.gguf")).expect("load ok");
    let pid = engine2.worker_pid().expect("pid");
    let mut stream = engine2.start_stream(&SttOptions::default()).expect("begin");
    stream.feed(&[0.1; 160]).expect("feed ok");
    let t1 = Instant::now();
    let err = stream.finish().expect_err("hung finish must time out");
    assert!(matches!(err, InflectError::Stt(_)), "got {err:?}");
    assert!(
        t1.elapsed() < Duration::from_secs(3),
        "finish timeout took too long: {:?}",
        t1.elapsed()
    );
    assert!(!engine2.is_loaded());
    assert!(
        !process_exists(pid),
        "timed-out worker pid {pid} must be killed and reaped"
    );
}

/// A helper that closes its output but stays alive fails the request as an unexpected exit.
/// How long the proxy waits for the exit status is checked in `proxy.rs`, without a clock.
#[cfg(not(windows))]
#[test]
fn helper_that_closes_its_output_but_stays_alive_fails_the_request() {
    let worker = fake_worker_bin();
    let mut engine =
        TranscribeCppEngine::with_worker_config(config_for(&worker, "close_stdout_on_transcribe"));
    engine.load(Path::new("/tmp/fake.gguf")).expect("load");
    let res = engine.transcribe(&[0.1; 160], &SttOptions::default());
    assert!(
        matches!(res, Err(InflectError::Stt(ref msg)) if msg.contains("exited unexpectedly")),
        "a helper that closed its output must fail the request, got {res:?}"
    );
    engine.unload();
}

#[test]
fn proxy_happy_path_transcribe_stream_warm_up_and_clean_exit() {
    let dir = TempDir::new("happy");
    let worker = fake_worker_bin();
    let marker = dir.path.join("exit.marker");

    let mut cfg = config_for(&worker, "happy");
    cfg.worker_args.push(marker.to_string_lossy().into_owned());

    let mut engine = TranscribeCppEngine::with_worker_config(cfg);
    engine
        .warm_up(Path::new("/tmp/fake.gguf"))
        .expect("warm_up succeeds");
    assert!(
        !engine.is_loaded(),
        "warm_up must leave engine unloaded with no live helper"
    );

    engine.load(Path::new("/tmp/fake.gguf")).expect("load");
    let pid = engine.worker_pid().expect("worker pid");
    assert!(engine.is_loaded());
    assert!(engine.capabilities().vocabulary_hints);
    assert!(engine.capabilities().word_timings);
    assert!(engine.capabilities().streaming);

    // Offline transcribe with > 1 chunk (10_000 samples > 4096 chunk size).
    let tx = engine
        .transcribe(&vec![0.1; 10_000], &SttOptions::default())
        .expect("transcribe");
    assert_eq!(tx.text, "samples=10000");

    // A stream that does not ask for previews gets none.
    let mut quiet = engine.start_stream(&SttOptions::default()).expect("begin");
    quiet.feed(&[0.1; 1600]).expect("feed");
    assert_eq!(quiet.live(), inflect_core::LiveText::default());
    assert_eq!(quiet.finish().expect("finish").text, "stream=1600");

    // Streaming dictation: live text the helper pushes between a request and its reply is
    // shown, and every reply still answers its own request.
    let mut stream = engine.start_stream(&previews()).expect("begin");
    assert_eq!(stream.live().shown, None);
    stream.feed(&[0.1; 1600]).expect("feed 1");
    assert_eq!(stream.live().shown.as_deref(), Some("live:1600"));
    stream.feed(&[0.2; 1600]).expect("feed 2");
    assert_eq!(stream.live().shown.as_deref(), Some("live:3200"));
    let final_tx = stream.finish().expect("finish");
    assert_eq!(final_tx.text, "stream=3200");

    // Live text belongs to its stream. The next dictation starts with none.
    let next = engine.start_stream(&previews()).expect("begin again");
    assert_eq!(next.live(), inflect_core::LiveText::default());
    drop(next);

    // Unload stops worker cleanly and leaves no process behind.
    engine.unload();
    assert!(!engine.is_loaded());
    assert!(!process_exists(pid));
    assert!(marker.is_file(), "worker should have exited cleanly");
}

#[test]
fn whisper_declines_the_stream_and_keeps_its_helper_for_the_one_shot_path() {
    let dir = TempDir::new("whisper");
    let worker = fake_worker_bin();
    let marker = dir.path.join("stream.marker");

    let mut cfg = config_for(&worker, "whisper");
    cfg.worker_args.push(marker.to_string_lossy().into_owned());

    let mut engine = TranscribeCppEngine::with_worker_config(cfg);
    engine.load(Path::new("/tmp/fake.gguf")).expect("load");
    let pid = engine.worker_pid().expect("worker pid");

    let declined = engine.start_stream(&SttOptions::default());
    assert!(
        matches!(declined, Err(InflectError::NotImplemented(_))),
        "a Whisper model must decline the stream"
    );
    assert!(
        !marker.exists(),
        "the helper must not be asked for a stream it would refuse"
    );
    assert_eq!(
        engine.worker_pid(),
        Some(pid),
        "declining a stream must not restart the helper, which would reload the model"
    );

    let tx = engine
        .transcribe(&vec![0.1; 10_000], &SttOptions::default())
        .expect("the whole recording goes through the one-shot path");
    assert_eq!(tx.text, "samples=10000");
    engine.unload();
}

/// The speaker model reaches a helper before its speech model, and one that runs at once. No
/// answer comes, so the answers to what is asked next stay in step.
#[test]
fn the_helper_is_told_which_speaker_model_to_use() {
    let dir = TempDir::new("own-voice");
    let marker = dir.path.join("own-voice.marker");
    let mut cfg = config_for(&fake_worker_bin(), "own_voice");
    cfg.worker_args.push(marker.to_string_lossy().into_owned());
    let mut engine = TranscribeCppEngine::with_worker_config(cfg);
    let told = || fs::read_to_string(&marker).unwrap_or_default();

    engine.set_own_voice(Some(Path::new("/a.gguf")));
    assert!(engine.worker_pid().is_none(), "no helper starts for it");
    engine.load(Path::new("/speech.gguf")).unwrap();
    engine.set_own_voice(Some(Path::new("/a.gguf")));
    engine.set_own_voice(None);
    let heard = engine.transcribe(&[0.1; 800], &SttOptions::default());
    assert_eq!(heard.unwrap().text, "samples=800");
    assert_eq!(told(), "\"/a.gguf\"\nnull\n");

    // A new helper is told nothing while the setting is off.
    engine.unload();
    engine.load(Path::new("/speech.gguf")).unwrap();
    engine
        .transcribe(&[0.1; 8], &SttOptions::default())
        .unwrap();
    assert!(!told().contains("null\nnull"), "{}", told());
}

/// How the user sounds outlives the helper, which goes whenever its memory is wanted, and is
/// forgotten when the setting is turned off.
#[test]
fn the_next_helper_is_told_how_the_user_sounds() {
    let dir = TempDir::new("known-voice");
    let marker = dir.path.join("known-voice.marker");
    let mut cfg = config_for(&fake_worker_bin(), "own_voice");
    cfg.worker_args.push(marker.to_string_lossy().into_owned());
    let mut engine = TranscribeCppEngine::with_worker_config(cfg);
    let mut told_after = |change: &dyn Fn(&mut TranscribeCppEngine)| {
        engine.load(Path::new("/speech.gguf")).unwrap();
        let mut stream = engine.start_stream(&SttOptions::default()).unwrap();
        stream.feed(&[0.1; 8]).unwrap();
        stream.finish().unwrap();
        change(&mut engine);
        // The answer to a later request says that the helper read what came before it.
        engine
            .transcribe(&[0.1; 8], &SttOptions::default())
            .unwrap();
        engine.unload();
        let _ = fs::remove_file(&marker);
        engine.load(Path::new("/speech.gguf")).unwrap();
        engine
            .transcribe(&[0.1; 8], &SttOptions::default())
            .unwrap();
        fs::read_to_string(&marker).unwrap_or_default()
    };
    let on = |engine: &mut TranscribeCppEngine| engine.set_own_voice(Some(Path::new("/a.gguf")));
    assert_eq!(
        told_after(&on),
        "\"/a.gguf\"\nvoice [0, 0, 0, 63, 0, 0, 0, 191]\n"
    );
    let off_and_on = |engine: &mut TranscribeCppEngine| {
        engine
            .transcribe(&[0.1; 8], &SttOptions::default())
            .unwrap();
        engine.set_own_voice(None);
        on(engine);
    };
    assert_eq!(told_after(&off_and_on), "\"/a.gguf\"\n");
}

#[test]
fn dropping_unfinished_stream_aborts_and_keeps_worker_reusable() {
    let worker = fake_worker_bin();

    let mut engine = TranscribeCppEngine::with_worker_config(config_for(&worker, "happy"));
    engine.load(Path::new("/tmp/fake.gguf")).expect("load");
    let pid = engine.worker_pid().expect("pid");

    {
        let mut abandoned = engine
            .start_stream(&SttOptions::default())
            .expect("begin 1");
        abandoned.feed(&[0.25; 640]).expect("feed 1");
        // Dropped without finish().
    }

    assert_eq!(
        engine.worker_pid(),
        Some(pid),
        "aborting a stream should keep the warm worker alive"
    );

    let mut next = engine
        .start_stream(&SttOptions::default())
        .expect("begin 2");
    next.feed(&[0.5; 480]).expect("feed 2");
    let tx = next.finish().expect("finish 2");
    assert_eq!(tx.text, "stream=480");
    engine.unload();
    assert!(!process_exists(pid));
}

#[test]
fn missing_explicit_worker_path_returns_stt_error() {
    let cfg = WorkerConfig {
        worker_path: Some(PathBuf::from("/nonexistent/inflect-stt-worker-missing")),
        ..WorkerConfig::default()
    };
    let mut engine = TranscribeCppEngine::with_worker_config(cfg);
    let err = engine
        .load(Path::new("/tmp/fake.gguf"))
        .expect_err("missing worker binary must fail");
    assert!(matches!(err, InflectError::Stt(_)), "got {err:?}");
}

#[test]
fn worker_exits_when_parent_closes_stdin_without_shutdown() {
    use std::process::Stdio;

    let dir = TempDir::new("parent-eof");
    let worker = fake_worker_bin();
    let marker = dir.path.join("eof.marker");

    let mut child = Command::new(&worker)
        .args(["happy", marker.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn fake worker");

    // Simulate abrupt parent death by closing stdin without sending Shutdown.
    drop(child.stdin.take());
    let status = child.wait().expect("worker must exit on stdin EOF");
    assert!(status.success(), "expected clean EOF exit, got {status}");
    assert_eq!(
        fs::read_to_string(&marker).expect("eof marker").trim(),
        "eof-exit"
    );
}

#[test]
fn wire_protocol_rejects_second_stream_finish_for_same_stream_id() {
    use inflect_stt::framing::DEFAULT_MAX_FRAME_BYTES;
    use inflect_stt::protocol::{Request, Response, read_response, write_request};
    use std::process::Stdio;

    let worker = fake_worker_bin();

    let mut child = Command::new(&worker)
        .args(["happy"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn fake worker");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();

    write_request(
        &mut stdin,
        &Request::Load {
            model_path: "/tmp/fake.gguf".to_owned(),
        },
        DEFAULT_MAX_FRAME_BYTES,
    )
    .unwrap();
    assert!(matches!(
        read_response(&mut stdout, DEFAULT_MAX_FRAME_BYTES).unwrap(),
        Some(Response::Loaded(_))
    ));

    write_request(
        &mut stdin,
        &Request::StreamBegin {
            stream_id: 7,
            opts: SttOptions::default(),
        },
        DEFAULT_MAX_FRAME_BYTES,
    )
    .unwrap();
    assert!(matches!(
        read_response(&mut stdout, DEFAULT_MAX_FRAME_BYTES).unwrap(),
        Some(Response::StreamBegun { stream_id: 7 })
    ));

    write_request(
        &mut stdin,
        &Request::StreamFinish { stream_id: 7 },
        DEFAULT_MAX_FRAME_BYTES,
    )
    .unwrap();
    assert!(matches!(
        read_response(&mut stdout, DEFAULT_MAX_FRAME_BYTES).unwrap(),
        Some(Response::Transcript(_))
    ));

    // Second StreamFinish for the already-finished stream ID must fail cleanly.
    write_request(
        &mut stdin,
        &Request::StreamFinish { stream_id: 7 },
        DEFAULT_MAX_FRAME_BYTES,
    )
    .unwrap();
    assert!(matches!(
        read_response(&mut stdout, DEFAULT_MAX_FRAME_BYTES).unwrap(),
        Some(Response::Error(_))
    ));

    drop(stdin);
    let status = child.wait().expect("worker must exit after stdin closes");
    assert!(status.success(), "expected clean EOF exit, got {status}");
}

/// Long enough that the fake helper's "interruptible" and "deaf" modes hold the pass.
static LONG_PASS: [f32; 48_000] = [0.1; 48_000];

fn interruptible_engine(dir: &TempDir, mode: &str) -> (TranscribeCppEngine, PathBuf) {
    engine_with(dir, mode, Duration::from_secs(20))
}

fn engine_with(dir: &TempDir, mode: &str, grace: Duration) -> (TranscribeCppEngine, PathBuf) {
    let log = dir.path.join("helper.log");
    let mut cfg = config_for(&fake_worker_bin(), mode);
    cfg.worker_args.push(log.to_string_lossy().into_owned());
    // Long enough that a pass ended by its timeout cannot pass for an interrupted one.
    cfg.request_timeout = Duration::from_secs(30);
    cfg.interrupt_grace = grace;
    let mut engine = TranscribeCppEngine::with_worker_config(cfg);
    engine.load(Path::new("/tmp/fake.gguf")).expect("load");
    (engine, log)
}

fn helper_log(log: &Path) -> Vec<String> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Waits until the fake helper has written `line`. Fails after a few seconds.
fn wait_for_line(log: &Path, line: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !helper_log(log).iter().any(|l| l == line) {
        assert!(Instant::now() < deadline, "the helper never wrote {line:?}");
        thread::sleep(Duration::from_millis(2));
    }
}

type PassResult = (
    TranscribeCppEngine,
    inflect_core::Result<Option<Transcript>>,
);

/// Runs a pass on `LONG_PASS` on its own thread. The receiver gets the engine back with the
/// result.
fn start_long_pass(mut engine: TranscribeCppEngine, turn: u64) -> mpsc::Receiver<PassResult> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let heard = engine.transcribe_unless_interrupted(&LONG_PASS, &SttOptions::default(), turn);
        let _ = tx.send((engine, heard));
    });
    rx
}

#[test]
fn a_pass_interrupted_from_another_thread_ends_and_keeps_its_helper() {
    let dir = TempDir::new("interrupt-pass");
    let (engine, log) = interruptible_engine(&dir, "interruptible");
    let pid = engine.worker_pid().expect("pid");
    let interrupter = engine.interrupter().expect("the helper can be interrupted");

    let pass = start_long_pass(engine, interrupter.turn());
    wait_for_line(&log, "transcribing");
    interrupter.interrupt();
    let (mut engine, heard) = pass
        .recv_timeout(Duration::from_secs(5))
        .expect("the interrupted pass returns");
    assert!(matches!(heard, Ok(None)), "got {heard:?}");
    assert_eq!(
        engine.worker_pid(),
        Some(pid),
        "an interrupted pass keeps the helper and its model"
    );

    let next = engine
        .transcribe_unless_interrupted(&[0.1; 1_600], &SttOptions::default(), interrupter.turn())
        .expect("the next pass runs");
    assert_eq!(next.expect("heard").text, "samples=1600");
    engine.unload();
    assert!(!process_exists(pid));
}

#[test]
fn a_pass_whose_turn_already_ended_never_reaches_the_helper() {
    let dir = TempDir::new("interrupt-early");
    let (mut engine, log) = interruptible_engine(&dir, "interruptible");
    let interrupter = engine.interrupter().expect("the helper can be interrupted");

    let turn = interrupter.turn();
    interrupter.interrupt();
    let heard = engine.transcribe_unless_interrupted(&LONG_PASS, &SttOptions::default(), turn);
    assert!(matches!(heard, Ok(None)), "got {heard:?}");
    assert!(
        helper_log(&log).is_empty(),
        "the helper was sent {:?}",
        helper_log(&log)
    );
    engine.unload();
}

#[test]
fn an_interruption_while_a_stream_runs_sends_the_helper_nothing() {
    let dir = TempDir::new("interrupt-stream");
    let (mut engine, log) = interruptible_engine(&dir, "interruptible");
    let interrupter = engine.interrupter().expect("the helper can be interrupted");

    let mut stream = engine.start_stream(&SttOptions::default()).expect("begin");
    stream.feed(&[0.1; 320]).expect("feed 1");
    interrupter.interrupt();
    stream.feed(&[0.1; 320]).expect("feed 2");
    assert_eq!(stream.finish().expect("finish").text, "stream=640");
    assert!(
        !helper_log(&log).iter().any(|l| l == "interrupt"),
        "a stream was sent an interruption"
    );
    engine.unload();
}

#[test]
fn a_pass_that_finds_a_dictation_streaming_gives_way_and_leaves_the_stream_running() {
    // A key press can open its stream in the moment between a pass taking its turn and the pass
    // reaching the helper. The pass gives the recognizer back, as it would when interrupted.
    let dir = TempDir::new("interrupt-stream-first");
    let (mut engine, log) = interruptible_engine(&dir, "interruptible");
    let interrupter = engine.interrupter().expect("the helper can be interrupted");

    let turn = interrupter.turn();
    let mut stream = engine.start_stream(&SttOptions::default()).expect("begin");
    let heard = engine.transcribe_unless_interrupted(&LONG_PASS, &SttOptions::default(), turn);
    assert!(matches!(heard, Ok(None)), "got {heard:?}");

    stream.feed(&[0.1; 320]).expect("feed");
    assert_eq!(stream.finish().expect("finish").text, "stream=320");
    assert!(
        !helper_log(&log).iter().any(|l| l == "transcribing"),
        "the helper was asked for the pass: {:?}",
        helper_log(&log)
    );
    engine.unload();
}

/// A pass on cancelled audio shares the helper's output with the live text it pushes. Here the
/// helper pushes the last dictation's live text late, in the middle of the pass. The pass still
/// gets its answer, and the next dictation never shows that text.
#[test]
fn live_text_pushed_during_a_pass_never_reaches_the_next_dictation() {
    let dir = TempDir::new("live-during-pass");
    let (mut engine, log) = interruptible_engine(&dir, "interruptible");
    let interrupter = engine.interrupter().expect("the helper can be interrupted");

    let mut first = engine.start_stream(&previews()).expect("begin");
    first.feed(&[0.1; 320]).expect("feed");
    assert_eq!(first.live().shown.as_deref(), Some("live:320"));
    assert_eq!(first.finish().expect("finish").text, "stream=320");

    let heard = engine
        .transcribe_unless_interrupted(&[0.1; 1_600], &SttOptions::default(), interrupter.turn())
        .expect("the pass gets its answer");
    assert_eq!(heard.expect("heard").text, "samples=1600");
    assert!(
        helper_log(&log).iter().any(|l| l == "late live"),
        "the helper pushed no live text during the pass: {:?}",
        helper_log(&log)
    );

    let mut next = engine.start_stream(&previews()).expect("begin");
    assert_eq!(next.live(), inflect_core::LiveText::default());
    next.feed(&[0.1; 640]).expect("feed");
    assert_eq!(next.live().shown.as_deref(), Some("live:640"));
    assert_eq!(next.finish().expect("finish").text, "stream=640");
    engine.unload();
}

/// The key going down interrupts a pass on cancelled audio and opens the next dictation's
/// stream. Nothing the pass or the dictation before it left behind is shown in it: its bar
/// starts empty and then shows only its own words.
#[test]
fn an_interrupted_pass_leaves_no_live_text_for_the_next_dictation() {
    let dir = TempDir::new("live-after-interrupt");
    let (mut engine, log) = interruptible_engine(&dir, "interruptible");
    let interrupter = engine.interrupter().expect("the helper can be interrupted");

    let mut first = engine.start_stream(&previews()).expect("begin");
    first.feed(&[0.1; 3_200]).expect("feed");
    first.feed(&[0.1; 3_200]).expect("feed");
    assert_eq!(first.live().revision, 2);
    assert_eq!(first.finish().expect("finish").text, "stream=6400");

    let pass = start_long_pass(engine, interrupter.turn());
    wait_for_line(&log, "transcribing");
    interrupter.interrupt();
    let (mut engine, heard) = pass
        .recv_timeout(Duration::from_secs(5))
        .expect("the interrupted pass returns");
    assert!(matches!(heard, Ok(None)), "got {heard:?}");

    let mut next = engine.start_stream(&previews()).expect("begin");
    assert_eq!(next.live(), inflect_core::LiveText::default());
    next.feed(&[0.1; 320]).expect("feed");
    let live = next.live();
    assert_eq!(live.shown.as_deref(), Some("live:320"));
    assert_eq!(live.revision, 1);
    assert_eq!(next.finish().expect("finish").text, "stream=320");
    engine.unload();
}

/// The next dictation needs the recognizer. A helper that hangs in a pass would otherwise keep
/// it until the pass times out, half a minute later.
#[test]
fn a_helper_that_ignores_an_interruption_is_ended_and_can_be_started_again() {
    let dir = TempDir::new("interrupt-deaf");
    let (engine, log) = engine_with(&dir, "deaf", Duration::from_millis(200));
    let pid = engine.worker_pid().expect("pid");
    let interrupter = engine.interrupter().expect("the helper can be interrupted");

    let pass = start_long_pass(engine, interrupter.turn());
    wait_for_line(&log, "transcribing");
    interrupter.interrupt();
    let (mut engine, heard) = pass
        .recv_timeout(Duration::from_secs(5))
        .expect("the pass ends long before its 30 s timeout");
    assert!(heard.is_err(), "got {heard:?}");
    assert!(!process_exists(pid), "the helper {pid} is still running");
    assert!(!engine.is_loaded());
    engine
        .load(Path::new("/tmp/fake.gguf"))
        .expect("load again");
    engine.unload();
}

#[test]
fn stopping_ends_a_pass_the_helper_will_not_give_up_and_leaves_no_helper() {
    let dir = TempDir::new("interrupt-stop");
    let (engine, log) = interruptible_engine(&dir, "deaf");
    let pid = engine.worker_pid().expect("pid");
    let interrupter = engine.interrupter().expect("the helper can be interrupted");

    let pass = start_long_pass(engine, interrupter.turn());
    wait_for_line(&log, "transcribing");
    interrupter.interrupt();
    interrupter.stop();
    let (engine, heard) = pass
        .recv_timeout(Duration::from_secs(5))
        .expect("stopping ends the pass long before its 30 s timeout");
    assert!(heard.is_err(), "got {heard:?}");
    assert!(!process_exists(pid), "the helper {pid} is still running");
    assert!(!engine.is_loaded());
}
