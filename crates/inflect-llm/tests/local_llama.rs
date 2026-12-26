#![cfg(feature = "local-llama")]

mod common;

use common::{MemorySecrets, sample_request};
use inflect_core::{
    InflectError, LlmCancel, LlmProvider, ModelId, ProviderConfig, ProviderId, ProviderKind,
};
use inflect_llm::{
    ConnectionVerdict, LocalLlamaOptions, LocalLlamaProvider, ProviderBuildOptions,
    build_provider_with_options, test_connection_with_options,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "inflect-llm-local-{tag}-{}-{nanos}-{seq}",
            std::process::id(),
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self { path: dir }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_fake_gguf(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let mut bytes = Vec::from(&b"GGUF"[..]);
    bytes.extend_from_slice(&[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    fs::write(&path, bytes).expect("write fake gguf");
    path
}

fn fake_llm_worker_bin() -> PathBuf {
    let bin_name = format!("fake_llm_worker{}", std::env::consts::EXE_SUFFIX);
    let mut searched = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for candidate in [
            exe_dir.join(&bin_name),
            exe_dir.join("examples").join(&bin_name),
            exe_dir
                .parent()
                .map(|p| p.join("examples").join(&bin_name))
                .unwrap_or_else(|| exe_dir.join(&bin_name)),
        ] {
            if candidate.is_file() {
                return candidate;
            }
            searched.push(candidate);
        }
    }
    panic!(
        "could not locate {bin_name} (searched: {searched:?}); build examples with `cargo test -p inflect-llm` or `cargo build -p inflect-llm --example fake_llm_worker`"
    );
}

/// A provider of a tiny model in `dir` whose helper behaves as `worker` says.
fn local_provider(dir: &Path, worker: &str) -> LocalLlamaProvider {
    LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        write_fake_gguf(dir, "tiny.gguf"),
        LocalLlamaOptions {
            worker_binary: Some(stage_mock_worker(dir, worker)),
            ..LocalLlamaOptions::default()
        },
    )
}

/// Stages the `fake_llm_worker` example as `dir/name`. The file name picks its behavior (see
/// `examples/fake_llm_worker.rs`), and it writes its marker files next to the model file.
fn stage_mock_worker(dir: &Path, name: &str) -> PathBuf {
    let src = fake_llm_worker_bin();
    let dst = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if fs::hard_link(&src, &dst).is_err() {
        fs::copy(&src, &dst).expect("copy fake_llm_worker");
    }
    dst
}

#[test]
fn local_lazy_loads_reuses_warm_worker_and_unloads_cleanly() {
    let tmp = TempDir::new("reuse");
    let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
    let worker = stage_mock_worker(tmp.path(), "mock-worker");

    let provider = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        gguf,
        LocalLlamaOptions {
            unload_after_idle: Some(Duration::from_secs(30)),
            worker_binary: Some(worker),
            ..LocalLlamaOptions::default()
        },
    );

    assert!(!provider.is_loaded());

    let mut chunks = Vec::new();
    let first = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |tok| {
            chunks.push(tok.to_owned());
        })
        .expect("first completion");
    assert!(provider.is_loaded());
    assert_eq!(chunks.len(), 2);
    assert!(first.text.ends_with("Ship it."));
    assert_eq!(first.prompt_tokens, Some(9));
    assert_eq!(first.completion_tokens, Some(3));

    let second = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect("second completion");
    assert_eq!(first.text, second.text, "warm worker PID must be reused");

    provider.unload();
    assert!(!provider.is_loaded());

    let third = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect("third completion after reload");
    assert!(provider.is_loaded());
    assert_ne!(
        first.text, third.text,
        "after unload, a fresh worker process must spawn"
    );
}

