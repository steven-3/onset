use super::*;

#[test]
fn expired_waiter_does_not_take_idle_slot() {
    let slot = WorkerSlot::new();
    let expired = Instant::now() - Duration::from_millis(1);
    let res = slot.lock_until(expired, None);
    assert!(
        matches!(res, Err(InflectError::Network(_))),
        "expired deadline must not acquire idle slot, got {:?}",
        res.err()
    );
    let state = slot.state.lock().unwrap_or_else(|e| e.into_inner());
    assert!(!state.busy, "slot must remain free after expired attempt");
}

// Failure modes covered:
// 1. STATUS_DLL_NOT_FOUND (0xC0000135 as i32) is not mapped to a missing-DLL error.
// 2. Normal exit codes or signal exits (None) are misclassified as missing DLL.
// 3. Ordinary unexpected exits change their existing error message wording.
#[test]
fn maps_windows_missing_dll_exit_code_and_preserves_other_exit_messages() {
    let dll_not_found = WINDOWS_STATUS_DLL_NOT_FOUND as i32;
    assert!(is_missing_dll_exit_code(Some(dll_not_found)));
    assert!(!is_missing_dll_exit_code(None));
    assert!(!is_missing_dll_exit_code(Some(0)));
    assert!(!is_missing_dll_exit_code(Some(1)));
    assert!(!is_missing_dll_exit_code(Some(135)));
    assert!(!is_missing_dll_exit_code(Some(-1)));

    let msg = format_worker_exit_message("before becoming ready", Some(dll_not_found));
    assert!(msg.contains("required DLL is missing"), "msg={msg}");
    assert!(msg.contains("0xC0000135"), "msg={msg}");
    assert!(msg.contains("before becoming ready"), "msg={msg}");

    assert_eq!(
        format_worker_exit_message("before becoming ready", Some(1)),
        "local llama worker exited before becoming ready"
    );
    assert_eq!(
        format_worker_exit_message("unexpectedly mid-generation", None),
        "local llama worker exited unexpectedly mid-generation"
    );
}

