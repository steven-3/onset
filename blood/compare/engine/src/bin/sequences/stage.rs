//! The made-up computer of one engine: a microphone, a recognizer, language models, apps and a
//! network that do what the sequence says, and write down everything the engine asks of them.

use inflect_core::{
    AppContext, AudioDevice, AudioLevel, AudioSource, ComputerMemory, DeliveryOutcome,
    DownloadPhase, DownloadProgress, EngineObserver, EngineStatus, FrontApp, HistoryEntry,
    HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyListener, HotkeyTapCheck, HotkeyTapKind,
    InflectError, InputHolder, InstalledModel, LearnedWord, LiveText, LlmCancel, LlmProvider,
    LlmRequest, LlmResponse, MemoryPressure, ModelCapabilities, ModelId, ModelKind, ModelSource,
    ModelSpec, PasteBehavior, PermissionKind, PermissionState, Permissions, ProviderConfig,
    ProviderId, ProviderKind, Result, ScreenText, SecretField, SecretRef, SecretStore, SecretWhy,
    SttEngine, SttInterrupt, SttOptions, SttStream, StyleChoice, TextInjector, Transcript,
    WarmPolicy, WebPage, is_made_for_dictation,
};
use rust_engine::{
    ConnectionVerdict, DiskUsage, DownloadCancel, EngineAdapters, GgufInspection,
    HuggingFaceCandidate, HuggingFaceRepo, HuggingFaceSearchResult, LlmProviderFactory,
    ModelRepository,
};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How an answer of a model turns out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Good,
    Wrong,
    Fails,
    /// The helper dies with it.
    Dies,
}

type Keys = Arc<dyn Fn(HotkeyEvent) + Send + Sync>;
type Pressure = Box<dyn Fn(MemoryPressure) + Send + Sync>;