#[test]
fn local_auto_unloads_after_idle_timeout_and_reloads_on_next_request() {
    let tmp = TempDir::new("idle");
    let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
    let worker = stage_mock_worker(tmp.path(), "mock-worker");

    let provider = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        gguf,
        LocalLlamaOptions {
            unload_after_idle: Some(Duration::from_millis(150)),
            worker_binary: Some(worker),
            ..LocalLlamaOptions::default()
        },
    );

    let first = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect("first completion");
    assert!(provider.is_loaded());

    assert!(
        wait_until(Duration::from_secs(5), || !provider.is_loaded()),
        "worker should have exited after idle timeout"
    );

    let second = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect("reload after idle");
    assert_ne!(first.text, second.text);
}

#[test]
fn local_enforces_deadline_during_startup_and_mid_stream() {
    let tmp = TempDir::new("deadline");
    let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");

    let startup_stall = stage_mock_worker(tmp.path(), "stall-startup");
    let provider_startup = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        gguf.clone(),
        LocalLlamaOptions {
            worker_binary: Some(startup_stall),
            ..LocalLlamaOptions::default()
        },
    );

    let t0 = Instant::now();
    let err = provider_startup
        .complete(&sample_request(Duration::from_millis(150)), &mut |_| {})
        .expect_err("stalled startup must fail at deadline");
    assert!(
        matches!(err, InflectError::Network(_)),
        "startup deadline must return Network timeout error, got {err:?}"
    );
    assert!(
        t0.elapsed() < Duration::from_secs(3),
        "startup deadline took {:?}, err={err}",
        t0.elapsed()
    );
    assert!(!provider_startup.is_loaded());

    let waiting_for_req = tmp.path().join("midstream_waiting");
    let token_sent = tmp.path().join("midstream_token_sent");
    let midstream_stall = stage_mock_worker(tmp.path(), "stall-midstream");
    let provider_mid = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        gguf,
        LocalLlamaOptions {
            worker_binary: Some(midstream_stall),
            ..LocalLlamaOptions::default()
        },
    );
    // Warm outside the request deadline and gate on the worker reading its stdin so its
    // start is never charged against the mid-stream deadline under heavy load.
    provider_mid
        .warm(Instant::now() + Duration::from_secs(5))
        .expect("warm midstream worker");
    assert!(
        wait_for_file(&waiting_for_req, Duration::from_secs(5)),
        "midstream worker must reach stdin.readline before request starts"
    );

    let mut seen = Vec::new();
    let t1 = Instant::now();
    let err = provider_mid
        .complete(&sample_request(Duration::from_millis(250)), &mut |tok| {
            seen.push(tok.to_owned());
        })
        .expect_err("mid-stream stall must fail at deadline");
    assert!(
        wait_for_file(&token_sent, Duration::from_secs(1)),
        "worker must have emitted the first token before stalling"
    );
    assert_eq!(seen, vec!["Hello "]);
    assert!(
        matches!(err, InflectError::Network(_)),
        "mid-stream deadline must return Network timeout error, got {err:?}"
    );
    assert!(
        t1.elapsed() < Duration::from_secs(3),
        "mid-stream deadline took {:?}, err={err}",
        t1.elapsed()
    );
    assert!(!provider_mid.is_loaded());
}

