#![cfg(unix)]

use inflect_core::{
    AppContext, AudioLevel, AudioSource, DataPaths, DeliveryOutcome, DownloadProgress,
    EngineObserver, EngineStatus, FrontApp, HistoryEntry, HotkeyBinding, HotkeyEvent,
    HotkeyEventKind, HotkeyListener, InflectError, InstalledModel, LiveText, LlmCancel,
    LlmProvider, LlmRequest, LlmResponse, ModeId, ModelCapabilities, ModelId, ModelKind,
    ModelSource, ModelSpec, PasteBehavior, PermissionKind, PermissionState, Permissions,
    ProviderConfig, ProviderId, Result, SecretRef, SecretStore, SttEngine, SttOptions, SttStream,
    TextInjector, Transcript, WarmPolicy,
};
use inflect_engine::{
    ConnectionVerdict, DiskUsage, DownloadCancel, Engine, EngineAdapters, GgufInspection,
    HuggingFaceCandidate, HuggingFaceRepo, HuggingFaceSearchResult, LlmProviderFactory,
    ModelRepository,
};
use inflect_llm::{LocalLlamaOptions, LocalLlamaProvider};
use std::collections::VecDeque;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let path = std::env::temp_dir().join(format!(
            "inflect-engine-local-cancel-{tag}-{}-{now}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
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

fn write_mock_worker(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/usr/bin/env python3\n{body}\n")).expect("write mock worker");
    let mut perms = fs::metadata(&path).expect("metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).expect("chmod +x");
    path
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

fn speech_samples(count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| ((i as f32 / 16_000.0) * 440.0 * std::f32::consts::TAU).sin() * 0.2)
        .collect()
}

#[derive(Clone)]
struct FakeAudio {
    chunks: Arc<Mutex<VecDeque<Vec<f32>>>>,
}

impl FakeAudio {
    fn new() -> Self {
        Self {
            chunks: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    fn push(&self, samples: Vec<f32>) {
        self.chunks.lock().unwrap().push_back(samples);
    }
}

impl AudioSource for FakeAudio {
    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        if let Some(chunk) = self.chunks.lock().unwrap().pop_front() {
            let n = chunk.len();
            out.extend(chunk);
            Ok(n)
        } else {
            Ok(0)
        }
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        Ok(Vec::new())
    }

    fn level(&self) -> AudioLevel {
        AudioLevel {
            rms: 0.2,
            peak: 0.4,
        }
    }
}

#[derive(Clone)]
struct FakeStt {
    loaded: Arc<AtomicBool>,
    live: Arc<Mutex<LiveText>>,
    final_text: Arc<Mutex<String>>,
}

impl FakeStt {
    fn new(final_text: &str) -> Self {
        Self {
            loaded: Arc::new(AtomicBool::new(true)),
            live: Arc::new(Mutex::new(LiveText::default())),
            final_text: Arc::new(Mutex::new(final_text.to_owned())),
        }
    }

    /// A decode made once the speaker went quiet, or `None` when speech resumed.
    fn settle(&self, text: Option<String>) {
        let mut live = self.live.lock().unwrap();
        if text.is_some() {
            live.shown.clone_from(&text);
        }
        live.settled = text;
        live.revision += 1;
    }
}

struct FakeSttStream {
    stt: FakeStt,
}

impl SttStream for FakeSttStream {
    fn feed(&mut self, _audio: &[f32]) -> Result<()> {
        Ok(())
    }

    fn live(&self) -> LiveText {
        self.stt.live.lock().unwrap().clone()
    }

    fn finish(self: Box<Self>) -> Result<Transcript> {
        Ok(Transcript {
            text: self.stt.final_text.lock().unwrap().clone(),
            segments: Vec::new(),
            language: Some("en".to_owned()),
            audio_ms: 200,
            infer_ms: 10,
        })
    }
}

impl SttEngine for FakeStt {
    fn load(&mut self, _model_path: &Path) -> Result<()> {
        self.loaded.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn unload(&mut self) {
        self.loaded.store(false, Ordering::SeqCst);
    }

    fn is_loaded(&self) -> bool {
        self.loaded.load(Ordering::SeqCst)
    }

    fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities {
            vocabulary_hints: true,
            word_timings: false,
            streaming: true,
        }
    }

    fn transcribe(&mut self, _audio: &[f32], _opts: &SttOptions) -> Result<Transcript> {
        Ok(Transcript {
            text: self.final_text.lock().unwrap().clone(),
            segments: Vec::new(),
            language: Some("en".to_owned()),
            audio_ms: 200,
            infer_ms: 10,
        })
    }

    fn start_stream(&mut self, _opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        Ok(Box::new(FakeSttStream { stt: self.clone() }))
    }
}

type HotkeyCallback = Box<dyn Fn(HotkeyEvent) + Send + Sync>;

#[derive(Clone, Default)]
struct FakeHotkey {
    callback: Arc<Mutex<Option<HotkeyCallback>>>,
}

impl FakeHotkey {
    fn emit(&self, kind: HotkeyEventKind, at_ms: u64) {
        if let Some(cb) = self.callback.lock().unwrap().as_ref() {
            cb(HotkeyEvent { kind, at_ms });
        }
    }
}

impl HotkeyListener for FakeHotkey {
    fn start(
        &mut self,
        _binding: &HotkeyBinding,
        callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        *self.callback.lock().unwrap() = Some(callback);
        Ok(())
    }

    fn update_binding(&mut self, _binding: &HotkeyBinding) -> Result<()> {
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        *self.callback.lock().unwrap() = None;
        Ok(())
    }
}

#[derive(Clone, Default)]
struct FakeInjector {
    pasted: Arc<Mutex<Vec<String>>>,
}

impl TextInjector for FakeInjector {
    fn deliver(&self, text: &str, _behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        self.pasted.lock().unwrap().push(text.to_owned());
        Ok(DeliveryOutcome::Pasted)
    }
}

struct GrantAllPermissions;

impl Permissions for GrantAllPermissions {
    fn check(&self, _kind: PermissionKind) -> PermissionState {
        PermissionState::Granted
    }

    fn request(&self, _kind: PermissionKind) -> Result<PermissionState> {
        Ok(PermissionState::Granted)
    }
}

struct FakeFrontApp;

impl FrontApp for FakeFrontApp {
    fn current(&self) -> Result<Option<AppContext>> {
        Ok(None)
    }
}

struct EmptySecrets;

impl SecretStore for EmptySecrets {
    fn get(&self, _key: &SecretRef) -> Result<Option<String>> {
        Ok(None)
    }

    fn set(&self, _key: &SecretRef, _secret: &str) -> Result<()> {
        Ok(())
    }

    fn delete(&self, _key: &SecretRef) -> Result<()> {
        Ok(())
    }
}

#[derive(Clone, Default)]
struct RecordingObserver {
    finished: Arc<Mutex<Vec<HistoryEntry>>>,
}

impl RecordingObserver {
    fn wait_finished(&self, timeout: Duration) -> Option<HistoryEntry> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(entry) = self.finished.lock().unwrap().first().cloned() {
                return Some(entry);
            }
            thread::sleep(Duration::from_millis(5));
        }
        self.finished.lock().unwrap().first().cloned()
    }
}

impl EngineObserver for RecordingObserver {
    fn on_status_changed(&self, _status: EngineStatus) {}
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, _text: String) {}
    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.finished.lock().unwrap().push(entry);
    }
    fn on_download_progress(&self, _progress: DownloadProgress) {}
    fn on_error(&self, _error: InflectError) {}
}