pub struct State {
    /// What the engine did, by kind, each kind in order.
    pub seen: BTreeMap<&'static str, Vec<String>>,
    /// Counts up with everything that happens here.
    pub moves: u64,
    /// How often something slow was asked for.
    pub waits: u64,
    waiting: VecDeque<u64>,
    pub chunks: VecDeque<Vec<f32>>,
    pub tail: Vec<f32>,
    pub mic_lost: bool,
    pub mic_refuses: bool,
    capturing: bool,
    pub loaded: Option<PathBuf>,
    pub load: Outcome,
    pub hears: Outcome,
    pub is_hearing_slow: bool,
    pub live: LiveText,
    /// What was said at which loudness.
    pub said: Vec<(f32, String)>,
    turn: u64,
    pub writes: Outcome,
    pub is_writing_slow: bool,
    pub writer_ready: bool,
    pub paste: Result<DeliveryOutcome>,
    pub is_pasting_slow: bool,
    pub app: Option<AppContext>,
    pub is_looking_slow: bool,
    pub before_cursor: Option<char>,
    pub screen: Option<ScreenText>,
    pub rights: HashMap<PermissionKind, PermissionState>,
    pub tap: Result<HotkeyTapCheck>,
    keys: Option<Keys>,
    pub installed: Vec<InstalledModel>,
    pub is_pull_slow: bool,
    pub is_offline: bool,
    pressure: Option<Pressure>,
    secrets: HashMap<SecretRef, String>,
    is_over: bool,
    /// Every answer comes at once.
    pub is_instant: bool,
    /// When a text was last pasted.
    pub pasted_at: Option<Instant>,
    /// What panics, once, and how often it goes well before that.
    pub trap: Option<(&'static str, u32)>,
}

#[derive(Clone)]
pub struct Stage(Arc<(Mutex<State>, Condvar)>);

fn text_of(value: &impl std::fmt::Debug) -> String {
    format!("{value:?}")
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn model(id: &str, kind: ModelKind) -> ModelSpec {
    ModelSpec {
        id: ModelId::new(id),
        kind,
        name: format!("Model {id}"),
        source: ModelSource::LocalFile { path: PathBuf::from(format!("/pretend/{id}.gguf")) },
        sha256: None,
        size_bytes: 1_024,
        license: "MIT".to_owned(),
        languages: vec!["en".to_owned()],
        capabilities: ModelCapabilities { vocabulary_hints: true, word_timings: false, streaming: true },
        description: None,
        recommended: kind == ModelKind::Llm && !id.starts_with("openwhispr"),
        benchmarks: None,
    }
}

pub fn installed(id: &str, kind: ModelKind) -> InstalledModel {
    InstalledModel {
        spec: model(id, kind),
        path: PathBuf::from(format!("/pretend/{id}.gguf")),
        size_bytes: 1_024,
        sha256: None,
        installed_at: 1_000,
    }
}

pub fn app(bundle_id: &str, name: &str, title: Option<&str>) -> AppContext {
    AppContext {
        bundle_id: Some(bundle_id.to_owned()),
        app_name: name.to_owned(),
        window_title: title.map(str::to_owned),
        is_secure_field: false,
        secret: None,
        page: None,
    }
}

pub fn password_field(mut app: AppContext, is_certain: bool) -> AppContext {
    app.is_secure_field = true;
    app.secret = Some(SecretField {
        certain: is_certain,
        why: if is_certain { SecretWhy::SaysSo } else { SecretWhy::ElementUnknown },
        holder: if is_certain { InputHolder::NotAsked } else { InputHolder::Unknown },
        role: Some("AXTextField".to_owned()),
        blocked_by: None,
    });
    app
}

pub fn page(mut app: AppContext, address: Option<&str>) -> AppContext {
    app.page = Some(WebPage::from_addresses(true, address));
    app
}

impl Stage {
    pub fn new() -> Self {
        let rights = [PermissionKind::Microphone, PermissionKind::Accessibility, PermissionKind::InputMonitoring];
        Self(Arc::new((
            Mutex::new(State {
                seen: BTreeMap::new(),
                moves: 0,
                waits: 0,
                waiting: VecDeque::new(),
                chunks: VecDeque::new(),
                tail: Vec::new(),
                mic_lost: false,
                mic_refuses: false,
                capturing: false,
                loaded: None,
                load: Outcome::Good,
                hears: Outcome::Good,
                is_hearing_slow: false,
                live: LiveText::default(),
                said: Vec::new(),
                turn: 0,
                writes: Outcome::Good,
                is_writing_slow: false,
                writer_ready: true,
                paste: Ok(DeliveryOutcome::Pasted),
                is_pasting_slow: false,
                app: Some(app("com.apple.Notes", "Notes", Some("Draft"))),
                is_looking_slow: false,
                before_cursor: None,
                screen: None,
                rights: rights.into_iter().map(|kind| (kind, PermissionState::Granted)).collect(),
                tap: Ok(HotkeyTapCheck::AlreadyEnabled),
                keys: None,
                installed: vec![
                    installed("cohere-nano", ModelKind::Speech),
                    installed("qwen2.5-1.5b-instruct-q4_k_m", ModelKind::Llm),
                ],
                is_pull_slow: false,
                is_offline: false,
                pressure: None,
                secrets: HashMap::new(),
                is_over: false,
                is_instant: false,
                pasted_at: None,
                trap: None,
            }),
            Condvar::new(),
        )))
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0.0.lock().unwrap()
    }

    /// Changes what the computer does from now on, and wakes what waits for it.
    pub fn set(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state());
        self.0.1.notify_all();
    }

    /// From now on nothing is slow, so that the engine can quit.
    pub fn end(&self) {
        self.set(|s| s.is_over = true);
    }

    fn note(&self, kind: &'static str, what: String) -> MutexGuard<'_, State> {
        let mut state = self.state();
        state.moves += 1;
        state.seen.entry(kind).or_default().push(what);
        state
    }

    /// Panics when the sequence wants a trap at `point`. In the Blood engine that traps the errand
    /// that asked.
    fn passes(&self, point: &str) {
        let mut state = self.state();
        match &mut state.trap {
            Some((at, 0)) if *at == point => {
                state.trap = None;
                state.moves += 1;
                drop(state);
                panic!("a trap at {point}");
            }
            Some((at, left)) if *at == point => *left -= 1,
            _ => {}
        }
    }

    /// What a real one would take, so that two things which start at once always end in the same order.
    fn takes(&self, ms: u64) {
        if !self.state().is_instant {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }

    /// Waits while `is_slow`, and goes on in the order in which they came.
    fn wait(&self, is_slow: impl Fn(&State) -> bool) {
        let mut state = self.state();
        if !is_slow(&state) || state.is_over {
            state.moves += 1;
            return;
        }
        state.waits += 1;
        let me = state.waiting.back().map_or(0, |last| last + 1);
        state.waiting.push_back(me);
        let mut state = self.0.1.wait_while(state, |s| !s.is_over && is_slow(s)).unwrap();
        state.waiting.retain(|it| *it != me);
        state.moves += 1;
        drop(state);
        self.takes(4 * me);
    }

    pub fn press(&self, kind: HotkeyEventKind, at_ms: u64) {
        let keys = self.state().keys.clone();
        if let Some(keys) = keys {
            keys(HotkeyEvent { kind, at_ms });
        }
    }

    pub fn memory_is(&self, pressure: MemoryPressure) {
        // Out of the lock while it runs.
        let watch = self.state().pressure.take();
        if let Some(watch) = watch {
            watch(pressure);
            self.state().pressure = Some(watch);
        }
    }

    pub fn adapters(&self) -> EngineAdapters {
        EngineAdapters {
            audio: Box::new(self.clone()),
            stt: Box::new(self.clone()),
            hotkey: Box::new(self.clone()),
            injector: Box::new(self.clone()),
            permissions: Box::new(self.clone()),
            front_app: Box::new(self.clone()),
            secrets: Box::new(self.clone()),
            llm_factory: Arc::new(self.clone()),
            models: Arc::new(self.clone()),
            memory: Box::new(self.clone()),
        }
    }
}

impl AudioSource for Stage {
    fn start(&mut self, device: Option<&str>) -> Result<()> {
        self.passes("microphone starts");
        self.takes(8);
        let mut state = self.note("microphone", format!("start {device:?}"));
        if state.mic_refuses {
            return Err(InflectError::Audio("the microphone does not open".to_owned()));
        }
        state.capturing = true;
        state.chunks.clear();
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        self.passes("microphone is read");
        let mut state = self.state();
        if !state.chunks.is_empty() {
            state.moves += 1;
            let before = out.len();
            for chunk in std::mem::take(&mut state.chunks) {
                out.extend(chunk);
            }
            return Ok(out.len() - before);
        }
        if std::mem::take(&mut state.mic_lost) {
            state.moves += 1;
            return Err(InflectError::Audio("the microphone went away".to_owned()));
        }
        Ok(0)
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        self.passes("microphone stops");
        let mut state = self.note("microphone", "stop".to_owned());
        state.capturing = false;
        state.chunks.clear();
        Ok(std::mem::take(&mut state.tail))
    }

    fn level(&self) -> AudioLevel {
        AudioLevel { rms: 0.2, peak: 0.4 }
    }

    fn list_devices(&self) -> Result<Vec<AudioDevice>> {
        Ok(vec![AudioDevice { id: "mic-1".to_owned(), name: "Built-in Mic".to_owned(), is_default: true }])
    }

    fn set_warm_policy(&mut self, policy: WarmPolicy) -> Result<()> {
        self.note("microphone", format!("warm {policy:?}"));
        Ok(())
    }

    fn disarm(&mut self) {
        self.note("microphone", "disarm".to_owned());
    }
}

struct Stream {
    stage: Stage,
    fed: usize,
    loudness: f32,
    is_finished: bool,
}

impl Stage {
    fn text_at(&self, loudness: f32) -> String {
        let state = self.state();
        let near = state.said.iter().find(|(at, _)| (at - loudness).abs() < 0.0015);
        near.map_or_else(String::new, |(_, text)| text.clone())
    }

    fn hear(&self, how: &str, samples: usize, loudness: f32) -> Result<Transcript> {
        self.passes("words are heard");
        self.wait(|s| s.is_hearing_slow);
        self.takes(10);
        let text = self.text_at(loudness);
        let mut state = self.note("recognizer", format!("{how} {samples} samples as {text:?}"));
        match state.hears {
            Outcome::Good | Outcome::Wrong => Ok(Transcript {
                text,
                segments: Vec::new(),
                language: Some("en".to_owned()),
                audio_ms: (samples as u64 * 1_000 / 16_000) as u32,
                infer_ms: 25,
            }),
            Outcome::Fails => Err(InflectError::Stt("it cannot hear that".to_owned())),
            Outcome::Dies => {
                state.loaded = None;
                Err(InflectError::Stt("STT worker timed out".to_owned()))
            }
        }
    }
}

fn peak(audio: &[f32]) -> f32 {
    audio.iter().fold(0.0, |max, x| x.abs().max(max))
}

impl SttStream for Stream {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        self.stage.passes("sound is fed");
        self.fed += audio.len();
        self.loudness = self.loudness.max(peak(audio));
        self.stage.state().moves += 1;
        Ok(())
    }

    fn listen_for(&mut self, names: &[String]) -> Result<()> {
        self.stage.note("recognizer", format!("listen for {names:?}"));
        Ok(())
    }

    fn live(&self) -> LiveText {
        self.stage.passes("live words are read");
        if self.fed == 0 { LiveText::default() } else { self.stage.state().live.clone() }
    }

    fn finish(mut self: Box<Self>) -> Result<Transcript> {
        self.is_finished = true;
        self.stage.hear("finish", self.fed, self.loudness)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if !self.is_finished {
            self.stage.note("recognizer", "drop the stream".to_owned());
        }
    }
}

impl SttEngine for Stage {
    fn load(&mut self, path: &Path) -> Result<()> {
        self.passes("the model loads");
        self.takes(25);
        let mut state = self.note("recognizer", format!("load {}", file_name(path)));
        if state.load != Outcome::Good {
            state.loaded = None;
            return Err(InflectError::Stt("the model does not load".to_owned()));
        }
        state.loaded = Some(path.to_owned());
        Ok(())
    }

    fn unload(&mut self) {
        self.note("recognizer", "unload".to_owned()).loaded = None;
    }

    fn is_loaded(&self) -> bool {
        self.state().loaded.is_some()
    }

    fn capabilities(&self) -> ModelCapabilities {
        self.passes("the loop asks what the model can");
        ModelCapabilities { vocabulary_hints: true, word_timings: false, streaming: true }
    }

    fn transcribe(&mut self, audio: &[f32], opts: &SttOptions) -> Result<Transcript> {
        self.note("recognizer", text_of(opts));
        self.hear("transcribe", audio.len(), peak(audio))
    }

    fn start_stream(&mut self, opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        self.passes("the stream opens");
        let state = self.note("recognizer", format!("stream {opts:?}"));
        if state.loaded.is_none() {
            return Err(InflectError::Stt("STT worker exited".to_owned()));
        }
        drop(state);
        Ok(Box::new(Stream { stage: self.clone(), fed: 0, loudness: 0.0, is_finished: false }))
    }

    fn warm_up(&mut self, path: &Path) -> Result<()> {
        self.note("warm-up", format!("{}", file_name(path)));
        Ok(())
    }

    fn interrupter(&self) -> Option<Arc<dyn SttInterrupt>> {
        Some(Arc::new(self.clone()))
    }

    fn transcribe_unless_interrupted(
        &mut self,
        audio: &[f32],
        opts: &SttOptions,
        turn: u64,
    ) -> Result<Option<Transcript>> {
        self.wait(|s| s.is_hearing_slow && s.turn == turn);
        if self.state().turn != turn {
            return Ok(None);
        }
        self.transcribe(audio, opts).map(Some)
    }
}

impl SttInterrupt for Stage {
    fn turn(&self) -> u64 {
        self.state().turn
    }

    fn interrupt(&self) {
        self.set(|s| s.turn += 1);
    }

    fn stop(&self) {
        self.set(|s| s.turn += 1);
    }
}

impl HotkeyListener for Stage {
    fn start(
        &mut self,
        binding: &HotkeyBinding,
        callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        self.note("shortcut", format!("start {binding:?}")).keys = Some(Arc::from(callback));
        Ok(())
    }

    fn update_binding(&mut self, binding: &HotkeyBinding) -> Result<()> {
        self.note("shortcut", format!("update {binding:?}"));
        Ok(())
    }

    fn set_paste_last(&mut self, binding: Option<&HotkeyBinding>) -> Result<()> {
        self.note("shortcut", format!("paste last {binding:?}"));
        Ok(())
    }

    fn set_talk(&mut self, binding: Option<&HotkeyBinding>) -> Result<()> {
        self.note("shortcut", format!("talk {binding:?}"));
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        let keys = self.note("shortcut", "stop".to_owned()).keys.take();
        drop(keys);
        Ok(())
    }

    fn ensure_active(&mut self) -> Result<HotkeyTapCheck> {
        self.note("shortcut", "is it active".to_owned()).tap.clone()
    }
}

impl TextInjector for Stage {
    fn deliver(&self, text: &str, behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        self.passes("the text is pasted");
        self.wait(|s| s.is_pasting_slow);
        self.takes(5);
        self.state().pasted_at = Some(Instant::now());
        let state = self.note("paste", format!("{text:?} {behavior:?}"));
        if behavior.paste_at_cursor { state.paste.clone() } else { Ok(DeliveryOutcome::CopiedToClipboard) }
    }

    fn paste_and_put_back(&self, text: &str) -> Result<DeliveryOutcome> {
        self.wait(|s| s.is_pasting_slow);
        self.note("paste", format!("again {text:?}")).paste.clone()
    }
}

impl Permissions for Stage {
    fn check(&self, kind: PermissionKind) -> PermissionState {
        self.passes("the loop checks a right");
        self.state().rights[&kind]
    }

    fn request(&self, kind: PermissionKind) -> Result<PermissionState> {
        Ok(self.note("rights", format!("request {kind:?}")).rights[&kind])
    }

    fn can_post_events(&self) -> bool {
        true
    }
}

impl FrontApp for Stage {
    fn current(&self) -> Result<Option<AppContext>> {
        self.passes("the app is looked at");
        self.wait(|s| s.is_looking_slow);
        Ok(self.state().app.clone())
    }

    fn current_and_char_before_cursor(&self) -> Result<(Option<AppContext>, Option<char>)> {
        let app = self.current()?;
        Ok((app, self.state().before_cursor))
    }

    fn account_name(&self) -> Option<String> {
        Some("Robin Hale".to_owned())
    }

    fn app_names(&self) -> Vec<String> {
        vec!["Notes".to_owned(), "Terminal".to_owned()]
    }

    fn screen_text(&self, _budget: Duration) -> Option<ScreenText> {
        self.state().screen.clone()
    }
}

impl SecretStore for Stage {
    fn get(&self, key: &SecretRef) -> Result<Option<String>> {
        Ok(self.state().secrets.get(key).cloned())
    }

    fn set(&self, key: &SecretRef, secret: &str) -> Result<()> {
        self.note("secrets", format!("set {key:?}")).secrets.insert(key.clone(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, key: &SecretRef) -> Result<()> {
        self.note("secrets", format!("delete {key:?}")).secrets.remove(key);
        Ok(())
    }
}

struct Writer {
    stage: Stage,
    id: ProviderId,
    is_for_dictation: bool,
}

/// The text a request holds, without what stands around it.
fn asked_about(prompt: &str) -> &str {
    let from = prompt.rfind("<transcript>\n").map_or(0, |at| at + 13);
    prompt[from..].trim_end_matches("</transcript>").trim()
}

impl LlmProvider for Writer {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn unload(&self) {
        self.stage.note("writer unloads", self.id.to_string());
    }

    fn is_ready_now(&self) -> bool {
        self.stage.passes("the loop asks the writer");
        self.stage.state().writer_ready
    }

    fn is_made_for_dictation(&self) -> bool {
        self.is_for_dictation
    }

    fn cancel_in_flight(&self) {
        // Wakes what waits.
        self.stage.set(|s| s.moves += 1);
    }

    fn warm(&self, _deadline: Instant) -> Result<()> {
        self.stage.note("writer gets ready", self.id.to_string());
        Ok(())
    }

    fn complete(&self, request: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        self.complete_cancellable(request, &LlmCancel::new(), on_token)
    }

    fn complete_cancellable(
        &self,
        request: &LlmRequest,
        cancel: &LlmCancel,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse> {
        self.stage.passes("the writer writes");
        let asked = asked_about(&request.user_prompt).to_owned();
        self.stage.note(
            "writer is asked",
            format!("{} {} {:?} | {:?}", self.id, request.max_tokens, request.system_prompt, request.user_prompt),
        );
        self.stage.takes(15);
        let is_cancelled = || cancel.is_cancelled();
        let state = self.stage.state();
        // A cancel can come without a wake, so this looks now and then too.
        // Later than the engine gives up, so that it never matters who is first.
        let late = request.deadline + Duration::from_millis(50);
        let mut state = state;
        if state.is_writing_slow {
            state.waits += 1;
        }
        while state.is_writing_slow && !state.is_over && !is_cancelled() && Instant::now() < late {
            state = self.stage.0.1.wait_timeout(state, Duration::from_millis(3)).unwrap().0;
        }
        state.moves += 1;
        if is_cancelled() {
            return Err(InflectError::Llm("request cancelled".to_owned()));
        }
        if Instant::now() >= late {
            return Err(InflectError::Llm("request timed out".to_owned()));
        }
        let text = match state.writes {
            Outcome::Good => asked.replace("um ", "").replace(" you know", ""),
            Outcome::Wrong => "I am a helpful assistant, and here is a poem about 7 ducks.".to_owned(),
            Outcome::Fails => return Err(InflectError::Llm("it cannot write that".to_owned())),
            Outcome::Dies => return Err(InflectError::Network("connection reset by peer".to_owned())),
        };
        drop(state);
        // The second half comes too soon after the first to be told alone.
        let middle = text.char_indices().nth(text.chars().count() / 2).map_or(0, |(at, _)| at);
        for half in [&text[..middle], &text[middle..]] {
            on_token(half);
        }
        Ok(LlmResponse { text, infer_ms: 15, prompt_tokens: Some(12), completion_tokens: Some(6) })
    }
}

impl LlmProviderFactory for Stage {
    fn build(
        &self,
        config: &ProviderConfig,
        _secrets: &dyn SecretStore,
        _warm: WarmPolicy,
    ) -> Result<Arc<dyn LlmProvider>> {
        self.note("writer is built", text_of(config));
        Ok(Arc::new(Writer {
            stage: self.clone(),
            id: config.id.clone(),
            is_for_dictation: matches!(&config.kind, ProviderKind::LocalLlama { model }
                if is_made_for_dictation(Path::new(model.as_str()))),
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

fn never<T>() -> Result<T> {
    Err(InflectError::not_implemented("not on this stage"))
}

impl ModelRepository for Stage {
    fn catalog(&self) -> Result<Vec<ModelSpec>> {
        Ok(vec![
            model("cohere-nano", ModelKind::Speech),
            model("whisper-small", ModelKind::Speech),
            model("qwen2.5-1.5b-instruct-q4_k_m", ModelKind::Llm),
        ])
    }

    fn list_installed(&self) -> Result<Vec<InstalledModel>> {
        Ok(self.state().installed.clone())
    }

    fn find_installed(&self, id: &ModelId) -> Result<Option<InstalledModel>> {
        Ok(self.state().installed.iter().find(|it| &it.spec.id == id).cloned())
    }

    fn pull_cancellable(
        &self,
        id: &ModelId,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        self.note("downloads", format!("pull {id}"));
        let mut tell = |downloaded_bytes, phase| {
            on_progress(DownloadProgress { model_id: id.clone(), downloaded_bytes, total_bytes: Some(1_024), phase });
        };
        tell(0, DownloadPhase::Downloading);
        let mut state = self.state();
        while state.is_pull_slow && !state.is_over && !cancel.is_cancelled() {
            state = self.0.1.wait_timeout(state, Duration::from_millis(3)).unwrap().0;
        }
        state.moves += 1;
        if cancel.is_cancelled() {
            return Err(InflectError::Network("cancelled".to_owned()));
        }
        if state.is_offline {
            return Err(InflectError::Network("no network".to_owned()));
        }
        let made = installed(id.as_str(), ModelKind::Speech);
        state.installed.retain(|it| &it.spec.id != id);
        state.installed.push(made.clone());
        drop(state);
        tell(1_024, DownloadPhase::Completed);
        Ok(made)
    }

    fn pull_spec(
        &self,
        spec: &ModelSpec,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        self.pull_cancellable(&spec.id, cancel, on_progress)
    }

    fn import_local(&self, _path: &Path, _kind: Option<ModelKind>) -> Result<InstalledModel> {
        never()
    }

    fn remove(&self, id: &ModelId) -> Result<bool> {
        let mut state = self.note("downloads", format!("remove {id}"));
        let before = state.installed.len();
        state.installed.retain(|it| &it.spec.id != id);
        Ok(state.installed.len() < before)
    }

    fn disk_usage(&self) -> Result<DiskUsage> {
        never()
    }

    fn lookup_huggingface(&self, _url_or_ref: &str) -> Result<HuggingFaceRepo> {
        never()
    }

    fn search_huggingface(&self, _query: &str, _limit: usize) -> Result<Vec<HuggingFaceSearchResult>> {
        never()
    }

    fn inspect_huggingface(&self, _candidate: &HuggingFaceCandidate) -> Result<GgufInspection> {
        never()
    }
}

impl ComputerMemory for Stage {
    fn total_bytes(&self) -> Option<u64> {
        Some(48 << 30)
    }

    fn watch(&self, changed: Pressure) -> Option<Box<dyn Send>> {
        self.state().pressure = Some(changed);
        Some(Box::new(()))
    }
}

/// What the app hears of its engine.
pub struct Ear(pub Stage);

/// Without the numbers that differ from run to run.
pub fn entry_text(entry: &HistoryEntry) -> String {
    // Neither is ever saved, and the way to the Blood engine and back is by JSON.
    let app = entry.app.clone().map(|app| AppContext { secret: None, page: None, ..app });
    let t = &entry.timings;
    format!(
        "{:?} raw={:?} final={:?} mode={} model={} app={:?} audio={} stt={} polish={} deliver={} sensitive={} blocked={:?} style={:?} rewrite={:?} made={:?}",
        entry.status, entry.raw_text, entry.final_text, entry.mode, entry.model, app, entry.audio_ms,
        t.stt_ms.is_some(), t.polish_ms.is_some(), t.deliver_ms.is_some(), entry.sensitive, entry.blocked_by,
        entry.style, entry.rewrite, entry.made,
    )
}

impl EngineObserver for Ear {
    fn on_status_changed(&self, status: EngineStatus) {
        self.0.passes("the status is told");
        self.0.note("told", format!("status {status:?}"));
    }

    fn on_audio_level(&self, _level: AudioLevel) {}

    fn on_partial_text(&self, text: String) {
        self.0.note("told", format!("partial {text:?}"));
    }

    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.0.passes("the end is told");
        self.0.note("told", format!("finished {}", entry_text(&entry)));
    }

    fn on_dictation_saved(&self, entry: HistoryEntry) {
        self.0.note("told", format!("saved {}", entry_text(&entry)));
    }

    fn on_dictation_unsaved(&self, entry: HistoryEntry) {
        self.0.note("told", format!("unsaved {}", entry_text(&entry)));
    }

    fn on_style_chosen(&self, choice: StyleChoice) {
        self.0.note("told", text_of(&choice));
    }

    fn on_word_learned(&self, word: LearnedWord) {
        self.0.note("told", text_of(&word));
    }

    fn on_talk_started(&self) {
        self.0.note("told", "talk started".to_owned());
    }

    fn on_talk(&self, words: String) {
        self.0.passes("the words to Onset are told");
        self.0.note("told", format!("talk {words:?}"));
    }

    fn on_escape(&self) {
        self.0.note("told", "escape".to_owned());
    }

    fn on_download_progress(&self, progress: DownloadProgress) {
        self.0.note("told", text_of(&progress));
    }

    fn on_error(&self, error: InflectError) {
        self.0.note("told", format!("error {error:?}"));
    }

    fn shows_live_text(&self) -> bool {
        true
    }
}

/// The names of the keys that recreate the listener, for `ensure_active`.
pub const RECREATED: HotkeyTapCheck = HotkeyTapCheck::Recreated { tap_kind: HotkeyTapKind::Active };