#[test]
fn local_rejects_expired_deadline_missing_model_and_reports_connection_verdicts() {
    let tmp = TempDir::new("verdicts");
    let gguf = write_fake_gguf(tmp.path(), "good.gguf");
    let bad = tmp.path().join("not-gguf.gguf");
    fs::write(&bad, b"NOT_GGUF_HEADER").expect("write bad file");
    let worker = stage_mock_worker(tmp.path(), "mock-worker");

    let provider = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        gguf,
        LocalLlamaOptions {
            worker_binary: Some(worker.clone()),
            ..LocalLlamaOptions::default()
        },
    );

    let mut expired = sample_request(Duration::ZERO);
    expired.deadline = Instant::now() - Duration::from_millis(1);
    assert!(matches!(
        provider.complete(&expired, &mut |_| {}),
        Err(InflectError::Network(_))
    ));
    assert!(!provider.is_loaded());

    assert_eq!(
        provider.test_connection(Duration::from_secs(1)),
        ConnectionVerdict::Works
    );

    let missing_provider = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        tmp.path().join("does-not-exist.gguf"),
        LocalLlamaOptions {
            worker_binary: Some(worker.clone()),
            ..LocalLlamaOptions::default()
        },
    );
    assert!(matches!(
        missing_provider.test_connection(Duration::from_secs(1)),
        ConnectionVerdict::WrongModel { .. }
    ));

    let corrupt_provider = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        bad,
        LocalLlamaOptions {
            worker_binary: Some(worker.clone()),
            ..LocalLlamaOptions::default()
        },
    );
    assert!(matches!(
        corrupt_provider.test_connection(Duration::from_secs(1)),
        ConnectionVerdict::WrongModel { .. }
    ));

    let missing_worker = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        tmp.path().join("good.gguf"),
        LocalLlamaOptions {
            worker_binary: Some(tmp.path().join("nonexistent-worker-bin")),
            ..LocalLlamaOptions::default()
        },
    );
    assert!(matches!(
        missing_worker.test_connection(Duration::from_secs(1)),
        ConnectionVerdict::Unreachable { .. }
    ));

    let secrets = MemorySecrets::default();
    let cfg = ProviderConfig {
        id: ProviderId::new("local"),
        name: "Local".to_owned(),
        kind: ProviderKind::LocalLlama {
            model: ModelId::new("good"),
        },
    };
    let opts = ProviderBuildOptions {
        models_dir: Some(tmp.path().to_path_buf()),
        local_options: LocalLlamaOptions {
            worker_binary: Some(worker),
            ..LocalLlamaOptions::default()
        },
    };
    assert_eq!(
        test_connection_with_options(&cfg, &secrets, &opts, Duration::from_secs(1)),
        ConnectionVerdict::Works
    );
    let built = build_provider_with_options(&cfg, &secrets, &opts).expect("build local provider");
    let resp = built
        .complete(&sample_request(Duration::from_secs(2)), &mut |_| {})
        .expect("complete via factory");
    assert!(resp.text.ends_with("Ship it."));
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

fn wait_for_file(path: &Path, timeout: Duration) -> bool {
    wait_until(timeout, || path.exists())
}

#[test]
fn local_wait_for_worker_mutex_respects_request_deadline() {
    let tmp = TempDir::new("mutex-deadline");
    let started_marker = tmp.path().join("req_active");
    let release_req1 = tmp.path().join("release_req");

    let provider = local_provider(tmp.path(), "gated-active-worker");
    provider
        .warm(Instant::now() + Duration::from_secs(5))
        .expect("warm worker");
    let pid1 = provider.worker_pid().expect("warm worker pid");

    let p1 = provider.clone();
    let holder =
        thread::spawn(move || p1.complete(&sample_request(Duration::from_secs(15)), &mut |_| {}));
    assert!(
        wait_for_file(&started_marker, Duration::from_secs(5)),
        "first request must acquire worker and start"
    );

    // Second request must time out while holder is still gated behind release_req1.
    let p2 = provider.clone();
    let (tx, rx) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let res = p2.complete(&sample_request(Duration::from_millis(150)), &mut |_| {});
        let _ = tx.send(res);
    });

    let res = match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(res) => res,
        Err(_) => {
            let _ = fs::write(&release_req1, "1");
            let _ = waiter.join();
            let _ = holder.join();
            panic!(
                "waiting for busy slot blocked until holder release instead of failing at 150ms deadline"
            );
        }
    };
    waiter.join().expect("waiter thread");

    let _ = fs::write(&release_req1, "1");
    let first = holder.join().expect("holder thread");
    assert!(
        first.is_ok(),
        "first request should finish cleanly: {first:?}"
    );
    assert!(
        matches!(res, Err(InflectError::Network(_))),
        "second request must fail with deadline expired Network error, got {res:?}"
    );
    assert_eq!(
        provider.worker_pid(),
        Some(pid1),
        "expired waiter must leave holder's warm worker intact"
    );
}