/// Tests that start a helper process. On Unix they use Python helpers and Unix pipes. On
/// Windows the tests that a Windows build can run stage the `fake_llm_worker` example instead,
/// under the Python helper's name; the rest are `cfg(unix)`.
mod helper_tests {
    #[cfg(unix)]
    use super::pipe::{set_nonblocking, try_write_nonblocking, write_all_until};
    use super::*;
    use std::fs;
    #[cfg(unix)]
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(unix)]
    use std::process::ChildStdin;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::thread;

    static UNIT_TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let seq = UNIT_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "inflect-llm-unit-{tag}-{}-{seq}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_fake_gguf(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let mut bytes = Vec::from(&b"GGUF"[..]);
        bytes.extend_from_slice(&[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        fs::write(&path, bytes).expect("write fake gguf");
        path
    }

    #[cfg(unix)]
    fn write_mock_worker(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, format!("#!/usr/bin/env python3\n{body}\n")).expect("write mock");
        let mut perms = fs::metadata(&path).expect("metadata").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).expect("chmod +x");
        path
    }

    /// Stages the `fake_llm_worker` example as `dir/name`. Its file name picks its behavior;
    /// see `examples/fake_llm_worker.rs`.
    #[cfg(windows)]
    fn stage_fake_worker(dir: &Path, name: &str) -> PathBuf {
        let bin_name = format!("fake_llm_worker{}", std::env::consts::EXE_SUFFIX);
        let exe = std::env::current_exe().expect("current exe");
        let deps = exe.parent().expect("test exe folder");
        let src = [
            deps.join(&bin_name),
            deps.join("../examples").join(&bin_name),
        ]
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            panic!("{bin_name} not built; run `cargo test -p inflect-llm` to build examples")
        });
        let dst = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        if fs::hard_link(&src, &dst).is_err() {
            fs::copy(&src, &dst).expect("copy fake_llm_worker");
        }
        dst
    }

    fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if pred() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        pred()
    }

    impl WorkerSlot {
        fn wait_for_waiters(&self, count: usize, timeout: Duration) -> bool {
            wait_until(timeout, || {
                self.state.lock().unwrap_or_else(|e| e.into_inner()).waiters >= count
            })
        }

        fn unload_gen(&self) -> u64 {
            self.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unload_gen
        }
    }

    fn sample_req(system_prompt: &str, user_prompt: &str, timeout: Duration) -> LlmRequest {
        LlmRequest {
            system_prompt: system_prompt.to_owned(),
            user_prompt: user_prompt.to_owned(),
            max_tokens: 32,
            temperature: 0.0,
            deadline: Instant::now() + timeout,
        }
    }

    #[cfg(unix)]
    #[test]
    fn send_request_rejects_expired_deadline_before_writing_bytes() {
        let tmp = TempDir::new("expired-send");
        let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
        let req_log = tmp.path().join("requests.log");
        let worker = write_mock_worker(
            tmp.path(),
            "logging-worker",
            &format!(
                r#"
import json, pathlib, sys
log = pathlib.Path({log:?})
print(json.dumps({{"type": "ready", "load_ms": 1}}), flush=True)
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("cmd") == "shutdown":
        break
    if msg.get("cmd") == "complete":
        with log.open("a") as f:
            f.write(line + "\n")
        print(json.dumps({{"type": "token", "text": "ok"}}), flush=True)
        print(json.dumps({{"type": "done", "infer_ms": 1, "prompt_tokens": 1, "completion_tokens": 1}}), flush=True)
"#,
                log = req_log.to_string_lossy()
            ),
        );

        let provider = LocalLlamaProvider::with_options(
            ProviderId::new("local"),
            gguf,
            LocalLlamaOptions {
                worker_binary: Some(worker),
                ..LocalLlamaOptions::default()
            },
        );
        provider
            .warm(Instant::now() + Duration::from_secs(5))
            .expect("warm worker");
        let pid1 = provider.worker_pid().expect("warm pid");

        let mut guard = provider
            .worker
            .lock_until(Instant::now() + Duration::from_secs(5), None)
            .expect("acquire slot");
        let proc = guard.worker.as_mut().expect("warm worker present");
        let expired = Instant::now() - Duration::from_millis(1);
        let wire = WorkerRequest::Complete {
            id: 1,
            system_prompt: "sys".to_owned(),
            user_prompt: "never write this".to_owned(),
            max_tokens: 8,
            temperature: 0.0,
            timeout_ms: 1,
        };
        let res = proc.stdin.write_request(&wire, expired, None);
        drop(guard);

        assert!(
            matches!(res, Err(SendError::BeforeWrite(InflectError::Network(_)))),
            "expired send_request must fail with deadline expired before writing, got {res:?}"
        );
        assert_eq!(
            provider.worker_pid(),
            Some(pid1),
            "healthy worker must survive pre-write expiry"
        );
        let resp = provider
            .complete(
                &sample_req("sys", "healthy follow-up", Duration::from_secs(5)),
                &mut |_| {},
            )
            .expect("follow-up must succeed on same worker");
        assert_eq!(resp.text, "ok");
        assert_eq!(provider.worker_pid(), Some(pid1));
        let logged = fs::read_to_string(&req_log).unwrap_or_default();
        assert!(
            !logged.contains("never write this"),
            "expired request must never reach worker stdin; logged:\n{logged}"
        );
    }

    #[test]
    fn unload_invalidates_queued_prime_and_warm() {
        let tmp = TempDir::new("unload-queued");
        let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
        let pids_log = tmp.path().join("pids.log");
        #[cfg(unix)]
        let worker = write_mock_worker(
            tmp.path(),
            "pid-logging-worker",
            &format!(
                r#"
import json, os, pathlib, sys
with pathlib.Path({pids_log:?}).open("a") as f:
    f.write(f"{{os.getpid()}}\n")
print(json.dumps({{"type": "ready", "load_ms": 1}}), flush=True)
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("cmd") == "shutdown":
        break
    if msg.get("cmd") == "complete":
        print(json.dumps({{"type": "token", "text": "tok"}}), flush=True)
        print(json.dumps({{"type": "done", "infer_ms": 1, "prompt_tokens": 1, "completion_tokens": 1}}), flush=True)
"#,
                pids_log = pids_log.to_string_lossy()
            ),
        );
        // On Windows unload ends the busy helper with TerminateProcess.
        #[cfg(windows)]
        let worker = stage_fake_worker(tmp.path(), "pid-logging-worker");

        let provider = LocalLlamaProvider::with_options(
            ProviderId::new("local"),
            gguf,
            LocalLlamaOptions {
                worker_binary: Some(worker),
                ..LocalLlamaOptions::default()
            },
        );

        let (in_token_tx, in_token_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let p1 = provider.clone();
        let req1 = thread::spawn(move || {
            p1.complete(
                &sample_req("sys-a", "hello", Duration::from_secs(10)),
                &mut |_| {
                    let _ = in_token_tx.send(());
                    let _ = release_rx.recv_timeout(Duration::from_secs(10));
                },
            )
        });
        in_token_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("request 1 must reach on_token");
        let pid1 = provider.worker_pid().expect("request 1 worker pid");

        let p_prime = provider.clone();
        let prime_handle =
            thread::spawn(move || p_prime.prime(&sample_req("sys-b", "", Duration::from_secs(10))));
        let p_warm = provider.clone();
        let warm_handle =
            thread::spawn(move || p_warm.warm(Instant::now() + Duration::from_secs(10)));

        assert!(
            provider.worker.wait_for_waiters(2, Duration::from_secs(5)),
            "both prime and warm must queue on the busy slot before unload"
        );

        let p_unload = provider.clone();
        let unload_handle = thread::spawn(move || p_unload.unload());

        assert!(
            wait_until(Duration::from_secs(5), || provider.worker.unload_gen() >= 1),
            "unload must bump unload_gen before releasing request 1"
        );
        let _ = release_tx.send(());

        unload_handle.join().expect("unload join");
        let _ = req1.join().expect("req1 join");
        let prime_res = prime_handle.join().expect("prime join");
        let warm_res = warm_handle.join().expect("warm join");

        assert!(
            prime_res.is_err(),
            "queued prime must fail after unload, got {prime_res:?}"
        );
        assert!(
            warm_res.is_err(),
            "queued warm must fail after unload, got {warm_res:?}"
        );
        assert!(
            !provider.is_loaded(),
            "provider must stay unloaded after queued work is invalidated"
        );
        assert_eq!(provider.worker_pid(), None);
        let spawned: Vec<u32> = fs::read_to_string(&pids_log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.trim().parse().ok())
            .collect();
        assert_eq!(
            spawned,
            vec![pid1],
            "unload must not allow queued prime or warm to spawn a second worker"
        );
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_prime_skips_when_running_request_caches_instructions() {
        let tmp = TempDir::new("concurrent-prime");
        let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
        let req_log = tmp.path().join("requests.log");
        let worker = write_mock_worker(
            tmp.path(),
            "count-requests-worker",
            &format!(
                r#"
import json, pathlib, sys
log = pathlib.Path({log:?})
print(json.dumps({{"type": "ready", "load_ms": 1}}), flush=True)
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("cmd") == "shutdown":
        break
    if msg.get("cmd") == "complete":
        with log.open("a") as f:
            f.write(json.dumps({{"max_tokens": msg["max_tokens"], "system_prompt": msg["system_prompt"]}}) + "\n")
        print(json.dumps({{"type": "token", "text": "Polished."}}), flush=True)
        print(json.dumps({{"type": "done", "infer_ms": 1, "prompt_tokens": 5, "completion_tokens": 1}}), flush=True)
"#,
                log = req_log.to_string_lossy()
            ),
        );

        let provider = LocalLlamaProvider::with_options(
            ProviderId::new("local"),
            gguf,
            LocalLlamaOptions {
                worker_binary: Some(worker),
                ..LocalLlamaOptions::default()
            },
        );

        let (in_token_tx, in_token_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let p1 = provider.clone();
        let req1 = thread::spawn(move || {
            p1.complete(
                &sample_req(
                    "Shared instructions.",
                    "hello world",
                    Duration::from_secs(10),
                ),
                &mut |_| {
                    let _ = in_token_tx.send(());
                    let _ = release_rx.recv_timeout(Duration::from_secs(10));
                },
            )
        });
        in_token_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("request 1 must reach on_token");
        let pid1 = provider.worker_pid().expect("worker pid");

        let p_prime = provider.clone();
        let prime_handle = thread::spawn(move || {
            p_prime.prime(&sample_req(
                "Shared instructions.",
                "",
                Duration::from_secs(10),
            ))
        });

        assert!(
            provider.worker.wait_for_waiters(1, Duration::from_secs(5)),
            "prime must wait behind the running completion"
        );
        let _ = release_tx.send(());

        let req1_res = req1.join().expect("req1 join");
        let prime_res = prime_handle.join().expect("prime join");
        assert!(req1_res.is_ok(), "running request failed: {req1_res:?}");
        assert!(prime_res.is_ok(), "prime failed: {prime_res:?}");
        assert_eq!(provider.worker_pid(), Some(pid1));

        let logged: Vec<String> = fs::read_to_string(&req_log)
            .unwrap_or_default()
            .lines()
            .map(ToOwned::to_owned)
            .collect();
        assert_eq!(
            logged.len(),
            1,
            "concurrent prime must skip when running request already cached the same instructions; helper saw:\n{}",
            logged.join("\n")
        );
    }

    #[test]
    fn cancel_arriving_right_after_request_write_cancels_before_first_read() {
        let tmp = TempDir::new("cancel-right-after-write");
        let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
        let req_received = tmp.path().join("req_received");
        let ran_to_end = tmp.path().join("ran_to_end");
        #[cfg(unix)]
        let worker = write_mock_worker(
            tmp.path(),
            "post-write-cancel-worker",
            &format!(
                r#"
import json, os, pathlib, queue, sys, threading, time

req_received = pathlib.Path({req_received:?})
ran_to_end = pathlib.Path({ran_to_end:?})
cancelled_up_to = 0
cancel_lock = threading.Lock()
cmds = queue.Queue()

def reader():
    global cancelled_up_to
    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        msg = json.loads(line)
        if msg.get("cmd") == "cancel":
            with cancel_lock:
                cancelled_up_to = max(cancelled_up_to, int(msg["id"]))
        else:
            cmds.put(msg)
    cmds.put(None)

threading.Thread(target=reader, daemon=True).start()
print(json.dumps({{"type": "ready", "load_ms": 1}}), flush=True)

while True:
    msg = cmds.get()
    if msg is None or msg.get("cmd") == "shutdown":
        break
    if msg.get("cmd") == "complete":
        req_id = int(msg["id"])
        tmp_path = req_received.with_suffix(".tmp")
        tmp_path.write_text("1")
        os.replace(tmp_path, req_received)
        deadline = time.monotonic() + 5.0
        while time.monotonic() < deadline:
            with cancel_lock:
                if cancelled_up_to >= req_id:
                    print(json.dumps({{"type": "cancelled"}}), flush=True)
                    break
            time.sleep(0.005)
        else:
            ran_to_end.write_text("1")
            print(json.dumps({{"type": "token", "text": "late"}}), flush=True)
            print(json.dumps({{"type": "done", "infer_ms": 5000, "prompt_tokens": 1, "completion_tokens": 1}}), flush=True)
"#,
                req_received = req_received.to_string_lossy(),
                ran_to_end = ran_to_end.to_string_lossy(),
            ),
        );
        #[cfg(windows)]
        let worker = stage_fake_worker(tmp.path(), "post-write-cancel-worker");

        let provider = LocalLlamaProvider::with_options(
            ProviderId::new("local"),
            gguf,
            LocalLlamaOptions {
                worker_binary: Some(worker),
                ..LocalLlamaOptions::default()
            },
        );
        provider
            .warm(Instant::now() + Duration::from_secs(5))
            .expect("warm worker");
        let pid1 = provider.worker_pid().expect("pid1");

        // Cancel arrives right after Complete is written, before any token is emitted.
        let cancel = LlmCancel::new();
        let p1 = provider.clone();
        let c1 = cancel.clone();
        let req_thread = thread::spawn(move || {
            p1.complete_cancellable(
                &sample_req("sys", "draft", Duration::from_secs(6)),
                &c1,
                &mut |_| {},
            )
        });

        assert!(
            wait_until(Duration::from_secs(5), || req_received.exists()),
            "worker must receive Complete before cancel is set"
        );
        cancel.cancel();

        let res = req_thread.join().expect("req thread");
        assert!(
            matches!(res, Err(InflectError::Llm(ref msg)) if msg.contains("cancelled")),
            "post-write cancel must cancel request without emitting tokens, got {res:?}"
        );
        assert!(
            !ran_to_end.exists(),
            "cancelled request must not run to completion"
        );
        assert_eq!(provider.worker_pid(), Some(pid1));
    }

    #[cfg(unix)]
    #[test]
    fn try_write_nonblocking_retries_after_full_pipe_drains() {
        use std::os::fd::{FromRawFd, OwnedFd};

        let mut fds = [0 as libc::c_int; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0, "pipe failed");
        let mut read_end = File::from(unsafe { OwnedFd::from_raw_fd(fds[0]) });
        let write_end = unsafe { OwnedFd::from_raw_fd(fds[1]) };
        let mut stdin = ChildStdin::from(write_end);
        set_nonblocking(&stdin).expect("set_nonblocking");

        let filler = [b'x'; 4096];
        let mut filled = 0usize;
        loop {
            match stdin.write(&filler) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => panic!("fill pipe failed: {err}"),
            }
        }

        let cancel_line = b"{\"cmd\":\"cancel\",\"id\":7}\n";
        assert!(
            matches!(
                try_write_nonblocking(&mut stdin, cancel_line),
                CancelWrite::WouldBlock
            ),
            "full pipe must return WouldBlock with zero bytes written"
        );

        // Drain the filler from the read end so the next non-blocking cancel write succeeds.
        let mut drained = vec![0u8; filled];
        read_end.read_exact(&mut drained).expect("drain filler");

        assert!(
            matches!(
                try_write_nonblocking(&mut stdin, cancel_line),
                CancelWrite::Sent
            ),
            "retried cancel write must succeed once pipe drains"
        );

        let mut got = vec![0u8; cancel_line.len()];
        read_end.read_exact(&mut got).expect("read cancel line");
        assert_eq!(got, cancel_line);
    }

    #[test]
    fn cancel_in_flight_does_not_block_behind_held_stdin_pipe() {
        let tmp = TempDir::new("cancel-no-block");
        let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
        let req_active = tmp.path().join("req_active");
        let release_req = tmp.path().join("release_req");
        #[cfg(unix)]
        let worker = write_mock_worker(
            tmp.path(),
            "gated-active-worker",
            &format!(
                r#"
import json, os, pathlib, queue, sys, threading, time

req_active = pathlib.Path({req_active:?})
release_req = pathlib.Path({release_req:?})
cancelled_up_to = 0
cancel_lock = threading.Lock()
cmds = queue.Queue()

def reader():
    global cancelled_up_to
    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        msg = json.loads(line)
        if msg.get("cmd") == "cancel":
            with cancel_lock:
                cancelled_up_to = max(cancelled_up_to, int(msg["id"]))
        else:
            cmds.put(msg)
    cmds.put(None)

threading.Thread(target=reader, daemon=True).start()
print(json.dumps({{"type": "ready", "load_ms": 1}}), flush=True)

while True:
    msg = cmds.get()
    if msg is None or msg.get("cmd") == "shutdown":
        break
    if msg.get("cmd") == "complete":
        req_id = int(msg["id"])
        tmp_path = req_active.with_suffix(".tmp")
        tmp_path.write_text("1")
        os.replace(tmp_path, req_active)
        deadline = time.monotonic() + 10.0
        while time.monotonic() < deadline:
            with cancel_lock:
                if cancelled_up_to >= req_id:
                    print(json.dumps({{"type": "cancelled"}}), flush=True)
                    break
            if release_req.exists():
                print(json.dumps({{"type": "token", "text": "done"}}), flush=True)
                print(json.dumps({{"type": "done", "infer_ms": 1, "prompt_tokens": 1, "completion_tokens": 1}}), flush=True)
                break
            time.sleep(0.005)
"#,
                req_active = req_active.to_string_lossy(),
                release_req = release_req.to_string_lossy(),
            ),
        );
        #[cfg(windows)]
        let worker = stage_fake_worker(tmp.path(), "gated-active-worker");

        let provider = LocalLlamaProvider::with_options(
            ProviderId::new("local"),
            gguf,
            LocalLlamaOptions {
                worker_binary: Some(worker),
                ..LocalLlamaOptions::default()
            },
        );
        provider
            .warm(Instant::now() + Duration::from_secs(5))
            .expect("warm worker");

        let cancel = LlmCancel::new();
        let p1 = provider.clone();
        let c1 = cancel.clone();
        let req_thread = thread::spawn(move || {
            p1.complete_cancellable(
                &sample_req("sys", "draft", Duration::from_secs(10)),
                &c1,
                &mut |_| {},
            )
        });

        assert!(
            wait_until(Duration::from_secs(5), || req_active.exists()),
            "request must be active in worker"
        );

        // Simulate another writer holding the stdin pipe mutex while blocked on I/O.
        let stdin = provider
            .worker
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .live_stdin
            .clone()
            .expect("live_stdin must exist while request is active");
        let pipe_guard = stdin.pipe.lock().unwrap_or_else(|e| e.into_inner());

        cancel.cancel();
        let p_cancel = provider.clone();
        let (tx, rx) = mpsc::channel();
        let cancel_thread = thread::spawn(move || {
            p_cancel.cancel_in_flight();
            let _ = tx.send(());
        });

        // Barrier: cancel_in_flight must return while pipe_guard is still held.
        let returned_while_blocked = rx.recv_timeout(Duration::from_millis(500)).is_ok();
        drop(pipe_guard);
        let _ = fs::write(&release_req, "1");
        cancel_thread.join().expect("cancel thread");
        let _ = req_thread.join().expect("req thread");

        assert!(
            returned_while_blocked,
            "cancel_in_flight must not block waiting for the helper stdin pipe lock"
        );
    }

    /// A pipe whose buffer is full, so the next write takes zero bytes. Keep the read end alive.
    #[cfg(unix)]
    fn full_nonblocking_pipe() -> (std::os::fd::OwnedFd, ChildStdin) {
        use std::os::fd::{FromRawFd, OwnedFd};

        let mut fds = [0 as libc::c_int; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0, "pipe failed");
        let read_end = unsafe { OwnedFd::from_raw_fd(fds[0]) };
        let write_end = unsafe { OwnedFd::from_raw_fd(fds[1]) };
        let mut stdin = ChildStdin::from(write_end);
        set_nonblocking(&stdin).expect("set_nonblocking on pipe write end");

        let filler = [b'x'; 4096];
        loop {
            match stdin.write(&filler) {
                Ok(0) => break,
                Ok(_) => continue,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => panic!("unexpected error filling pipe: {err}"),
            }
        }
        (read_end, stdin)
    }

    #[cfg(unix)]
    const REQUEST_LINE: &[u8] = b"{\"cmd\":\"complete\"}\n";

    #[cfg(unix)]
    #[test]
    fn zero_byte_write_timeout_returns_before_write() {
        let (_read_end, mut stdin) = full_nonblocking_pipe();

        let res = write_all_until(
            &mut stdin,
            REQUEST_LINE,
            Instant::now() + Duration::from_millis(30),
            None,
        );
        assert!(
            matches!(res, Err(SendError::BeforeWrite(InflectError::Network(_)))),
            "zero-byte write timeout must return BeforeWrite(Network) so healthy helper is kept, got {res:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn blocked_write_of_cancelled_request_returns_before_write() {
        let (_read_end, mut stdin) = full_nonblocking_pipe();
        let cancel = LlmCancel::new();
        cancel.cancel();

        let started = Instant::now();
        let res = write_all_until(
            &mut stdin,
            REQUEST_LINE,
            started + Duration::from_secs(30),
            Some(&cancel),
        );
        assert!(
            matches!(res, Err(SendError::BeforeWrite(InflectError::Llm(_)))),
            "a cancelled request that wrote nothing must keep the helper, got {res:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "cancelled write must not wait for the request deadline"
        );
    }

    #[cfg(unix)]
    #[test]
    fn blocked_write_notices_cancel_set_while_it_waits() {
        let (_read_end, mut stdin) = full_nonblocking_pipe();
        let cancel = LlmCancel::new();

        let canceller = {
            let cancel = cancel.clone();
            // The delay only makes it likely the writer is already parked. The result is the
            // same if the cancel lands first.
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(50));
                cancel.cancel();
            })
        };

        let started = Instant::now();
        let res = write_all_until(
            &mut stdin,
            REQUEST_LINE,
            started + Duration::from_secs(30),
            Some(&cancel),
        );
        canceller.join().unwrap();
        assert!(
            matches!(res, Err(SendError::BeforeWrite(InflectError::Llm(_)))),
            "a cancel set during a blocked write must end it, got {res:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "cancelled write must not wait for the request deadline"
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_that_unblocks_after_cancel_does_not_send_the_request() {
        use std::io::Read;

        let (read_end, mut stdin) = full_nonblocking_pipe();
        let cancel = LlmCancel::new();

        // The cancel is set before the pipe drains, so whenever the writer next gets room the
        // request is already cancelled.
        let drainer = {
            let cancel = cancel.clone();
            thread::spawn(move || {
                cancel.cancel();
                let mut reader = fs::File::from(read_end);
                let mut buf = vec![0u8; 1 << 20];
                let drained = reader.read(&mut buf).expect("drain pipe");
                assert!(drained >= REQUEST_LINE.len(), "pipe must have room again");
                reader
            })
        };

        let res = write_all_until(
            &mut stdin,
            REQUEST_LINE,
            Instant::now() + Duration::from_secs(30),
            Some(&cancel),
        );
        let _reader = drainer.join().unwrap();
        assert!(
            matches!(res, Err(SendError::BeforeWrite(InflectError::Llm(_)))),
            "a cancelled request must not be written once the pipe has room, got {res:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn blocked_write_without_cancel_handle_waits_for_the_deadline() {
        let (_read_end, mut stdin) = full_nonblocking_pipe();

        let started = Instant::now();
        let res = write_all_until(
            &mut stdin,
            REQUEST_LINE,
            started + Duration::from_millis(60),
            None,
        );
        assert!(
            matches!(res, Err(SendError::BeforeWrite(InflectError::Network(_)))),
            "plain request must end with the deadline error, got {res:?}"
        );
        assert!(
            started.elapsed() >= Duration::from_millis(60),
            "plain request must wait out its deadline"
        );
    }

    #[test]
    fn queued_cancellable_request_exits_while_slot_remains_busy() {
        let tmp = TempDir::new("queued-cancel");
        let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
        #[cfg(unix)]
        let worker = write_mock_worker(
            tmp.path(),
            "simple-worker",
            r#"
import json, sys
print(json.dumps({"type": "ready", "load_ms": 1}), flush=True)
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    if msg.get("cmd") == "shutdown":
        break
    if msg.get("cmd") == "complete":
        print(json.dumps({"type": "token", "text": "ok"}), flush=True)
        print(json.dumps({"type": "done", "infer_ms": 1, "prompt_tokens": 1, "completion_tokens": 1}), flush=True)
"#,
        );
        #[cfg(windows)]
        let worker = stage_fake_worker(tmp.path(), "simple-worker");

        let provider = LocalLlamaProvider::with_options(
            ProviderId::new("local"),
            gguf,
            LocalLlamaOptions {
                worker_binary: Some(worker),
                ..LocalLlamaOptions::default()
            },
        );
        provider
            .warm(Instant::now() + Duration::from_secs(5))
            .expect("warm worker");
        let pid1 = provider.worker_pid().expect("pid1");

        let (in_token_tx, in_token_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let p1 = provider.clone();
        let holder = thread::spawn(move || {
            p1.complete(
                &sample_req("sys", "holder", Duration::from_secs(10)),
                &mut |_| {
                    let _ = in_token_tx.send(());
                    let _ = release_rx.recv_timeout(Duration::from_secs(10));
                },
            )
        });
        in_token_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("holder must own the slot");

        let cancel = LlmCancel::new();
        let p2 = provider.clone();
        let c2 = cancel.clone();
        let (done_tx, done_rx) = mpsc::channel();
        let queued = thread::spawn(move || {
            let res = p2.complete_cancellable(
                &sample_req("sys", "queued", Duration::from_secs(10)),
                &c2,
                &mut |_| {},
            );
            let _ = done_tx.send(res);
        });

        assert!(
            provider.worker.wait_for_waiters(1, Duration::from_secs(5)),
            "cancellable request must actually be parked in lock_until before cancelling"
        );
        cancel.cancel();
        provider.cancel_in_flight();

        // Must exit before holder releases the slot.
        let queued_res = match done_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(res) => res,
            Err(_) => {
                let _ = release_tx.send(());
                let _ = queued.join();
                let _ = holder.join();
                panic!("queued cancellable request stayed blocked until slot released");
            }
        };
        let _ = release_tx.send(());
        queued.join().expect("queued thread");
        assert!(holder.join().expect("holder thread").is_ok());
        assert!(
            matches!(queued_res, Err(InflectError::Llm(ref msg)) if msg.contains("cancelled")),
            "queued cancellable request must fail with cancelled error, got {queued_res:?}"
        );
        assert_eq!(provider.worker_pid(), Some(pid1));
    }

    #[cfg(windows)]
    fn warm_provider(tmp: &TempDir, mode: &str) -> LocalLlamaProvider {
        let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
        let worker = stage_fake_worker(tmp.path(), mode);
        let provider = LocalLlamaProvider::with_options(
            ProviderId::new("local"),
            gguf,
            LocalLlamaOptions {
                worker_binary: Some(worker),
                ..LocalLlamaOptions::default()
            },
        );
        provider
            .warm(Instant::now() + Duration::from_secs(5))
            .expect("warm worker");
        provider
    }

    /// A request whose deadline passes while it waits for the pipe is refused before any byte
    /// is written, and the warm helper is kept. The deadline check at the top of
    /// `write_request` runs before the pipe lock, so the Windows write must check it again.
    #[cfg(windows)]
    #[test]
    fn request_whose_deadline_passes_while_it_waits_for_the_pipe_is_not_written() {
        let tmp = TempDir::new("expired-at-write");
        let provider = warm_provider(&tmp, "simple-worker");
        let pid1 = provider.worker_pid().expect("warm pid");

        let mut guard = provider
            .worker
            .lock_until(Instant::now() + Duration::from_secs(5), None)
            .expect("acquire slot");
        let stdin = Arc::clone(&guard.worker.as_mut().expect("warm worker present").stdin);
        let wire = WorkerRequest::Complete {
            id: 1,
            system_prompt: "sys".to_owned(),
            user_prompt: "never write this".to_owned(),
            max_tokens: 8,
            temperature: 0.0,
            timeout_ms: 300,
        };
        let pipe = stdin.pipe.lock().expect("pipe lock");
        let deadline = Instant::now() + Duration::from_millis(300);
        let res = std::thread::scope(|scope| {
            let writer = scope.spawn(|| stdin.write_request(&wire, deadline, None));
            std::thread::sleep(Duration::from_millis(800));
            drop(pipe);
            writer.join().expect("writer thread")
        });
        drop(guard);

        assert!(
            matches!(res, Err(SendError::BeforeWrite(InflectError::Network(_)))),
            "a request past its deadline must be refused before it is written, got {res:?}"
        );
        assert_eq!(
            provider.worker_pid(),
            Some(pid1),
            "the warm helper must be kept"
        );
        let resp = provider
            .complete(
                &sample_req("sys", "follow-up", Duration::from_secs(5)),
                &mut |_| {},
            )
            .expect("a follow-up on the same helper");
        assert_eq!(resp.text, "ok");
        assert_eq!(provider.worker_pid(), Some(pid1));
    }

    /// A Done that is queued when a Cancel write ends at the deadline is not a success. A
    /// test-only pause after the Cancel line went in stands in for a write that blocked until
    /// then.
    #[cfg(windows)]
    #[test]
    fn done_read_after_a_cancel_write_that_ends_at_the_deadline_is_refused() {
        let tmp = TempDir::new("cancel-write-at-deadline");
        let provider = warm_provider(&tmp, "simple-worker");
        let cancel = LlmCancel::new();
        super::pipe::CANCEL_WRITE_TAKES.with(|takes| takes.set(Duration::from_millis(800)));
        let res = provider.complete_cancellable(
            &sample_req("sys", "hi", Duration::from_millis(400)),
            &cancel,
            &mut |_| cancel.cancel(),
        );
        super::pipe::CANCEL_WRITE_TAKES.with(|takes| takes.set(Duration::ZERO));
        assert!(
            matches!(res, Err(InflectError::Network(ref msg)) if msg.contains("deadline")),
            "a Done read after the deadline must give the deadline error, got {res:?}"
        );
    }

    /// A Done that waited in the queue while the token callback ran past the deadline is not
    /// a success.
    #[cfg(windows)]
    #[test]
    fn done_queued_behind_a_slow_token_callback_is_refused_after_the_deadline() {
        let tmp = TempDir::new("late-done");
        let provider = warm_provider(&tmp, "simple-worker");

        let deadline = Duration::from_millis(300);
        let res = provider.complete(&sample_req("sys", "late", deadline), &mut |_| {
            thread::sleep(deadline * 2);
        });

        assert!(
            matches!(res, Err(InflectError::Network(_))),
            "a Done read after the deadline must not count as an answer, got {res:?}"
        );
        assert!(
            !provider.is_loaded(),
            "a request past its deadline ends its helper"
        );
    }

    /// A helper that queues tokens faster than the owner takes them does not hold the request
    /// past its deadline.
    #[cfg(windows)]
    #[test]
    fn queued_tokens_do_not_hold_a_request_past_its_deadline() {
        let tmp = TempDir::new("token-backlog");
        let stop_worker = tmp.path().join("stop_worker");
        let provider = warm_provider(&tmp, "flood-worker");

        let give_up = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (p, g) = (provider.clone(), Arc::clone(&give_up));
        let (tx, rx) = mpsc::channel();
        let caller = thread::spawn(move || {
            let t0 = Instant::now();
            let res = p.complete(
                &sample_req("sys", "flood", Duration::from_millis(300)),
                &mut |_| {
                    if !g.load(Ordering::SeqCst) {
                        thread::sleep(Duration::from_millis(2));
                    }
                },
            );
            let _ = tx.send((t0.elapsed(), res));
        });

        let Ok((elapsed, res)) = rx.recv_timeout(Duration::from_secs(3)) else {
            give_up.store(true, Ordering::SeqCst);
            let _ = fs::write(&stop_worker, "1");
            let _ = caller.join();
            panic!("a request with tokens still queued ran on past its 300 ms deadline (>3 s)");
        };
        caller.join().expect("caller thread");
        let _ = fs::write(&stop_worker, "1");
        assert!(
            matches!(res, Err(InflectError::Network(_))),
            "a request with tokens still queued must end with the deadline error, got {res:?}"
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "a request with tokens still queued took {elapsed:?} on a 300 ms deadline"
        );
        assert!(!provider.is_loaded());
    }

    /// A cancel during a request write that the helper stopped taking ends the request soon
    /// after the cancel, not at its deadline.
    #[cfg(windows)]
    #[test]
    fn cancel_gives_up_a_blocked_request_write_long_before_the_deadline() {
        let tmp = TempDir::new("cancel-blocked-write");
        let write_started = tmp.path().join("write_started");
        let stop_worker = tmp.path().join("stop_worker");
        let provider = warm_provider(&tmp, "non-reading-worker");

        let cancel = LlmCancel::new();
        let (p, c) = (provider.clone(), cancel.clone());
        let (tx, rx) = mpsc::channel();
        let caller = thread::spawn(move || {
            let mut req = sample_req("sys", "", Duration::from_secs(10));
            req.user_prompt = "x".repeat(256 * 1024);
            let _ = tx.send(p.complete_cancellable(&req, &c, &mut |_| {}));
        });

        assert!(
            wait_until(Duration::from_secs(5), || write_started.exists()),
            "the helper must take the first byte before it stops reading"
        );
        let cancelled_at = Instant::now();
        cancel.cancel();

        let Ok(res) = rx.recv_timeout(Duration::from_secs(3)) else {
            let _ = fs::write(&stop_worker, "1");
            let _ = caller.join();
            panic!("a cancel left the request blocked in its write (>3 s of a 10 s deadline)");
        };
        let took = cancelled_at.elapsed();
        caller.join().expect("caller thread");
        let _ = fs::write(&stop_worker, "1");
        assert!(
            matches!(res, Err(InflectError::Llm(ref msg)) if msg.contains("cancelled")),
            "a cancelled request must end with the cancel error, got {res:?}"
        );
        assert!(
            took < Duration::from_secs(2),
            "a cancelled request blocked in its write took {took:?} to return"
        );
        assert!(
            !provider.is_loaded(),
            "a write given up part way leaves the pipe dirty, so the helper is ended"
        );
    }

    /// When cancelling a blocked write does not free it, the watchdog ends the helper so the
    /// pipe breaks and the write returns.
    #[cfg(windows)]
    #[test]
    fn blocked_write_that_ignores_cancel_io_ends_the_helper() {
        let tmp = TempDir::new("cancel-io-ignored");
        let write_started = tmp.path().join("write_started");
        let stop_worker = tmp.path().join("stop_worker");
        let provider = warm_provider(&tmp, "non-reading-worker");

        let p = provider.clone();
        let (tx, rx) = mpsc::channel();
        let caller = thread::spawn(move || {
            super::pipe::IGNORE_CANCEL_IO.with(|ignore| ignore.set(true));
            let mut req = sample_req("sys", "", Duration::from_millis(300));
            req.user_prompt = "x".repeat(256 * 1024);
            let t0 = Instant::now();
            let res = p.complete(&req, &mut |_| {});
            let _ = tx.send((t0.elapsed(), res));
        });

        assert!(
            wait_until(Duration::from_secs(5), || write_started.exists()),
            "the helper must take the first byte before it stops reading"
        );
        let Ok((elapsed, res)) = rx.recv_timeout(Duration::from_secs(5)) else {
            let _ = fs::write(&stop_worker, "1");
            let _ = caller.join();
            panic!(
                "a write that CancelIoEx did not stop held the request past its deadline (>5 s)"
            );
        };
        caller.join().expect("caller thread");
        let _ = fs::write(&stop_worker, "1");
        assert!(
            matches!(res, Err(InflectError::Network(_))),
            "the write must end with the deadline error, got {res:?}"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "a write that CancelIoEx did not stop took {elapsed:?} on a 300 ms deadline"
        );
        assert!(!provider.is_loaded(), "the helper must be ended");
    }

    #[test]
    fn is_ready_now_tracks_unloaded_idle_busy_and_unloaded() {
        let tmp = TempDir::new("ready-now");
        let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
        #[cfg(unix)]
        let worker = write_mock_worker(
            tmp.path(),
            "ready-worker",
            r#"
import json, sys
print(json.dumps({"type": "ready", "load_ms": 1}), flush=True)
for line in sys.stdin:
    req = json.loads(line)
    cmd = req.get("cmd")
    if cmd == "shutdown":
        break
    if cmd == "complete":
        print(json.dumps({"type": "token", "text": "ok"}), flush=True)
        print(json.dumps({"type": "done", "infer_ms": 1}), flush=True)
"#,
        );
        #[cfg(windows)]
        let worker = stage_fake_worker(tmp.path(), "simple-worker");
        let provider = LocalLlamaProvider::with_options(
            ProviderId::new("local"),
            gguf,
            LocalLlamaOptions {
                worker_binary: Some(worker),
                ..LocalLlamaOptions::default()
            },
        );
        assert!(!provider.is_ready_now(), "unloaded worker is not ready");
        assert!(!provider.is_primed_now("clean-sys"));

        provider
            .warm(Instant::now() + Duration::from_secs(5))
            .expect("warm worker");
        assert!(provider.is_ready_now(), "warm idle worker is ready");
        assert!(
            !provider.is_primed_now("clean-sys"),
            "warmed worker with no prompt is not primed for clean-sys"
        );

        let prime_req = LlmRequest {
            system_prompt: "clean-sys".to_owned(),
            user_prompt: String::new(),
            max_tokens: 1,
            temperature: 0.0,
            deadline: Instant::now() + Duration::from_secs(5),
        };
        provider.prime(&prime_req).expect("prime clean-sys");
        assert!(provider.is_primed_now("clean-sys"));
        assert!(!provider.is_primed_now("pro-sys"));

        {
            let _guard = provider
                .worker
                .lock_until(Instant::now() + Duration::from_secs(1), None)
                .expect("acquire slot");
            assert!(!provider.is_ready_now(), "busy worker is not ready");
            assert!(!provider.is_primed_now("clean-sys"));
        }
        assert!(provider.is_ready_now(), "idle again after guard drops");
        assert!(provider.is_primed_now("clean-sys"));

        provider.unload();
        assert!(!provider.is_ready_now(), "unloaded worker is not ready");
        assert!(!provider.is_primed_now("clean-sys"));
    }
}
