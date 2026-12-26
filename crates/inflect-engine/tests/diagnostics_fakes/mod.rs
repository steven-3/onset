use inflect_core::{
    AppContext, AudioLevel, AudioSource, DataPaths, DeliveryOutcome, DownloadPhase,
    DownloadProgress, EngineObserver, EngineStatus, FrontApp, HistoryEntry, HotkeyBinding,
    HotkeyEvent, HotkeyEventKind, HotkeyListener, HotkeyTapHooks, HotkeyTapKind, HotkeyTapStats,
    HotkeyTimestampUnit, InflectError, InstalledModel, LlmProvider, ModelCapabilities, ModelId,
    ModelKind, ModelSource, ModelSpec, PasteBehavior, PermissionKind, PermissionState, Permissions,
    ProviderConfig, Result, SecretRef, SecretStore, SttEngine, SttOptions, SttStream, TextInjector,
    Transcript, WarmPolicy,
};
use inflect_engine::{
    ConnectionVerdict, DiskUsage, DownloadCancel, GgufInspection, HuggingFaceCandidate,
    HuggingFaceRepo, HuggingFaceSearchResult, LlmProviderFactory, ModelRepository,
    RealModelRepository,
};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

pub fn temp_paths(label: &str) -> DataPaths {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "inflect-diag-{label}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    DataPaths::from_root(dir)
}

pub fn speech_samples(count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| ((i as f32 / 16_000.0) * 440.0 * std::f32::consts::TAU).sin() * 0.2)
        .collect()
}

#[derive(Debug)]
pub struct ParsedLogLine {
    pub event: String,
    pub fields: HashMap<String, String>,
}

pub fn parse_log_lines(log_text: &str) -> Vec<ParsedLogLine> {
    log_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(parse_log_line)
        .collect()
}

fn parse_log_line(line: &str) -> ParsedLogLine {
    let (ts, rest) = line
        .split_once(' ')
        .unwrap_or_else(|| panic!("log line missing timestamp separator: {line}"));
    assert!(
        ts.ends_with('Z') && ts.contains('T') && ts.len() == 24,
        "malformed UTC timestamp in log line: {line}"
    );
    let mut fields = HashMap::new();
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' && bytes[i] != b' ' {
            i += 1;
        }
        assert!(
            i < bytes.len() && bytes[i] == b'=',
            "expected key=value pair in log line: {line}"
        );
        let key = &rest[key_start..i];
        i += 1;
        let val = if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            assert!(
                i < bytes.len() && bytes[i] == b'"',
                "unterminated quoted value in log line: {line}"
            );
            let s = &rest[val_start..i];
            i += 1;
            s.to_owned()
        } else {
            let val_start = i;
            while i < bytes.len() && bytes[i] != b' ' {
                i += 1;
            }
            rest[val_start..i].to_owned()
        };
        fields.insert(key.to_owned(), val);
    }
    let event = fields
        .get("event")
        .cloned()
        .unwrap_or_else(|| panic!("log line missing event field: {line}"));
    ParsedLogLine { event, fields }
}

#[derive(Clone)]
pub struct FakePermissions {
    states: Arc<Mutex<HashMap<PermissionKind, PermissionState>>>,
    pub post_events: Arc<AtomicBool>,
    pub secure_input: Arc<AtomicBool>,
    asked: Arc<Mutex<Vec<&'static str>>>,
}

impl FakePermissions {
    pub fn new() -> Self {
        let mut map = HashMap::new();
        map.insert(PermissionKind::Microphone, PermissionState::Granted);
        map.insert(PermissionKind::Accessibility, PermissionState::Denied);
        map.insert(PermissionKind::InputMonitoring, PermissionState::Denied);
        Self {
            states: Arc::new(Mutex::new(map)),
            post_events: Arc::new(AtomicBool::new(false)),
            secure_input: Arc::new(AtomicBool::new(false)),
            asked: Arc::default(),
        }
    }

    /// Every question put to macOS since the last call, in order.
    pub fn take_asked(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }

    pub fn set(&self, kind: PermissionKind, state: PermissionState) {
        self.states.lock().unwrap().insert(kind, state);
    }
}

impl Permissions for FakePermissions {
    fn check(&self, kind: PermissionKind) -> PermissionState {
        self.asked.lock().unwrap().push(match kind {
            PermissionKind::Microphone => "microphone",
            PermissionKind::Accessibility => "accessibility",
            PermissionKind::InputMonitoring => "input monitoring",
        });
        *self
            .states
            .lock()
            .unwrap()
            .get(&kind)
            .unwrap_or(&PermissionState::NotDetermined)
    }