#[test]
fn local_send_request_write_respects_request_deadline_when_helper_stops_reading() {
    let tmp = TempDir::new("write-deadline");
    let write_started = tmp.path().join("write_started");
    let stop_worker = tmp.path().join("stop_worker");

    let provider = local_provider(tmp.path(), "non-reading-worker");
    provider
        .warm(Instant::now() + Duration::from_secs(5))
        .expect("warm non-reading worker");

    let p = provider.clone();
    let (tx, rx) = mpsc::channel();
    let caller = thread::spawn(move || {
        let mut req = sample_request(Duration::from_millis(150));
        req.user_prompt = "x".repeat(256 * 1024);
        let t0 = Instant::now();
        let res = p.complete(&req, &mut |_| {});
        let _ = tx.send((t0.elapsed(), res));
    });

    assert!(
        wait_for_file(&write_started, Duration::from_secs(5)),
        "worker must observe first written byte before stalling"
    );

    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok((elapsed, res)) => {
            let _ = fs::write(&stop_worker, "1");
            caller.join().expect("caller thread");
            assert!(
                matches!(res, Err(InflectError::Network(_))),
                "blocked write must fail with Network deadline error, got {res:?}"
            );
            assert!(
                elapsed < Duration::from_secs(3),
                "send_request write exceeded request deadline: took {elapsed:?}, err={res:?}"
            );
            assert!(!provider.is_loaded(), "stuck worker should be killed");
        }
        Err(_) => {
            let _ = fs::write(&stop_worker, "1");
            provider.unload();
            let _ = caller.join();
            panic!("send_request blocked writing >pipe-buffer request past 150ms deadline (>5s)");
        }
    }
}

#[test]
fn local_unload_does_not_hang_behind_stuck_request() {
    let tmp = TempDir::new("unload-stuck");
    let write_started = tmp.path().join("write_started");
    let stop_worker = tmp.path().join("stop_worker");

    let provider = local_provider(tmp.path(), "non-reading-worker");
    provider
        .warm(Instant::now() + Duration::from_secs(5))
        .expect("warm non-reading worker");

    let p_req = provider.clone();
    let (req_tx, req_rx) = mpsc::channel();
    let req_thread = thread::spawn(move || {
        let mut req = sample_request(Duration::from_secs(15));
        req.user_prompt = "x".repeat(256 * 1024);
        let res = p_req.complete(&req, &mut |_| {});
        let _ = req_tx.send(res);
    });

    // Wait for observable proof that the request holds the slot and has started writing into
    // stdin; a 256 KB write cannot finish once the helper stops reading after 1 byte.
    assert!(
        wait_for_file(&write_started, Duration::from_secs(5)),
        "request must begin writing into stdin before unload runs"
    );

    let p_unload = provider.clone();
    let (unload_tx, unload_rx) = mpsc::channel();
    let unload_thread = thread::spawn(move || {
        let t0 = Instant::now();
        p_unload.unload();
        let _ = unload_tx.send(t0.elapsed());
    });

    match unload_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(unload_elapsed) => {
            unload_thread.join().expect("unload thread");
            let req_res = req_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("stuck request must unblock when unloaded");
            req_thread.join().expect("req thread");
            let _ = fs::write(&stop_worker, "1");
            assert!(req_res.is_err(), "unloaded request must return error");
            assert!(
                unload_elapsed < Duration::from_secs(3),
                "unload took too long behind stuck request: {unload_elapsed:?}"
            );
            assert!(!provider.is_loaded());
        }
        Err(_) => {
            let _ = fs::write(&stop_worker, "1");
            let _ = unload_thread.join();
            let _ = req_thread.join();
            panic!("unload hung behind stuck request (>5s)");
        }
    }
}