struct StaticModelRepo {
    installed: Vec<InstalledModel>,
}

impl StaticModelRepo {
    fn with_speech_and_llm(llm_gguf: &Path) -> Self {
        let speech_spec = ModelSpec {
            id: ModelId::new("cohere-nano"),
            kind: ModelKind::Speech,
            name: "Cohere Nano".to_owned(),
            source: ModelSource::LocalFile {
                path: PathBuf::from("/fake/cohere-nano.gguf"),
            },
            sha256: None,
            size_bytes: 1_024,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities {
                vocabulary_hints: true,
                word_timings: false,
                streaming: true,
            },
            description: None,
            recommended: true,
            benchmarks: None,
        };
        let llm_spec = ModelSpec {
            id: ModelId::new("local-test-llm"),
            kind: ModelKind::Llm,
            name: "Local Test LLM".to_owned(),
            source: ModelSource::LocalFile {
                path: llm_gguf.to_path_buf(),
            },
            sha256: None,
            size_bytes: 1_024,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: true,
            benchmarks: None,
        };
        Self {
            installed: vec![
                InstalledModel {
                    spec: speech_spec,
                    path: PathBuf::from("/fake/cohere-nano.gguf"),
                    size_bytes: 1_024,
                    sha256: None,
                    installed_at: 1_000,
                },
                InstalledModel {
                    spec: llm_spec,
                    path: llm_gguf.to_path_buf(),
                    size_bytes: 1_024,
                    sha256: None,
                    installed_at: 1_000,
                },
            ],
        }
    }
}

impl ModelRepository for StaticModelRepo {
    fn catalog(&self) -> Result<Vec<ModelSpec>> {
        Ok(self.installed.iter().map(|m| m.spec.clone()).collect())
    }

    fn list_installed(&self) -> Result<Vec<InstalledModel>> {
        Ok(self.installed.clone())
    }

    fn find_installed(&self, id: &ModelId) -> Result<Option<InstalledModel>> {
        Ok(self.installed.iter().find(|m| &m.spec.id == id).cloned())
    }

    fn pull_cancellable(
        &self,
        _id: &ModelId,
        _cancel: &DownloadCancel,
        _on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        Err(InflectError::not_implemented("pull"))
    }

    fn pull_spec(
        &self,
        _spec: &ModelSpec,
        _cancel: &DownloadCancel,
        _on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        Err(InflectError::not_implemented("pull_spec"))
    }

    fn import_local(&self, _path: &Path, _kind: Option<ModelKind>) -> Result<InstalledModel> {
        Err(InflectError::not_implemented("import_local"))
    }

    fn remove(&self, _id: &ModelId) -> Result<bool> {
        Ok(false)
    }

    fn disk_usage(&self) -> Result<DiskUsage> {
        Ok(DiskUsage::default())
    }

    fn lookup_huggingface(&self, _url_or_ref: &str) -> Result<HuggingFaceRepo> {
        Err(InflectError::not_implemented("lookup_huggingface"))
    }

    fn search_huggingface(
        &self,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<HuggingFaceSearchResult>> {
        Err(InflectError::not_implemented("search_huggingface"))
    }

    fn inspect_huggingface(&self, _candidate: &HuggingFaceCandidate) -> Result<GgufInspection> {
        Err(InflectError::not_implemented("inspect_huggingface"))
    }
}

#[derive(Default)]
struct ProviderTrace {
    cancellable_entered: AtomicBool,
    cancellable_exited: AtomicBool,
    cancellable_cancelled: AtomicBool,
    cancel_in_flight_called: AtomicBool,
}

struct ObservingLlmProvider {
    inner: Arc<LocalLlamaProvider>,
    trace: Arc<ProviderTrace>,
}

impl LlmProvider for ObservingLlmProvider {
    fn id(&self) -> &ProviderId {
        self.inner.id()
    }