    fn request(&self, kind: PermissionKind) -> Result<PermissionState> {
        self.set(kind, PermissionState::Granted);
        Ok(PermissionState::Granted)
    }

    fn can_post_events(&self) -> bool {
        self.asked.lock().unwrap().push("post events");
        self.post_events.load(Ordering::Relaxed)
    }

    fn is_secure_keyboard_input_enabled(&self) -> bool {
        self.secure_input.load(Ordering::Relaxed)
    }
}

type HotkeyCb = Box<dyn Fn(HotkeyEvent) + Send + Sync>;

#[derive(Clone)]
pub struct FakeHotkey {
    pub fail_start: Arc<Mutex<Option<InflectError>>>,
    tap_kind: Arc<Mutex<HotkeyTapKind>>,
    received_event: Arc<AtomicBool>,
    reenable_count: Arc<AtomicU64>,
    callback: Arc<Mutex<Option<HotkeyCb>>>,
    hooks: Arc<Mutex<HotkeyTapHooks>>,
    started: Arc<AtomicBool>,
}

impl FakeHotkey {
    pub fn new(tap_kind: HotkeyTapKind) -> Self {
        Self {
            fail_start: Arc::new(Mutex::new(None)),
            tap_kind: Arc::new(Mutex::new(tap_kind)),
            received_event: Arc::new(AtomicBool::new(false)),
            reenable_count: Arc::new(AtomicU64::new(0)),
            callback: Arc::new(Mutex::new(None)),
            hooks: Arc::new(Mutex::new(HotkeyTapHooks::default())),
            started: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Deliberately invokes `on_first_event` every time without fake-side deduplication so
    /// tests prove the engine itself deduplicates first-event log lines.
    pub fn fire_first_event_hook(&self, unit: HotkeyTimestampUnit) {
        self.received_event.store(true, Ordering::Release);
        if let Some(cb) = self.hooks.lock().unwrap().on_first_event.clone() {
            cb(*self.tap_kind.lock().unwrap(), unit);
        }
    }

    pub fn simulate_reenable(&self) {
        let count = self.reenable_count.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(cb) = self.hooks.lock().unwrap().on_reenable.clone() {
            cb(count);
        }
    }

    pub fn emit(&self, kind: HotkeyEventKind, at_ms: u64) {
        if let Some(cb) = self.callback.lock().unwrap().as_ref() {
            cb(HotkeyEvent { kind, at_ms });
        }
    }
}

impl HotkeyListener for FakeHotkey {
    fn start(&mut self, _binding: &HotkeyBinding, callback: HotkeyCb) -> Result<()> {
        if let Some(err) = self.fail_start.lock().unwrap().clone() {
            return Err(err);
        }
        self.received_event.store(false, Ordering::Release);
        self.reenable_count.store(0, Ordering::Release);
        *self.callback.lock().unwrap() = Some(callback);
        self.started.store(true, Ordering::Release);
        Ok(())
    }

    fn update_binding(&mut self, _binding: &HotkeyBinding) -> Result<()> {
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        self.started.store(false, Ordering::Release);
        *self.callback.lock().unwrap() = None;
        Ok(())
    }

    fn tap_stats(&self) -> HotkeyTapStats {
        if !self.started.load(Ordering::Acquire) {
            return HotkeyTapStats::default();
        }
        HotkeyTapStats {
            tap_kind: Some(*self.tap_kind.lock().unwrap()),
            received_event: self.received_event.load(Ordering::Acquire),
            reenable_count: self.reenable_count.load(Ordering::Relaxed),
        }
    }

    fn set_tap_hooks(&mut self, hooks: HotkeyTapHooks) {
        *self.hooks.lock().unwrap() = hooks;
    }
}

#[derive(Clone)]
pub struct FakeAudio {
    chunks: Arc<Mutex<VecDeque<Vec<f32>>>>,
}

impl FakeAudio {
    pub fn new() -> Self {
        Self {
            chunks: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub fn push(&self, samples: Vec<f32>) {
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

struct FakeStream {
    text: String,
    fed: usize,
}

impl SttStream for FakeStream {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        self.fed += audio.len();
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<Transcript> {
        Ok(Transcript {
            text: self.text,
            segments: Vec::new(),
            language: Some("en".to_owned()),
            audio_ms: ((self.fed as u64 * 1_000) / 16_000).max(250) as u32,
            infer_ms: 17,
        })
    }
}

#[derive(Clone)]
pub struct FakeStt {
    loaded: bool,
    text: String,
    verify_file_exists: bool,
    pub fail_with: Arc<Mutex<Option<InflectError>>>,
}

impl FakeStt {
    pub fn ok(text: &str) -> Self {
        Self {
            loaded: false,
            text: text.to_owned(),
            verify_file_exists: false,
            fail_with: Arc::new(Mutex::new(None)),
        }
    }

    pub fn checking_file_on_disk() -> Self {
        Self {
            loaded: false,
            text: "unused".to_owned(),
            verify_file_exists: true,
            fail_with: Arc::new(Mutex::new(None)),
        }
    }
}

impl SttEngine for FakeStt {
    fn load(&mut self, model_path: &Path) -> Result<()> {
        if let Some(err) = self.fail_with.lock().unwrap().clone() {
            return Err(err);
        }
        if self.verify_file_exists {
            fs::File::open(model_path).map_err(|err| {
                InflectError::Stt(format!(
                    "failed to open speech model '{}': {err}",
                    model_path.display()
                ))
            })?;
        }
        self.loaded = true;
        Ok(())
    }

    fn unload(&mut self) {
        self.loaded = false;
    }

    fn is_loaded(&self) -> bool {
        self.loaded
    }

    fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities {
            vocabulary_hints: true,
            word_timings: false,
            streaming: true,
        }
    }

    fn transcribe(&mut self, audio: &[f32], _opts: &SttOptions) -> Result<Transcript> {
        Ok(Transcript {
            text: self.text.clone(),
            segments: Vec::new(),
            language: Some("en".to_owned()),
            audio_ms: ((audio.len() as u64 * 1_000) / 16_000).max(250) as u32,
            infer_ms: 17,
        })
    }

    fn start_stream(&mut self, _opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        Ok(Box::new(FakeStream {
            text: self.text.clone(),
            fed: 0,
        }))
    }
}

#[derive(Clone)]
pub struct FakeInjector {
    pub mode: Arc<Mutex<Result<DeliveryOutcome>>>,
}

impl FakeInjector {
    pub fn new(mode: Result<DeliveryOutcome>) -> Self {
        Self {
            mode: Arc::new(Mutex::new(mode)),
        }
    }
}

impl TextInjector for FakeInjector {
    fn deliver(&self, _text: &str, behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        if !behavior.paste_at_cursor {
            return Ok(DeliveryOutcome::CopiedToClipboard);
        }
        self.mode.lock().unwrap().clone()
    }
}

pub struct FakeFrontApp;
impl FrontApp for FakeFrontApp {
    fn current(&self) -> Result<Option<AppContext>> {
        Ok(Some(AppContext {
            bundle_id: Some("com.apple.Notes".to_owned()),
            app_name: "Notes".to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        }))
    }
}

pub struct FakeSecrets;
impl SecretStore for FakeSecrets {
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

pub struct FakeLlmFactory;
impl LlmProviderFactory for FakeLlmFactory {
    fn build(
        &self,
        _config: &ProviderConfig,
        _secrets: &dyn SecretStore,
        _warm: WarmPolicy,
    ) -> Result<Arc<dyn LlmProvider>> {
        Err(InflectError::Llm("unused".to_owned()))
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

pub struct TestModels {
    real: RealModelRepository,
    installed: InstalledModel,
}

impl TestModels {
    pub fn at_path(paths: &DataPaths, path: PathBuf) -> Self {
        let spec = ModelSpec {
            id: ModelId::new("test-speech"),
            kind: ModelKind::Speech,
            name: "Test Speech".to_owned(),
            source: ModelSource::LocalFile { path: path.clone() },
            sha256: None,
            size_bytes: 1024,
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
        Self {
            real: RealModelRepository::new(paths.clone()),
            installed: InstalledModel {
                spec,
                path,
                size_bytes: 1024,
                sha256: None,
                installed_at: 1,
            },
        }
    }
}

impl ModelRepository for TestModels {
    fn catalog(&self) -> Result<Vec<ModelSpec>> {
        Ok(vec![self.installed.spec.clone()])
    }
    fn list_installed(&self) -> Result<Vec<InstalledModel>> {
        Ok(vec![self.installed.clone()])
    }
    fn find_installed(&self, id: &ModelId) -> Result<Option<InstalledModel>> {
        Ok((id == &self.installed.spec.id).then(|| self.installed.clone()))
    }
    fn pull_cancellable(
        &self,
        id: &ModelId,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        self.real.pull_cancellable(id, cancel, on_progress)
    }
    fn pull_spec(
        &self,
        spec: &ModelSpec,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        self.real.pull_spec(spec, cancel, on_progress)
    }
    fn import_local(&self, path: &Path, kind: Option<ModelKind>) -> Result<InstalledModel> {
        self.real.import_local(path, kind)
    }
    fn remove(&self, id: &ModelId) -> Result<bool> {
        self.real.remove(id)
    }
    fn disk_usage(&self) -> Result<DiskUsage> {
        self.real.disk_usage()
    }
    fn lookup_huggingface(&self, url_or_ref: &str) -> Result<HuggingFaceRepo> {
        self.real.lookup_huggingface(url_or_ref)
    }
    fn search_huggingface(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<HuggingFaceSearchResult>> {
        self.real.search_huggingface(query, limit)
    }
    fn inspect_huggingface(&self, candidate: &HuggingFaceCandidate) -> Result<GgufInspection> {
        self.real.inspect_huggingface(candidate)
    }
}

#[derive(Default)]
struct ObserverState {
    finished: VecDeque<HistoryEntry>,
    errors: Vec<InflectError>,
    downloads: Vec<DownloadProgress>,
    statuses: Vec<EngineStatus>,
}

#[derive(Default)]
pub struct RecordingObserver {
    state: Mutex<ObserverState>,
    cvar: Condvar,
}

impl RecordingObserver {
    fn wait_for<T>(&self, label: &str, mut pick: impl FnMut(&mut ObserverState) -> Option<T>) -> T {
        let mut guard = self.state.lock().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(val) = pick(&mut guard) {
                return val;
            }
            let now = std::time::Instant::now();
            assert!(now < deadline, "timed out waiting for {label}");
            let (next, _) = self.cvar.wait_timeout(guard, deadline - now).unwrap();
            guard = next;
        }
    }

    pub fn wait_finished(&self) -> HistoryEntry {
        self.wait_for("dictation finish", |s| s.finished.pop_front())
    }

    pub fn wait_error_count(&self, min_count: usize) {
        self.wait_for("observer errors", |s| {
            (s.errors.len() >= min_count).then_some(())
        });
    }

    pub fn wait_download_failed(&self) -> String {
        self.wait_for("download failure", |s| {
            s.downloads.iter().find_map(|p| match &p.phase {
                DownloadPhase::Failed { message } => Some(message.clone()),
                _ => None,
            })
        })
    }

    pub fn wait_status(&self, pred: impl Fn(&EngineStatus) -> bool) {
        self.wait_for("engine status", |s| {
            s.statuses.iter().any(&pred).then_some(())
        });
    }
}

impl EngineObserver for RecordingObserver {
    fn on_status_changed(&self, status: EngineStatus) {
        self.state.lock().unwrap().statuses.push(status);
        self.cvar.notify_all();
    }
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, _text: String) {}
    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.state.lock().unwrap().finished.push_back(entry);
        self.cvar.notify_all();
    }
    fn on_download_progress(&self, progress: DownloadProgress) {
        self.state.lock().unwrap().downloads.push(progress);
        self.cvar.notify_all();
    }
    fn on_error(&self, error: InflectError) {
        self.state.lock().unwrap().errors.push(error);
        self.cvar.notify_all();
    }
}

pub fn spawn_signed_redirect_failure_server() -> (String, String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test server");
    let addr = listener.local_addr().expect("local addr");
    let redirect_start_url = format!("http://{addr}/start.gguf?sig=SECRET123");
    let direct_403_url = format!("http://{addr}/direct.gguf?sig=SECRET123");
    let redirect_target = format!("http://{addr}/blob/model.gguf?sig=SECRET123&tok=REDIRECT456");

    let handle = thread::spawn(move || {
        for _ in 0..3 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut req_buf = [0u8; 2048];
            let n = stream.read(&mut req_buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&req_buf[..n]);
            if req.starts_with("GET /start.gguf") {
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {redirect_target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            } else if req.starts_with("GET /blob/model.gguf") {
                drop(stream);
            } else {
                let body = r#"{"error":"DOWNLOAD_BODY_SECRET"}"#;
                let resp = format!(
                    "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        }
    });

    (redirect_start_url, direct_403_url, handle)
}