#[test]
fn local_late_cancel_for_speculative_request_does_not_cancel_active_final_request() {
    let tmp = TempDir::new("cancel-wrong-target");
    let final_started = tmp.path().join("final_started");
    let release_final = tmp.path().join("release_final");

    let provider = local_provider(tmp.path(), "cancellable-worker");

    let spec_cancel = LlmCancel::new();
    let mut spec_req = sample_request(Duration::from_secs(5));
    spec_req.user_prompt = "speculative draft".to_owned();
    let spec_resp = provider
        .complete_cancellable(&spec_req, &spec_cancel, &mut |_| {})
        .expect("speculative request finishes before final");
    assert_eq!(spec_resp.text, "Speculative.");
    let pid1 = provider.worker_pid().expect("warm worker pid");

    let p_final = provider.clone();
    let final_thread = thread::spawn(move || {
        let mut final_req = sample_request(Duration::from_secs(10));
        final_req.user_prompt = "final release text".to_owned();
        p_final.complete(&final_req, &mut |_| {})
    });

    assert!(
        wait_for_file(&final_started, Duration::from_secs(5)),
        "final request must be running in the worker"
    );

    // Late cancel meant for the speculative request must not cancel the active final request.
    spec_cancel.cancel();
    provider.cancel_in_flight();

    let _ = fs::write(&release_final, "1");

    let final_res = final_thread.join().expect("final thread");
    assert_eq!(
        final_res
            .expect("final request must not be cancelled by speculative cancel")
            .text,
        "Final answer."
    );
    assert_eq!(
        provider.worker_pid(),
        Some(pid1),
        "warm worker must be reused"
    );
}

#[test]
fn local_cancel_racing_with_speculative_done_does_not_cancel_next_final_request() {
    let tmp = TempDir::new("cancel-after-done");
    let spec_done_emitted = tmp.path().join("spec_done_emitted");
    let cancel_received = tmp.path().join("cancel_received");

    let provider = local_provider(tmp.path(), "id-protocol-worker");
    provider
        .warm(Instant::now() + Duration::from_secs(5))
        .expect("warm worker");
    let pid1 = provider.worker_pid().expect("warm worker pid");

    let spec_cancel = LlmCancel::new();
    let mut spec_req = sample_request(Duration::from_secs(5));
    spec_req.user_prompt = "speculative draft".to_owned();
    let p_cancel = provider.clone();
    let cancel_handle = spec_cancel.clone();
    let done_marker = spec_done_emitted.clone();
    let cancel_marker = cancel_received.clone();
    let mut fired = false;
    let spec_res = provider.complete_cancellable(&spec_req, &spec_cancel, &mut |_tok| {
        fired = true;
        assert!(
            wait_for_file(&done_marker, Duration::from_secs(5)),
            "worker should finish speculative request before late cancel arrives"
        );
        cancel_handle.cancel();
        p_cancel.cancel_in_flight();
    });
    assert!(fired, "on_token callback must run");
    let spec_resp = spec_res.expect("raced speculative request should finish with Done");
    assert_eq!(spec_resp.text, "Spec.");
    assert!(
        wait_for_file(&cancel_marker, Duration::from_secs(5)),
        "worker must receive request-scoped Cancel message on stdin"
    );

    let mut final_req = sample_request(Duration::from_secs(5));
    final_req.user_prompt = "final release text".to_owned();
    let final_res = provider.complete(&final_req, &mut |_| {});
    assert_eq!(
        final_res
            .expect("late cancel for finished speculative request must not cancel final request")
            .text,
        "Final answer."
    );
    assert_eq!(
        provider.worker_pid(),
        Some(pid1),
        "warm worker must be reused without respawn"
    );
}