    fn warm(&self, deadline: Instant) -> Result<()> {
        self.inner.warm(deadline)
    }

    fn unload(&self) {
        self.inner.unload();
    }

    fn worker_pid(&self) -> Option<u32> {
        self.inner.worker_pid()
    }

    fn is_ready_now(&self) -> bool {
        self.inner.is_ready_now()
    }

    fn is_primed_now(&self, system_prompt: &str) -> bool {
        self.inner.is_primed_now(system_prompt)
    }

    fn prime(&self, req: &LlmRequest) -> Result<()> {
        self.inner.prime(req)
    }

    fn cancel_in_flight(&self) {
        self.trace
            .cancel_in_flight_called
            .store(true, Ordering::SeqCst);
        self.inner.cancel_in_flight();
    }

    fn complete(&self, req: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        self.inner.complete(req, on_token)
    }

    fn complete_cancellable(
        &self,
        req: &LlmRequest,
        cancel: &LlmCancel,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse> {
        self.trace.cancellable_entered.store(true, Ordering::SeqCst);
        let res = self.inner.complete_cancellable(req, cancel, on_token);
        if matches!(res, Err(InflectError::Llm(ref msg)) if msg.contains("cancelled")) {
            self.trace
                .cancellable_cancelled
                .store(true, Ordering::SeqCst);
        }
        self.trace.cancellable_exited.store(true, Ordering::SeqCst);
        res
    }
}

struct RealLocalLlmFactory {
    gguf: PathBuf,
    worker_bin: PathBuf,
    created: Arc<Mutex<Option<Arc<LocalLlamaProvider>>>>,
    trace: Arc<ProviderTrace>,
}

impl LlmProviderFactory for RealLocalLlmFactory {
    fn build(
        &self,
        config: &ProviderConfig,
        _secrets: &dyn SecretStore,
        _warm: WarmPolicy,
    ) -> Result<Arc<dyn LlmProvider>> {
        let provider = Arc::new(LocalLlamaProvider::with_options(
            config.id.clone(),
            self.gguf.clone(),
            LocalLlamaOptions {
                unload_after_idle: Some(Duration::from_secs(30)),
                worker_binary: Some(self.worker_bin.clone()),
                ..LocalLlamaOptions::default()
            },
        ));
        *self.created.lock().unwrap() = Some(Arc::clone(&provider));
        Ok(Arc::new(ObservingLlmProvider {
            inner: provider,
            trace: Arc::clone(&self.trace),
        }))
    }

    fn test_connection(
        &self,
        _config: &ProviderConfig,
        _secrets: &dyn SecretStore,
        _timeout: Duration,
    ) -> ConnectionVerdict {
        ConnectionVerdict::Works
    }
}

struct TestHarness {
    engine: Engine,
    audio: FakeAudio,
    stt: FakeStt,
    hotkey: FakeHotkey,
    observer: Arc<RecordingObserver>,
    created_provider: Arc<Mutex<Option<Arc<LocalLlamaProvider>>>>,
    trace: Arc<ProviderTrace>,
}

impl TestHarness {
    fn start(tmp: &Path, gguf: &Path, worker: PathBuf, llm_timeout_ms: u32) -> Self {
        let audio = FakeAudio::new();
        let stt = FakeStt::new("send the report on friday");
        let hotkey = FakeHotkey::default();
        let injector = FakeInjector::default();
        let observer = Arc::new(RecordingObserver::default());
        let created_provider = Arc::new(Mutex::new(None));
        let trace = Arc::new(ProviderTrace::default());

        let adapters = EngineAdapters {
            audio: Box::new(audio.clone()),
            stt: Box::new(stt.clone()),
            hotkey: Box::new(hotkey.clone()),
            injector: Box::new(injector),
            permissions: Box::new(GrantAllPermissions),
            front_app: Box::new(FakeFrontApp),
            secrets: Box::new(EmptySecrets),
            llm_factory: Arc::new(RealLocalLlmFactory {
                gguf: gguf.to_path_buf(),
                worker_bin: worker,
                created: Arc::clone(&created_provider),
                trace: Arc::clone(&trace),
            }),
            models: Arc::new(StaticModelRepo::with_speech_and_llm(gguf)),
        };

        let engine =
            Engine::with_adapters(DataPaths::from_root(tmp.join("home")), adapters).expect("spawn");
        engine.set_observer(Some(observer.clone()));
        let mut settings = engine.settings();
        settings.mode = ModeId::professional();
        settings.llm_timeout_ms = llm_timeout_ms;
        engine.update_settings(settings).unwrap();
        engine.start().unwrap();

        Self {
            engine,
            audio,
            stt,
            hotkey,
            observer,
            created_provider,
            trace,
        }
    }

    fn worker_pid(&self) -> Option<u32> {
        self.created_provider
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|p| p.worker_pid())
    }

    fn is_loaded(&self) -> bool {
        self.created_provider
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|p| p.is_loaded())
    }
}

