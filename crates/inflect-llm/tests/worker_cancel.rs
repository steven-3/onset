#![cfg(feature = "local-llama-worker")]

use inflect_core::{InflectError, LlmCancel, LlmProvider, LlmRequest, ProviderId};
use inflect_llm::worker_protocol::{WorkerEvent, WorkerRequest};
use inflect_llm::{LocalLlamaOptions, LocalLlamaProvider};
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

// Serialize real-model worker tests so only one llama.cpp model instance is loaded at a time.
static REAL_WORKER_LOCK: Mutex<()> = Mutex::new(());

/// Time for the model to load or to answer. These tests check what a cancel ends, not how fast
/// the computer is: under Wine beside other builds, a few tokens have taken more than 10 s.
const PATIENCE: Duration = Duration::from_secs(90);

struct SpawnedWorker {
    child: Child,
    stdin: Option<ChildStdin>,
    lines_rx: mpsc::Receiver<std::io::Result<Option<String>>>,
}

impl SpawnedWorker {
    fn spawn(model: &Path) -> Self {
        let worker_bin = env!("CARGO_BIN_EXE_inflect-llm-worker");
        let mut child = Command::new(worker_bin)
            .arg("--model")
            .arg(model)
            .arg("--ctx")
            .arg("512")
            .arg("--gpu-layers")
            .arg("999")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn inflect-llm-worker");

        let stdin = child.stdin.take().expect("worker stdin");
        let stdout = child.stdout.take().expect("worker stdout");
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        let _ = tx.send(Ok(None));
                        break;
                    }
                    Ok(_) => {
                        if tx.send(Ok(Some(line))).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err));
                        break;
                    }
                }
            }
        });

        let worker = Self {
            child,
            stdin: Some(stdin),
            lines_rx: rx,
        };
        let ready = worker.read_event(PATIENCE);
        assert!(
            matches!(ready, Some(WorkerEvent::Ready { .. })),
            "expected Ready event, got {ready:?}"
        );
        worker
    }

    fn send(&mut self, req: &WorkerRequest) {
        let stdin = self.stdin.as_mut().expect("stdin still open");
        let wire = format!("{}\n", serde_json::to_string(req).expect("serialize req"));
        stdin
            .write_all(wire.as_bytes())
            .and_then(|()| stdin.flush())
            .expect("write request line");
    }

    fn close_stdin(&mut self) {
        self.stdin.take();
    }

    fn read_event(&self, timeout: Duration) -> Option<WorkerEvent> {
        let raw = self
            .lines_rx
            .recv_timeout(timeout)
            .unwrap_or_else(|err| panic!("timed out waiting for worker event ({timeout:?}): {err}"))
            .expect("read worker stdout line")?;
        let event: WorkerEvent = serde_json::from_str(raw.trim())
            .unwrap_or_else(|err| panic!("invalid worker event JSON '{raw}': {err}"));
        Some(event)
    }

    fn read_until_terminal(&self, timeout: Duration) -> (String, WorkerEvent) {
        let deadline = Instant::now() + timeout;
        let mut text = String::new();
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .expect("timed out waiting for terminal worker event");
            let event = self
                .read_event(remaining)
                .expect("worker exited before terminal event");
            match event {
                WorkerEvent::Token { text: chunk } => text.push_str(&chunk),
                WorkerEvent::Ready { .. } => {}
                terminal => return (text, terminal),
            }
        }
    }

    fn shutdown(mut self) {
        if let Some(stdin) = self.stdin.as_mut() {
            let wire = format!(
                "{}\n",
                serde_json::to_string(&WorkerRequest::Shutdown).expect("serialize shutdown")
            );
            let _ = stdin.write_all(wire.as_bytes());
            let _ = stdin.flush();
            self.close_stdin();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for SpawnedWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn find_local_llm_model() -> Option<PathBuf> {
    if let Some(explicit) = env::var_os("INFLECT_TEST_LLM_MODEL") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }

    let models_dir = env::var_os("INFLECT_MODELS_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            // As scripts/models-dir.sh: Onset kept its models under its first name once.
            let support = PathBuf::from(env::var_os("HOME")?).join("Library/Application Support");
            ["Onset/models", "Inflect/models"]
                .map(|folder| support.join(folder))
                .into_iter()
                .find(|folder| folder.is_dir())
        })?;

    for candidate in [
        "granite-4.0-350m-Q4_K_M.gguf",
        "qwen2.5-0.5b-instruct-q4_k_m.gguf",
        "Qwen3.5-0.8B-Q4_K_M.gguf",
        "Qwen3-1.7B-Q4_K_M.gguf",
        "qwen2.5-1.5b-instruct-q4_k_m.gguf",
    ] {
        let path = models_dir.join(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn require_local_llm_model(test_name: &str) -> Option<PathBuf> {
    let model = find_local_llm_model();
    if model.is_none() {
        eprintln!("SKIP {test_name}: no local LLM GGUF model installed");
    }
    model
}

fn complete_req(id: u64, transcript: &str, max_tokens: u32) -> WorkerRequest {
    WorkerRequest::Complete {
        id,
        system_prompt: "Clean up spoken text.".to_owned(),
        user_prompt: format!("<transcript>\n{transcript}\n</transcript>"),
        max_tokens,
        temperature: 0.0,
        timeout_ms: PATIENCE.as_millis() as u64,
    }
}

#[test]
fn worker_preserves_cancel_delivered_before_complete_request() {
    let _serial = REAL_WORKER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(model) =
        require_local_llm_model("worker_preserves_cancel_delivered_before_complete_request")
    else {
        return;
    };

    let mut worker = SpawnedWorker::spawn(&model);
    worker.send(&WorkerRequest::Cancel { id: 1 });
    worker.send(&complete_req(1, "send the report on friday", 32));

    let first_event = worker
        .read_event(PATIENCE)
        .expect("worker exited before responding");
    worker.shutdown();

    assert!(
        matches!(first_event, WorkerEvent::Cancelled),
        "Cancel delivered just before Complete must cancel request 1, got {first_event:?}"
    );
}

#[test]
fn worker_late_cancel_for_finished_request_does_not_affect_next_request() {
    let _serial = REAL_WORKER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(model) = require_local_llm_model(
        "worker_late_cancel_for_finished_request_does_not_affect_next_request",
    ) else {
        return;
    };

    let mut worker = SpawnedWorker::spawn(&model);

    worker.send(&complete_req(1, "hello", 1));
    let (_, term1) = worker.read_until_terminal(PATIENCE);
    assert!(
        matches!(term1, WorkerEvent::Done { .. }),
        "request 1 must finish with Done, got {term1:?}"
    );

    // Late cancel for already-finished request 1 arrives right before request 2.
    worker.send(&WorkerRequest::Cancel { id: 1 });
    worker.send(&complete_req(2, "send the report on friday", 16));

    let (text2, term2) = worker.read_until_terminal(PATIENCE);
    worker.shutdown();

    assert!(
        matches!(term2, WorkerEvent::Done { .. }),
        "late cancel for request 1 must not cancel request 2, got {term2:?}"
    );
    assert!(
        !text2.trim().is_empty(),
        "request 2 should emit rewritten text"
    );
}

#[test]
fn worker_second_request_cancel_survives_first_request_ending() {
    let _serial = REAL_WORKER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(model) =
        require_local_llm_model("worker_second_request_cancel_survives_first_request_ending")
    else {
        return;
    };

    let mut worker = SpawnedWorker::spawn(&model);

    worker.send(&complete_req(1, "hello", 1));
    let (_, term1) = worker.read_until_terminal(PATIENCE);
    assert!(
        matches!(term1, WorkerEvent::Done { .. }),
        "request 1 must finish with Done, got {term1:?}"
    );

    // Cancel request 2 as request 1 finishes; request 1's end must never erase request 2's cancel.
    worker.send(&WorkerRequest::Cancel { id: 2 });
    worker.send(&complete_req(2, "stale draft", 32));
    let event2 = worker
        .read_event(PATIENCE)
        .expect("worker exited before cancelling request 2");
    assert!(
        matches!(event2, WorkerEvent::Cancelled),
        "request 2 must be cancelled even right after request 1 ended, got {event2:?}"
    );

    // Request 3 must still run cleanly after request 2 was cancelled.
    worker.send(&complete_req(3, "send the report on friday", 16));
    let (text3, term3) = worker.read_until_terminal(PATIENCE);
    worker.shutdown();

    assert!(
        matches!(term3, WorkerEvent::Done { .. }),
        "request 3 after cancelled request 2 must finish with Done, got {term3:?}"
    );
    assert!(
        !text3.trim().is_empty(),
        "request 3 should emit rewritten text"
    );
}

#[test]
fn worker_eof_cancels_running_completion_and_exits() {
    let _serial = REAL_WORKER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(model) = require_local_llm_model("worker_eof_cancels_running_completion_and_exits")
    else {
        return;
    };

    let mut worker = SpawnedWorker::spawn(&model);
    worker.send(&complete_req(
        1,
        "list fifty distinct fruits and describe each one in three sentences",
        256,
    ));

    // Wait until generation has actually started before closing stdin.
    let first = worker
        .read_event(PATIENCE)
        .expect("worker exited before emitting first token");
    assert!(
        matches!(first, WorkerEvent::Token { .. }),
        "expected first token before EOF, got {first:?}"
    );

    worker.close_stdin();

    let deadline = Instant::now() + PATIENCE;
    let mut saw_cancelled = false;
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .expect("worker did not exit after stdin EOF");
        match worker.read_event(remaining) {
            Some(WorkerEvent::Cancelled) => saw_cancelled = true,
            Some(WorkerEvent::Done { .. }) => {
                panic!("EOF during running 256-token completion must cancel rather than finish")
            }
            Some(_) => {}
            None => break,
        }
    }

    let exit_deadline = Instant::now() + PATIENCE;
    let status = loop {
        if let Some(status) = worker.child.try_wait().expect("try_wait") {
            break status;
        }
        assert!(
            Instant::now() < exit_deadline,
            "worker process did not exit after stdin EOF"
        );
        thread::sleep(Duration::from_millis(5));
    };
    assert!(
        saw_cancelled,
        "EOF during running completion must emit Cancelled before exiting"
    );
    assert!(
        status.success(),
        "worker must exit cleanly on EOF, got {status:?}"
    );
}

#[test]
fn real_worker_stale_cancel_after_speculative_done_does_not_cancel_final_request() {
    let _serial = REAL_WORKER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(model) = require_local_llm_model(
        "real_worker_stale_cancel_after_speculative_done_does_not_cancel_final_request",
    ) else {
        return;
    };

    let worker_bin = PathBuf::from(env!("CARGO_BIN_EXE_inflect-llm-worker"));
    let provider = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        model,
        LocalLlamaOptions {
            unload_after_idle: Some(Duration::from_secs(30)),
            context_size: 512,
            worker_binary: Some(worker_bin),
            ..LocalLlamaOptions::default()
        },
    );

    provider
        .warm(Instant::now() + PATIENCE)
        .expect("warm real worker");
    let pid1 = provider.worker_pid().expect("warm worker pid");

    // First prove the real worker actively honors Cancel mid-generation through the provider so
    // this test fails if cancel is ignored altogether.
    let active_cancel = LlmCancel::new();
    let long_req = LlmRequest {
        system_prompt: "Write a numbered list of fifty distinct fruits with one sentence each."
            .to_owned(),
        user_prompt: "Begin the list at 1 and do not stop early.".to_owned(),
        max_tokens: 256,
        temperature: 0.0,
        deadline: Instant::now() + PATIENCE,
    };
    let p_active_cancel = provider.clone();
    let active_cancel_handle = active_cancel.clone();
    let mut active_tokens = 0usize;
    let active_res = provider.complete_cancellable(&long_req, &active_cancel, &mut |_tok| {
        active_tokens += 1;
        if active_tokens == 1 {
            active_cancel_handle.cancel();
            p_active_cancel.cancel_in_flight();
        }
    });
    assert!(
        active_tokens >= 1,
        "mid-generation cancel check must observe at least one token"
    );
    assert!(
        matches!(active_res, Err(InflectError::Llm(ref msg)) if msg.contains("cancelled")),
        "real worker must cancel an in-flight multi-token request, got {active_res:?} after {active_tokens} tokens"
    );
    assert!(
        active_tokens < 256,
        "cancelled request must stop well before max_tokens=256 (saw {active_tokens})"
    );
    assert_eq!(
        provider.worker_pid(),
        Some(pid1),
        "warm real worker must survive mid-generation cancellation"
    );

    let spec_cancel = LlmCancel::new();
    let spec_req = LlmRequest {
        system_prompt: "Clean up spoken text.".to_owned(),
        user_prompt: "<transcript>\nhello\n</transcript>".to_owned(),
        max_tokens: 1,
        temperature: 0.0,
        deadline: Instant::now() + PATIENCE,
    };
    let p_cancel = provider.clone();
    let cancel_handle = spec_cancel.clone();
    let mut fired = false;
    let spec_res = provider.complete_cancellable(&spec_req, &spec_cancel, &mut |_tok| {
        if !fired {
            fired = true;
            // With max_tokens=1 the worker has left its generation loop and is emitting Done.
            // The request owner sends Cancel { id } after this callback returns, racing Done.
            cancel_handle.cancel();
            p_cancel.cancel_in_flight();
        }
    });
    assert!(fired, "speculative on_token callback must run");
    assert!(
        spec_res.is_ok(),
        "speculative 1-token request should complete with Done, got {spec_res:?}"
    );

    let final_req = LlmRequest {
        system_prompt: "Clean up spoken text.".to_owned(),
        user_prompt: "<transcript>\nsend the report on friday\n</transcript>".to_owned(),
        max_tokens: 16,
        temperature: 0.0,
        deadline: Instant::now() + PATIENCE,
    };
    let final_res = provider.complete(&final_req, &mut |_| {});
    let pid_after = provider.worker_pid();
    provider.unload();
    assert!(
        final_res.is_ok(),
        "stale cancel from finished speculative request must not cancel final request: {final_res:?}"
    );
    assert_eq!(
        pid_after,
        Some(pid1),
        "warm real worker must be reused without respawn"
    );
}