#[test]
fn local_cancel_for_second_request_survives_first_request_ending() {
    let tmp = TempDir::new("cancel-survives-prev-end");
    let req2_started = tmp.path().join("req2_started");
    let ran_to_end = tmp.path().join("ran_to_end");

    let provider = local_provider(tmp.path(), "monotonic-cancel-worker");

    let mut req1 = sample_request(Duration::from_secs(5));
    req1.user_prompt = "first".to_owned();
    assert_eq!(
        provider.complete(&req1, &mut |_| {}).expect("req1").text,
        "ok:first"
    );
    let pid1 = provider.worker_pid().expect("pid1");

    let cancel2 = LlmCancel::new();
    let p2 = provider.clone();
    let c2 = cancel2.clone();
    let req2_thread = thread::spawn(move || {
        let mut req2 = sample_request(Duration::from_secs(6));
        req2.user_prompt = "second".to_owned();
        p2.complete_cancellable(&req2, &c2, &mut |_| {})
    });

    assert!(
        wait_for_file(&req2_started, Duration::from_secs(5)),
        "second request must start in worker before cancel"
    );
    cancel2.cancel();
    provider.cancel_in_flight();

    let res2 = req2_thread.join().expect("req2 thread");
    assert!(
        matches!(res2, Err(inflect_core::InflectError::Llm(ref msg)) if msg.contains("cancelled")),
        "second request must cancel via pipe Cancel, got {res2:?}"
    );
    assert!(
        !ran_to_end.exists(),
        "cancelled second request must not run to completion"
    );

    let mut req3 = sample_request(Duration::from_secs(5));
    req3.user_prompt = "third".to_owned();
    assert_eq!(
        provider
            .complete(&req3, &mut |_| {})
            .expect("req3 after cancel")
            .text,
        "ok:third"
    );
    assert_eq!(
        provider.worker_pid(),
        Some(pid1),
        "warm helper must survive request cancellation"
    );
}

#[test]
fn local_cancel_on_full_pipe_does_not_block_and_retries_when_pipe_drains() {
    use inflect_llm::worker_protocol::WorkerRequest;

    let tmp = TempDir::new("cancel-full-pipe-retry");
    let pipe_filled = tmp.path().join("pipe_filled");
    let drain_pipe = tmp.path().join("drain_pipe");
    let ran_to_end = tmp.path().join("ran_to_end");

    // On Windows a pipe write never returns WouldBlock, and the size of the helper's stdin pipe
    // is up to the system. Under Wine 11 it is 65,536 bytes, as here, so the owner is blocked
    // writing its Cancel line when the drain opens. On a smaller pipe it is still blocked in the
    // request write. Either way the test proves that a cancel set while the pipe is full is
    // delivered once the helper drains, and that the helper is kept. It does not prove that the
    // owner returns while the pipe stays full: the last two tests in this file do.
    let provider = local_provider(tmp.path(), "delayed-drain-worker");
    provider
        .warm(Instant::now() + Duration::from_secs(5))
        .expect("warm worker");
    let pid1 = provider.worker_pid().expect("warm worker pid");

    // Size the Complete JSON line to fill the 65,536-byte macOS pipe buffer completely.
    let mut req = sample_request(Duration::from_secs(8));
    let base_wire = serde_json::to_string(&WorkerRequest::Complete {
        id: 1,
        system_prompt: req.system_prompt.clone(),
        user_prompt: String::new(),
        max_tokens: req.max_tokens.max(1),
        temperature: req.temperature,
        timeout_ms: 8_000,
    })
    .expect("serialize base request")
    .len()
        + 1;
    req.user_prompt = "a".repeat(65_536 - base_wire);

    let cancel = LlmCancel::new();
    let p_req = provider.clone();
    let c_req = cancel.clone();
    let req_thread = thread::spawn(move || p_req.complete_cancellable(&req, &c_req, &mut |_| {}));

    assert!(
        wait_for_file(&pipe_filled, Duration::from_secs(5)),
        "request must fill helper stdin pipe before cancel runs"
    );

    // Cancel while the pipe is completely full and drain_pipe is still closed.
    cancel.cancel();
    provider.cancel_in_flight();

    // Open the drain gate so the helper starts reading; the owner must retry and deliver Cancel.
    fs::write(&drain_pipe, "1").expect("open drain gate");

    let res = req_thread.join().expect("req thread");
    assert!(
        matches!(res, Err(InflectError::Llm(ref msg)) if msg.contains("cancelled")),
        "cancel on a full pipe must be retried once the pipe drains, got {res:?}"
    );
    assert!(
        !ran_to_end.exists(),
        "request cancelled on a full pipe must not run to completion"
    );
    assert_eq!(
        provider.worker_pid(),
        Some(pid1),
        "warm worker must survive retried cancel on a full pipe"
    );
}