#[test]
fn early_cancel_while_waiting_on_worker_slot_does_not_block_final_rewrite() {
    let tmp = TempDir::new("slot-wait");
    let gguf = write_fake_gguf(tmp.path(), "local-test-llm.gguf");
    let prime_started = tmp.path().join("prime_started");
    let release_prime = tmp.path().join("release_prime");
    let prompts_log = tmp.path().join("prompts.log");

    let worker = write_mock_worker(
        tmp.path(),
        "gated-prime-worker",
        &format!(
            r#"
import json, os, pathlib, queue, sys, threading, time

prime_started = pathlib.Path({prime_started:?})
release_prime = pathlib.Path({release_prime:?})
prompts_log = pathlib.Path({prompts_log:?})
cancelled_up_to = 0
cancel_lock = threading.Lock()
cmds = queue.Queue()
pid = os.getpid()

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
    if msg.get("cmd") != "complete":
        continue
    req_id = int(msg["id"])
    user_prompt = msg["user_prompt"]
    with prompts_log.open("a") as f:
        f.write(json.dumps({{"pid": pid, "id": req_id, "max_tokens": msg["max_tokens"], "user_prompt": user_prompt}}) + "\n")
    if msg["max_tokens"] == 1:
        tmp_path = prime_started.with_suffix(".tmp")
        tmp_path.write_text(str(pid))
        os.replace(tmp_path, prime_started)
        deadline = time.monotonic() + 10.0
        while time.monotonic() < deadline and not release_prime.exists():
            time.sleep(0.005)
        print(json.dumps({{"type": "token", "text": "."}}), flush=True)
        print(json.dumps({{"type": "done", "infer_ms": 5, "prompt_tokens": 5, "completion_tokens": 1}}), flush=True)
    elif "stale speculative draft" in user_prompt:
        deadline = time.monotonic() + 5.0
        while time.monotonic() < deadline:
            with cancel_lock:
                if cancelled_up_to >= req_id:
                    print(json.dumps({{"type": "cancelled"}}), flush=True)
                    break
            time.sleep(0.005)
        else:
            print(json.dumps({{"type": "token", "text": "Stale speculative draft."}}), flush=True)
            print(json.dumps({{"type": "done", "infer_ms": 5000, "prompt_tokens": 5, "completion_tokens": 3}}), flush=True)
    else:
        print(json.dumps({{"type": "token", "text": "Send the report on Friday."}}), flush=True)
        print(json.dumps({{"type": "done", "infer_ms": 5, "prompt_tokens": 5, "completion_tokens": 5}}), flush=True)
"#,
            prime_started = prime_started.to_string_lossy(),
            release_prime = release_prime.to_string_lossy(),
            prompts_log = prompts_log.to_string_lossy(),
        ),
    );

    let harness = TestHarness::start(tmp.path(), &gguf, worker, 5_000);

    harness.audio.push(speech_samples(3_200));
    harness.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(
        wait_for_file(&prime_started, Duration::from_secs(5)),
        "expected prime to acquire and hold the local worker slot"
    );
    let pid1 = harness.worker_pid().expect("warm worker pid during prime");

    // Emit speculative text while prime still owns the worker slot.
    harness
        .stt
        .settle(Some("stale speculative draft".to_owned()));
    assert!(
        wait_until(Duration::from_secs(5), || {
            harness.trace.cancellable_entered.load(Ordering::SeqCst)
        }),
        "speculative rewrite must enter complete_cancellable while prime holds the slot"
    );
    assert!(
        !harness.trace.cancellable_exited.load(Ordering::SeqCst),
        "speculative rewrite must stay blocked while prime holds the worker slot"
    );

    // Release while prime still owns the slot. Do not release prime until the queued speculative
    // request has exited with a cancellation error, proving it woke from the slot wait rather than
    // waiting for prime to finish or hitting the 5s deadline.
    harness.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(
        wait_until(Duration::from_secs(5), || {
            harness.trace.cancel_in_flight_called.load(Ordering::SeqCst)
        }),
        "release must trigger cancel_in_flight before prime finishes"
    );
    assert!(
        wait_until(Duration::from_secs(2), || {
            harness.trace.cancellable_exited.load(Ordering::SeqCst)
        }),
        "cancelled speculative request waiting on the busy slot must exit before prime releases the slot"
    );
    assert!(
        harness.trace.cancellable_cancelled.load(Ordering::SeqCst),
        "queued speculative request must end with a cancelled error, not a deadline timeout"
    );
    fs::write(&release_prime, "1").expect("release prime gate");

    let entry = harness
        .observer
        .wait_finished(Duration::from_secs(5))
        .expect("dictation must finish");
    let pid_after = harness.worker_pid();

    harness.engine.shutdown().unwrap();

    let logged = fs::read_to_string(&prompts_log).unwrap_or_default();
    assert_eq!(
        entry.final_text, "Send the report on Friday.",
        "final rewrite should meet its deadline instead of falling back to rules (helper saw:\n{logged})"
    );
    assert!(
        !logged.contains("stale speculative draft"),
        "cancelled speculative prompt should never be sent to the helper; helper saw:\n{logged}"
    );
    assert_eq!(
        pid_after,
        Some(pid1),
        "warm worker must be reused for the final rewrite"
    );
}

#[test]
fn early_cancel_while_waiting_for_helper_ready_does_not_block_final_rewrite() {
    let tmp = TempDir::new("spawn-wait");
    let gguf = write_fake_gguf(tmp.path(), "local-test-llm.gguf");
    let primed_marker = tmp.path().join("primed");
    let spawn2_started = tmp.path().join("spawn2_started");
    let release_ready = tmp.path().join("release_ready");
    let prompts_log = tmp.path().join("prompts.log");

    // First spawn handles key-down warm/prime quickly and exits so the speculative request itself
    // triggers the second spawn, which waits on release_ready before emitting ready.
    let worker = write_mock_worker(
        tmp.path(),
        "gated-ready-worker",
        &format!(
            r#"
import json, os, pathlib, queue, sys, threading, time

primed_marker = pathlib.Path({primed_marker:?})
spawn2_started = pathlib.Path({spawn2_started:?})
release_ready = pathlib.Path({release_ready:?})
prompts_log = pathlib.Path({prompts_log:?})
pid = os.getpid()

if not primed_marker.exists():
    print(json.dumps({{"type": "ready", "load_ms": 1}}), flush=True)
    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        msg = json.loads(line)
        if msg.get("cmd") == "complete" and msg["max_tokens"] == 1:
            print(json.dumps({{"type": "token", "text": "."}}), flush=True)
            print(json.dumps({{"type": "done", "infer_ms": 1, "prompt_tokens": 5, "completion_tokens": 1}}), flush=True)
            tmp_path = primed_marker.with_suffix(".tmp")
            tmp_path.write_text(str(pid))
            os.replace(tmp_path, primed_marker)
            sys.exit(0)
        if msg.get("cmd") == "shutdown":
            sys.exit(0)
else:
    tmp_path = spawn2_started.with_suffix(".tmp")
    tmp_path.write_text(str(pid))
    os.replace(tmp_path, spawn2_started)
    deadline = time.monotonic() + 10.0
    while time.monotonic() < deadline and not release_ready.exists():
        time.sleep(0.005)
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
        if msg.get("cmd") != "complete":
            continue
        req_id = int(msg["id"])
        user_prompt = msg["user_prompt"]
        with prompts_log.open("a") as f:
            f.write(json.dumps({{"pid": pid, "id": req_id, "max_tokens": msg["max_tokens"], "user_prompt": user_prompt}}) + "\n")
        if "stale speculative draft" in user_prompt:
            deadline = time.monotonic() + 5.0
            while time.monotonic() < deadline:
                with cancel_lock:
                    if cancelled_up_to >= req_id:
                        print(json.dumps({{"type": "cancelled"}}), flush=True)
                        break
                time.sleep(0.005)
            else:
                print(json.dumps({{"type": "token", "text": "Stale speculative draft."}}), flush=True)
                print(json.dumps({{"type": "done", "infer_ms": 5000, "prompt_tokens": 5, "completion_tokens": 3}}), flush=True)
        else:
            print(json.dumps({{"type": "token", "text": "Send the report on Friday."}}), flush=True)
            print(json.dumps({{"type": "done", "infer_ms": 5, "prompt_tokens": 5, "completion_tokens": 5}}), flush=True)
"#,
            primed_marker = primed_marker.to_string_lossy(),
            spawn2_started = spawn2_started.to_string_lossy(),
            release_ready = release_ready.to_string_lossy(),
            prompts_log = prompts_log.to_string_lossy(),
        ),
    );

    let harness = TestHarness::start(tmp.path(), &gguf, worker, 2_000);

    harness.audio.push(speech_samples(3_200));
    harness.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(
        wait_for_file(&primed_marker, Duration::from_secs(5)),
        "expected initial warm/prime worker to finish and exit"
    );
    assert!(
        wait_until(Duration::from_secs(5), || !harness.is_loaded()),
        "initial warm/prime worker must exit before speculative rewrite spawns replacement"
    );

    harness
        .stt
        .settle(Some("stale speculative draft".to_owned()));
    assert!(
        wait_for_file(&spawn2_started, Duration::from_secs(5)),
        "expected speculative rewrite to enter WorkerProcess::spawn"
    );
    assert!(
        harness.trace.cancellable_entered.load(Ordering::SeqCst),
        "speculative rewrite must have entered complete_cancellable"
    );
    let pid2: u32 = fs::read_to_string(&spawn2_started)
        .expect("read spawn2 pid")
        .trim()
        .parse()
        .expect("parse spawn2 pid");

    // Release while the helper is still starting up before Ready is emitted.
    harness.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(
        wait_until(Duration::from_secs(5), || {
            harness.trace.cancel_in_flight_called.load(Ordering::SeqCst)
        }),
        "release must trigger cancel_in_flight while helper is still starting"
    );
    fs::write(&release_ready, "1").expect("release ready gate");

    let entry = harness
        .observer
        .wait_finished(Duration::from_secs(5))
        .expect("dictation must finish");
    let pid_after = harness.worker_pid();

    harness.engine.shutdown().unwrap();

    let logged = fs::read_to_string(&prompts_log).unwrap_or_default();
    assert_eq!(
        entry.final_text, "Send the report on Friday.",
        "final rewrite should meet its deadline instead of falling back to rules (helper saw:\n{logged})"
    );
    assert!(
        !logged.contains("stale speculative draft"),
        "cancelled speculative prompt should never be sent to the helper; helper saw:\n{logged}"
    );
    assert_eq!(
        pid_after,
        Some(pid2),
        "warm helper spawned during speculation must be preserved and reused for the final rewrite"
    );
}