/// Bytes the helper's stdin pipe took in 16-byte writes before one blocked, while the helper
/// read nothing. A write of this many bytes goes in whole, and a write of 16 more cannot.
/// Measured on a pipe made the way `Command` makes the helper's, since the size is up to the
/// system: Wine 11 gives 65,536 bytes, and real Windows may give less.
#[cfg(windows)]
fn stdin_pipe_fill(never_draining_worker: &Path, dir: &Path) -> usize {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    let mut child = Command::new(never_draining_worker)
        .arg("--model")
        .arg(dir.join("probe.gguf"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start pipe probe");
    let mut stdin = child.stdin.take().expect("probe stdin");
    let written = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&written);
    let writer = thread::spawn(move || {
        while stdin.write_all(&[b'x'; 16]).is_ok() {
            counter.fetch_add(16, Ordering::SeqCst);
        }
    });

    // The count stops growing once the pipe is full and the next write blocks.
    let started = Instant::now();
    let mut last = 0;
    let mut unchanged_since = Instant::now();
    loop {
        thread::sleep(Duration::from_millis(50));
        let now = written.load(Ordering::SeqCst);
        if now != last {
            last = now;
            unchanged_since = Instant::now();
        } else if now > 0 && unchanged_since.elapsed() >= Duration::from_millis(500) {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the probe pipe never filled ({now} bytes written)"
        );
    }
    let _ = child.kill();
    let _ = child.wait();
    writer.join().expect("probe writer");
    last
}

/// A request whose Complete line is `line_len` bytes, newline included, as the provider's first
/// request (id 1) sends it.
#[cfg(windows)]
fn request_with_complete_line_of(line_len: usize, timeout: Duration) -> inflect_core::LlmRequest {
    use inflect_llm::worker_protocol::WorkerRequest;

    let mut req = sample_request(timeout);
    // The helper is told the milliseconds left when the line is written. The digit count is
    // the same just below the timeout, which is what the owner sends.
    let base = serde_json::to_string(&WorkerRequest::Complete {
        id: 1,
        system_prompt: req.system_prompt.clone(),
        user_prompt: String::new(),
        max_tokens: req.max_tokens.max(1),
        temperature: req.temperature,
        timeout_ms: u64::try_from(timeout.as_millis()).expect("timeout fits") - 1,
    })
    .expect("serialize base request")
    .len()
        + 1;
    req.user_prompt = "a".repeat(line_len - base);
    req
}

/// Windows: a cancel whose Cancel line cannot go in, because the helper never drains a full
/// pipe, still returns by the request deadline.
#[cfg(windows)]
#[test]
fn local_cancel_blocked_on_a_never_drained_pipe_returns_by_the_deadline() {
    let tmp = TempDir::new("cancel-never-drained");
    let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
    let stop_worker = tmp.path().join("stop_worker");
    let worker = stage_mock_worker(tmp.path(), "never-draining-worker");
    let filled = stdin_pipe_fill(&worker, tmp.path());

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

    // The Complete line is as long as the probe's fill, so it goes in whole without a read, and
    // the 24-byte Cancel line after it cannot.
    let deadline = Duration::from_millis(1500);
    let req = request_with_complete_line_of(filled, deadline);
    let cancel = LlmCancel::new();
    let (p, c) = (provider.clone(), cancel.clone());
    let (token_tx, token_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let caller = thread::spawn(move || {
        let t0 = Instant::now();
        let res = p.complete_cancellable(&req, &c, &mut |_| {
            c.cancel();
            let _ = token_tx.send(());
        });
        let _ = done_tx.send((t0.elapsed(), res));
    });

    let outcome = done_rx.recv_timeout(Duration::from_secs(5));
    let _ = fs::write(&stop_worker, "1");
    caller.join().expect("caller thread");
    assert!(
        token_rx.try_recv().is_ok(),
        "the request must go in whole and read the helper's first token before the cancel \
         (pipe fill {filled} bytes)"
    );
    let (elapsed, res) = outcome.unwrap_or_else(|_| {
        panic!(
            "a Cancel line blocked on a full pipe held the request past its 1.5 s deadline (>5 s)"
        )
    });
    assert!(
        matches!(res, Err(InflectError::Network(_))),
        "a cancel that could not be written must end with the deadline error, got {res:?}"
    );
    assert!(
        elapsed < deadline + Duration::from_secs(1),
        "the request returned {elapsed:?} after it started, on a 1.5 s deadline"
    );
    assert!(
        !provider.is_loaded(),
        "a Cancel line cut part way leaves the pipe dirty, so the helper is ended"
    );
}

/// Windows: unload frees a request owner blocked writing its Cancel line to a helper that never
/// drains a full pipe.
#[cfg(windows)]
#[test]
fn local_unload_frees_an_owner_blocked_in_its_cancel_write() {
    let tmp = TempDir::new("unload-blocked-cancel");
    let gguf = write_fake_gguf(tmp.path(), "tiny.gguf");
    let stop_worker = tmp.path().join("stop_worker");
    let worker = stage_mock_worker(tmp.path(), "never-draining-worker");
    let filled = stdin_pipe_fill(&worker, tmp.path());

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

    let req = request_with_complete_line_of(filled, Duration::from_secs(15));
    let cancel = LlmCancel::new();
    let (p, c) = (provider.clone(), cancel.clone());
    let (token_tx, token_rx) = mpsc::channel();
    let (req_tx, req_rx) = mpsc::channel();
    let req_thread = thread::spawn(move || {
        let res = p.complete_cancellable(&req, &c, &mut |_| {
            c.cancel();
            let _ = token_tx.send(());
        });
        let _ = req_tx.send(res);
    });

    if token_rx.recv_timeout(Duration::from_secs(5)).is_err() {
        let _ = fs::write(&stop_worker, "1");
        let _ = req_thread.join();
        panic!(
            "the request must go in whole and read the helper's first token (pipe fill {filled} bytes)"
        );
    }
    // The owner goes from the token straight to the Cancel line, which the full pipe holds.
    thread::sleep(Duration::from_millis(200));

    let p_unload = provider.clone();
    let (unload_tx, unload_rx) = mpsc::channel();
    let unload_thread = thread::spawn(move || {
        let t0 = Instant::now();
        p_unload.unload();
        let _ = unload_tx.send(t0.elapsed());
    });

    let unloaded = unload_rx.recv_timeout(Duration::from_secs(5));
    let req_res = req_rx.recv_timeout(Duration::from_secs(5));
    let _ = fs::write(&stop_worker, "1");
    unload_thread.join().expect("unload thread");
    req_thread.join().expect("req thread");
    let unload_elapsed =
        unloaded.expect("unload hung behind an owner blocked in its Cancel line (>5 s)");
    let req_res = req_res.expect("unload must free an owner blocked in its Cancel line");
    assert!(req_res.is_err(), "unloaded request must return an error");
    assert!(
        unload_elapsed < Duration::from_secs(3),
        "unload took {unload_elapsed:?} behind an owner blocked in its Cancel line"
    );
    assert!(!provider.is_loaded());
}