#[test]
fn early_cancel_during_blocked_request_write_does_not_block_final_rewrite() {
    let tmp = TempDir::new("cancel-during-write");
    let gguf = write_fake_gguf(tmp.path(), "local-test-llm.gguf");

    // The first helper answers the prime, reads one byte of the speculative request and then
    // stops reading, so the owner's write of the large request blocks on a full pipe.
    // The replacement helper answers the final request.
    let worker = write_mock_worker(
        tmp.path(),
        "stalled-reader-worker",
        r#"
import json, os, pathlib, signal, sys
here = pathlib.Path(__file__).parent
def mark(name):
    (here / name).write_text("ok")
def emit(**event):
    print(json.dumps(event), flush=True)
emit(type="ready", load_ms=1)
if not (here / "write_blocked").exists():
    prime = json.loads(sys.stdin.readline())
    assert prime["max_tokens"] == 1
    emit(type="done", infer_ms=1)
    mark("primed")
    assert os.read(0, 1) == b"{"
    mark("write_blocked")
    signal.pause()
else:
    for line in sys.stdin:
        if json.loads(line)["cmd"] == "shutdown":
            break
        mark("final_reached_helper")
        emit(type="token", text="Send the report on Friday.")
        emit(type="done", infer_ms=1)
"#,
    );

    let harness = TestHarness::start(tmp.path(), &gguf, worker, 6_000);
    harness.audio.push(speech_samples(3_200));
    harness.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(
        wait_for_file(&tmp.path().join("primed"), Duration::from_secs(5)),
        "helper must answer the prime"
    );

    // A speculative request far larger than the pipe buffer.
    harness.stt.settle(Some("a".repeat(256 * 1024)));
    assert!(
        wait_for_file(&tmp.path().join("write_blocked"), Duration::from_secs(5)),
        "helper must start reading the speculative request and then stall"
    );

    // The final request gets a deadline well inside the stalled speculative request's.
    let mut settings = harness.engine.settings();
    settings.llm_timeout_ms = 1_500;
    harness.engine.update_settings(settings).unwrap();

    harness.hotkey.emit(HotkeyEventKind::Up, 200);
    let entry = harness
        .observer
        .wait_finished(Duration::from_secs(5))
        .expect("dictation must finish");
    let speculative_exited = harness.trace.cancellable_exited.load(Ordering::SeqCst);
    let final_reached_helper = tmp.path().join("final_reached_helper").exists();
    harness.engine.shutdown().unwrap();

    assert!(
        speculative_exited,
        "cancelled speculative request must leave its blocked write before the final rewrite's deadline"
    );
    assert!(final_reached_helper, "final request must reach a helper");
    assert_eq!(entry.final_text, "Send the report on Friday.");
}

struct ScriptedCall {
    started_tx: mpsc::Sender<()>,
    release_rx: mpsc::Receiver<()>,
    response: Result<String>,
}

struct ScriptedAheadProvider {
    id: ProviderId,
    calls: Mutex<VecDeque<ScriptedCall>>,
    cancels: Mutex<Vec<LlmCancel>>,
    cancellable_calls: AtomicUsize,
    plain_complete_calls: AtomicUsize,
}

impl ScriptedAheadProvider {
    fn new(id: ProviderId, calls: Vec<ScriptedCall>) -> Self {
        Self {
            id,
            calls: Mutex::new(VecDeque::from(calls)),
            cancels: Mutex::new(Vec::new()),
            cancellable_calls: AtomicUsize::new(0),
            plain_complete_calls: AtomicUsize::new(0),
        }
    }

    fn cancel_at(&self, index: usize) -> Option<LlmCancel> {
        self.cancels.lock().unwrap().get(index).cloned()
    }
}

impl LlmProvider for ScriptedAheadProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn complete(&self, _req: &LlmRequest, _on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        self.plain_complete_calls.fetch_add(1, Ordering::SeqCst);
        Ok(LlmResponse {
            text: "Send the report on Friday?".to_owned(),
            infer_ms: 5,
            prompt_tokens: Some(4),
            completion_tokens: Some(5),
        })
    }

    fn complete_cancellable(
        &self,
        _req: &LlmRequest,
        cancel: &LlmCancel,
        _on_token: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse> {
        self.cancellable_calls.fetch_add(1, Ordering::SeqCst);
        self.cancels.lock().unwrap().push(cancel.clone());
        let call = self
            .calls
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected extra complete_cancellable call");
        let _ = call.started_tx.send(());
        let _ = call.release_rx.recv_timeout(Duration::from_secs(10));
        call.response.map(|text| LlmResponse {
            text,
            infer_ms: 5,
            prompt_tokens: Some(4),
            completion_tokens: Some(5),
        })
    }
}

struct ScriptedLlmFactory {
    provider: Arc<ScriptedAheadProvider>,
}

impl LlmProviderFactory for ScriptedLlmFactory {
    fn build(
        &self,
        _config: &ProviderConfig,
        _secrets: &dyn SecretStore,
        _warm: WarmPolicy,
    ) -> Result<Arc<dyn LlmProvider>> {
        Ok(Arc::clone(&self.provider) as Arc<dyn LlmProvider>)
    }

    fn test_connection(
        &self,
        _config: &ProviderConfig,
        _secrets: &dyn SecretStore,
        _timeout: Duration,
    ) -> ConnectionVerdict {
        ConnectionVerdict::Works
    }
}

fn start_scripted_engine(
    tmp: &Path,
    gguf: &Path,
    provider: Arc<ScriptedAheadProvider>,
) -> (
    Engine,
    FakeAudio,
    FakeStt,
    FakeHotkey,
    Arc<RecordingObserver>,
) {
    let audio = FakeAudio::new();
    let stt = FakeStt::new("send the report on friday");
    let hotkey = FakeHotkey::default();
    let injector = FakeInjector::default();
    let observer = Arc::new(RecordingObserver::default());

    let adapters = EngineAdapters {
        audio: Box::new(audio.clone()),
        stt: Box::new(stt.clone()),
        hotkey: Box::new(hotkey.clone()),
        injector: Box::new(injector),
        permissions: Box::new(GrantAllPermissions),
        front_app: Box::new(FakeFrontApp),
        secrets: Box::new(EmptySecrets),
        llm_factory: Arc::new(ScriptedLlmFactory { provider }),
        models: Arc::new(StaticModelRepo::with_speech_and_llm(gguf)),
    };

    let engine =
        Engine::with_adapters(DataPaths::from_root(tmp.join("home")), adapters).expect("spawn");
    engine.set_observer(Some(observer.clone()));
    let mut settings = engine.settings();
    settings.mode = ModeId::professional();
    settings.llm_timeout_ms = 5_000;
    engine.update_settings(settings).unwrap();
    engine.start().unwrap();
    (engine, audio, stt, hotkey, observer)
}

#[test]
fn stale_cancelled_speculation_result_does_not_replace_current_speculation() {
    let tmp = TempDir::new("stale-ahead-result");
    let gguf = write_fake_gguf(tmp.path(), "local-test-llm.gguf");

    let (a_started_tx, a_started_rx) = mpsc::channel();
    let (a_release_tx, a_release_rx) = mpsc::channel();
    let (b_started_tx, b_started_rx) = mpsc::channel();
    let (b_release_tx, b_release_rx) = mpsc::channel();

    let provider = Arc::new(ScriptedAheadProvider::new(
        ProviderId::new("local"),
        vec![
            ScriptedCall {
                started_tx: a_started_tx,
                release_rx: a_release_rx,
                response: Ok("Send the report on Friday!".to_owned()),
            },
            ScriptedCall {
                started_tx: b_started_tx,
                release_rx: b_release_rx,
                response: Ok("Send the report on Friday.".to_owned()),
            },
        ],
    ));
    let (engine, audio, stt, hotkey, observer) =
        start_scripted_engine(tmp.path(), &gguf, Arc::clone(&provider));

    audio.push(speech_samples(3_200));
    hotkey.emit(HotkeyEventKind::Down, 100);

    // 1. Speculation A starts for "send the report on friday".
    stt.settle(Some("send the report on friday".to_owned()));
    a_started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("speculation A must start");

    // 2. Speech resumes -> engine cancels A.
    stt.settle(None);
    assert!(
        wait_until(Duration::from_secs(5), || {
            provider.cancel_at(0).is_some_and(|c| c.is_cancelled())
        }),
        "engine must cancel speculation A when ahead text clears"
    );

    // 3. Transcript returns to the same text -> engine starts speculation B.
    stt.settle(Some("send the report on friday".to_owned()));
    b_started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("speculation B must start");

    // 4. Release stale A while B is still in flight; wait until A's thread drops its provider
    //    ref (after sending AheadPolishDone) and the engine processes its FIFO queue.
    let refs_with_a = Arc::strong_count(&provider);
    let _ = a_release_tx.send(());
    assert!(
        wait_until(Duration::from_secs(5), || {
            Arc::strong_count(&provider) < refs_with_a
        }),
        "speculation A thread must finish sending AheadPolishDone"
    );
    let _ = engine.status();

    // 5. Release key and let B complete. B's text must be delivered, never stale A's text.
    hotkey.emit(HotkeyEventKind::Up, 200);
    let _ = b_release_tx.send(());

    let entry = observer
        .wait_finished(Duration::from_secs(5))
        .expect("dictation must finish");
    engine.shutdown().unwrap();

    assert_eq!(
        entry.final_text, "Send the report on Friday.",
        "stale cancelled speculation A must not replace current speculation B"
    );
    assert_eq!(provider.cancellable_calls.load(Ordering::SeqCst), 2);
    assert_eq!(provider.plain_complete_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn stale_cancelled_speculation_error_does_not_replace_current_speculation() {
    let tmp = TempDir::new("stale-ahead-error");
    let gguf = write_fake_gguf(tmp.path(), "local-test-llm.gguf");

    let (a_started_tx, a_started_rx) = mpsc::channel();
    let (a_release_tx, a_release_rx) = mpsc::channel();
    let (b_started_tx, b_started_rx) = mpsc::channel();
    let (b_release_tx, b_release_rx) = mpsc::channel();

    let provider = Arc::new(ScriptedAheadProvider::new(
        ProviderId::new("local"),
        vec![
            ScriptedCall {
                started_tx: a_started_tx,
                release_rx: a_release_rx,
                response: Err(InflectError::Llm("stale A failure".to_owned())),
            },
            ScriptedCall {
                started_tx: b_started_tx,
                release_rx: b_release_rx,
                response: Ok("Send the report on Friday.".to_owned()),
            },
        ],
    ));
    let (engine, audio, stt, hotkey, observer) =
        start_scripted_engine(tmp.path(), &gguf, Arc::clone(&provider));

    audio.push(speech_samples(3_200));
    hotkey.emit(HotkeyEventKind::Down, 100);

    stt.settle(Some("send the report on friday".to_owned()));
    a_started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("speculation A must start");

    stt.settle(None);
    assert!(
        wait_until(Duration::from_secs(5), || {
            provider.cancel_at(0).is_some_and(|c| c.is_cancelled())
        }),
        "engine must cancel speculation A when ahead text clears"
    );

    stt.settle(Some("send the report on friday".to_owned()));
    b_started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("speculation B must start");

    // Promote B into PendingPolish before releasing stale A's error.
    hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(
        wait_until(Duration::from_secs(5), || {
            engine.status() == EngineStatus::Polishing
        }),
        "engine must promote speculation B into Polishing"
    );

    let refs_with_a = Arc::strong_count(&provider);
    let _ = a_release_tx.send(());
    assert!(
        wait_until(Duration::from_secs(5), || {
            Arc::strong_count(&provider) < refs_with_a
        }),
        "speculation A thread must finish sending AheadPolishDone"
    );
    let _ = engine.status();

    let _ = b_release_tx.send(());

    let entry = observer
        .wait_finished(Duration::from_secs(5))
        .expect("dictation must finish");
    engine.shutdown().unwrap();

    assert_eq!(
        entry.final_text, "Send the report on Friday.",
        "stale error from cancelled speculation A must not replace promoted speculation B"
    );
    assert_eq!(provider.cancellable_calls.load(Ordering::SeqCst), 2);
    assert_eq!(provider.plain_complete_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn professional_clean_candidate_professional_keeps_same_helper_pid() {
    let tmp = TempDir::new("pro-clean-pro-pid");
    let gguf = write_fake_gguf(tmp.path(), "local-test-llm.gguf");
    let worker = write_mock_worker(
        tmp.path(),
        "pro-clean-worker",
        r#"
import json, select, sys, time

print(json.dumps({"type": "ready", "load_ms": 1}), flush=True)
clean_calls = 0

for line in sys.stdin:
    req = json.loads(line)
    cmd = req.get("cmd")
    if cmd == "shutdown":
        break
    if cmd != "complete":
        continue
    req_id = req["id"]
    user_prompt = req.get("user_prompt", "")
    max_tokens = req.get("max_tokens", 64)
    # Prime request (max_tokens == 1): answer quickly.
    if max_tokens == 1:
        print(json.dumps({"type": "token", "text": " "}), flush=True)
        print(json.dumps({"type": "done", "infer_ms": 5}), flush=True)
        continue
    # Clean candidate request: simulate a slow pass that exceeds the 200 ms cap and honors Cancel.
    if "remove those bash those rules" in user_prompt.lower():
        clean_calls += 1
        deadline = time.monotonic() + 1.5
        cancelled = False
        while time.monotonic() < deadline:
            r, _, _ = select.select([sys.stdin], [], [], 0.01)
            if r:
                ctrl = sys.stdin.readline()
                if not ctrl:
                    break
                ev = json.loads(ctrl)
                if ev.get("cmd") == "cancel" and ev.get("id") == req_id:
                    print(json.dumps({"type": "cancelled"}), flush=True)
                    cancelled = True
                    break
                if ev.get("cmd") == "shutdown":
                    sys.exit(0)
        if not cancelled:
            print(json.dumps({"type": "token", "text": "Remove those rules that we set as well"}), flush=True)
            print(json.dumps({"type": "done", "infer_ms": 50}), flush=True)
        continue
    # Professional request: answer quickly.
    print(json.dumps({"type": "token", "text": "Send the report on Friday."}), flush=True)
    print(json.dumps({"type": "done", "infer_ms": 12}), flush=True)
"#,
    );

    let harness = TestHarness::start(tmp.path(), &gguf, worker, 2_500);

    // 1. Professional runs and starts the helper process.
    let pro1 = harness
        .engine
        .polish_text(
            "send the report on friday",
            Some(&ModeId::professional()),
            Some(2_500),
        )
        .unwrap();
    assert!(pro1.used_llm);
    let pid1 = harness
        .engine
        .helper_pids()
        .llm_worker
        .expect("helper pid after Professional #1");

    // 2. Clean with a candidate right after Professional: helper is primed with Professional's
    //    prompt, not Clean's, so Clean returns rules immediately (0 ms wait) and primes Clean in
    //    the background without killing or reloading the helper.
    let t_unprimed = Instant::now();
    let clean1 = harness
        .engine
        .polish_text(
            "remove those bash those rules that we set as well",
            Some(&ModeId::clean()),
            Some(2_500),
        )
        .unwrap();
    assert!(!clean1.used_llm);
    assert_eq!(
        clean1.final_text,
        "Remove those bash those rules that we set as well"
    );
    assert!(
        t_unprimed.elapsed() < Duration::from_millis(100),
        "Clean right after Professional must not wait: {:?}",
        t_unprimed.elapsed()
    );
    let pid2 = harness
        .engine
        .helper_pids()
        .llm_worker
        .expect("helper pid after Clean #1");
    assert_eq!(
        pid2, pid1,
        "Clean right after Professional must keep helper PID"
    );

    // Wait for Clean's background prime to complete on the same helper.
    let clean_sys = inflect_text::build_clean_false_start_prompt("").system;
    assert!(
        wait_until(Duration::from_secs(3), || {
            harness
                .created_provider
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|p| p.is_primed_now(&clean_sys))
        }),
        "background prime should prime Clean instructions on the same helper"
    );
    assert_eq!(harness.engine.helper_pids().llm_worker, Some(pid1));

    // 3. Clean candidate while primed hits the 200 ms cap: cooperative cancel returns rules
    //    promptly and leaves the helper alive with the exact same PID.
    let t_cap = Instant::now();
    let clean2 = harness
        .engine
        .polish_text(
            "remove those bash those rules that we set as well",
            Some(&ModeId::clean()),
            Some(2_500),
        )
        .unwrap();
    assert!(!clean2.used_llm);
    assert_eq!(
        clean2.final_text,
        "Remove those bash those rules that we set as well"
    );
    assert!(
        t_cap.elapsed() < Duration::from_millis(500),
        "Clean cap exceeded 500 ms: {:?}",
        t_cap.elapsed()
    );
    assert!(
        wait_until(Duration::from_secs(2), || {
            harness.trace.cancellable_cancelled.load(Ordering::SeqCst)
        }),
        "helper must finish cooperative cancellation cleanly"
    );
    let pid3 = harness
        .engine
        .helper_pids()
        .llm_worker
        .expect("helper pid must survive Clean 200 ms cap");
    assert_eq!(pid3, pid1, "hitting Clean 200 ms cap must NOT kill helper");

    // 4. Professional runs again on the exact same helper PID (no model reload).
    let pro2 = harness
        .engine
        .polish_text(
            "send the report on friday",
            Some(&ModeId::professional()),
            Some(2_500),
        )
        .unwrap();
    assert!(pro2.used_llm);
    let pid4 = harness
        .engine
        .helper_pids()
        .llm_worker
        .expect("helper pid after Professional #2");
    assert_eq!(
        pid4, pid1,
        "Professional #2 must reuse the exact same helper PID"
    );

    harness.engine.shutdown().unwrap();
}
