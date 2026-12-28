//! What Blood finds outside of the engine: the adapters of one test, asked by name with JSON.

use inflect_core::{
    AppContext, AppliedStyle, AudioSource, ComputerMemory, DataPaths, DeliveryOutcome,
    DownloadProgress, EngineObserver, EngineStatus, FieldNews, FieldRead, FieldText, FrontApp, HistoryEntry,
    HotkeyEventKind, HotkeyListener, HotkeyTapCheck, HotkeyTapHooks, HotkeyTapKind,
    HotkeyTimestampUnit, InflectError, InputHolder, InstalledModel, LearnedWord, LlmCancel,
    LlmProvider, LlmRequest, LlmResponse, MemoryPressure, ModeId, ModelId, ModelKind, ModelSpec,
    PastedField, PermissionKind, Permissions, ProviderConfig, ProviderKind, Result, SecretField,
    SecretRef, SecretStore, SecretWhy, SttEngine, SttInterrupt, SttOptions, SttStream,
    StyleChoice, TextInjector, WebPage, chatgpt_secret,
};
use inflect_core::{HotkeyBinding, PasteBehavior, WarmPolicy};
use inflect_llm::{ChatGptAccount, ChatGptProvider, ChatGptState, ChatGptStatus, ConnectionVerdict};
use rust_engine::{
    DownloadCancel, EngineAdapters, HuggingFaceCandidate, LlmProviderFactory, ModelRepository,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::mem::transmute;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

/// Whether a text field of Onset itself has the keyboard. The Rust engine has no such question.
pub static IN_OWN_FIELD: AtomicBool = AtomicBool::new(false);

/// Set in the time of a `TalkDown` that comes right after a tap. Rust has no such key, because only the Blood engine
/// has the live chat. What that tells comes to `on_talk` in angle brackets, for the same reason.
pub const SECOND_TAP: u64 = 1 << 63;

pub type Progress<'a> = &'a mut dyn FnMut(DownloadProgress);
pub type Parts<'a> = &'a mut dyn FnMut(&str);

/// The library that `scripts/check-blood.sh` built.
pub struct Blood {
    pub open: unsafe extern "C" fn(u64, u64, u64, *const u8, usize) -> u64,
    #[allow(clippy::type_complexity)]
    pub call: unsafe extern "C" fn(u64, u64, u64, u64, *const u8, usize, *const u8, usize) -> i32,
    pub shut: unsafe extern "C" fn(u64),
    pub end: unsafe extern "C" fn(u64),
    run: unsafe extern "C" fn(u64, u32) -> i32,
    key: unsafe extern "C" fn(u64, u32, u32, u64),
    memory: unsafe extern "C" fn(u64, u32),
    signed_in: unsafe extern "C" fn(u64, bool),
    trap: unsafe extern "C" fn() -> *const c_char,
}

impl Blood {
    pub fn get() -> &'static Self {
        static BLOOD: OnceLock<Blood> = OnceLock::new();
        BLOOD.get_or_init(|| {
            let path = std::env::var("ONSET_BLOOD_LIB").expect("run this with `make blood`");
            let path = CString::new(path).unwrap();
            // SAFETY: loads a library that `scripts/check-blood.sh` just built.
            let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW) };
            assert!(!library.is_null(), "{path:?} does not load");
            let find = |name: &str| {
                let name = CString::new(name).unwrap();
                // SAFETY: the library stays loaded.
                let found = unsafe { libc::dlsym(library, name.as_ptr()) };
                assert!(!found.is_null(), "the Blood side has no {name:?}");
                found
            };
            // SAFETY: `bridge.blood` and the Blood runtime have these signatures.
            unsafe {
                Self {
                    open: transmute::<*mut c_void, _>(find("compare_engine_open")),
                    call: transmute::<*mut c_void, _>(find("compare_engine_call")),
                    shut: transmute::<*mut c_void, _>(find("compare_engine_shut")),
                    end: transmute::<*mut c_void, _>(find("compare_engine_end")),
                    run: transmute::<*mut c_void, _>(find("compare_engine_run")),
                    key: transmute::<*mut c_void, _>(find("compare_engine_key")),
                    memory: transmute::<*mut c_void, _>(find("compare_engine_memory")),
                    signed_in: transmute::<*mut c_void, _>(find("compare_engine_signed_in")),
                    trap: transmute::<*mut c_void, _>(find("blood_last_trap_msg")),
                }
            }
        })
    }
}

pub fn trap() -> String {
    // SAFETY: a text of the runtime, or none.
    unsafe {
        let text = (Blood::get().trap)();
        if text.is_null() { String::new() } else { CStr::from_ptr(text).to_string_lossy().into_owned() }
    }
}

#[derive(Default)]
struct Given {
    text: Vec<u8>,
    sound: Vec<f32>,
}

/// A fake that panicked under a lock leaves it as it is for the next one who asks.
trait Open<T> {
    fn open(&self) -> MutexGuard<'_, T>;
}

impl<T> Open<T> for Mutex<T> {
    fn open(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

thread_local! {
    /// What `ask` found, until `take`.
    static GIVEN: RefCell<Given> = RefCell::default();
    /// What the engine answered to a call.
    static ANSWER: RefCell<String> = RefCell::default();
    static FIELDS: RefCell<HashMap<u64, Box<dyn PastedField>>> = RefCell::default();
    static PROGRESS: RefCell<Vec<*mut (dyn FnMut(DownloadProgress) + 'static)>> = RefCell::default();
    static PARTS: RefCell<Vec<*mut (dyn FnMut(&str) + 'static)>> = RefCell::default();
}

pub fn ask_at() -> u64 {
    ask as *const () as usize as u64
}

pub fn take_at() -> u64 {
    take as *const () as usize as u64
}

/// How many errands of the Blood engine trapped. It goes on after each.
pub static TRAPS: AtomicU64 = AtomicU64::new(0);

/// Runs an errand of the Blood engine, and says so when it traps.
pub unsafe extern "C" fn run(errand: u64, step: u32) -> i32 {
    // SAFETY: Blood calls this with its own number.
    let went = unsafe { (Blood::get().run)(errand, step) };
    if went != 1 {
        TRAPS.fetch_add(1, Ordering::SeqCst);
        eprintln!("{} of the Blood engine trapped in step {step}: {}", thread_name(), trap());
    }
    went
}

/// Blood asks the world `number`. Not 0 when a fake panicked.
#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn ask(
    number: u64,
    what: *const u8,
    what_len: usize,
    input: *const u8,
    input_len: usize,
    sound: *const f32,
    sound_len: usize,
    sizes: *mut u64,
    _sizes_len: usize,
) -> i32 {
    fn slice<'a, T>(at: *const T, len: usize) -> &'a [T] {
        // SAFETY: Blood lends all three for the time of the call.
        if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(at, len) } }
    }
    let what = std::str::from_utf8(slice(what, what_len)).unwrap_or("?");
    let input = std::str::from_utf8(slice(input, input_len)).unwrap_or("?");
    let sound = slice(sound, sound_len);
    if *TRACED {
        eprintln!("{:?} {what} {}", std::thread::current().id(), &input[..input.len().min(200)]);
    }
    let found = catch_unwind(AssertUnwindSafe(|| {
        let world = WORLDS.open().get(&number).cloned();
        world.expect("the world of this engine").answer(what, input, sound)
    }));
    let Ok((text, sound)) = found else { return 1 };
    // SAFETY: Blood gives room for two numbers.
    unsafe {
        sizes.write(text.len() as u64);
        sizes.add(1).write(sound.len() as u64);
    }
    GIVEN.with_borrow_mut(|given| *given = Given { text: text.into_bytes(), sound });
    0
}

unsafe extern "C" fn take(text: *mut u8, text_len: usize, sound: *mut f32, sound_len: usize) {
    let given = GIVEN.take();
    assert!(given.text.len() == text_len && given.sound.len() == sound_len);
    // SAFETY: Blood made room for what `ask` told.
    unsafe {
        if text_len > 0 {
            text.copy_from_nonoverlapping(given.text.as_ptr(), text_len);
        }
        if sound_len > 0 {
            sound.copy_from_nonoverlapping(given.sound.as_ptr(), sound_len);
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct Nothing {}

#[derive(Serialize, Deserialize)]
struct Answer<T> {
    ok: Vec<T>,
    error: Vec<String>,
}

fn error_to(error: &InflectError) -> Vec<String> {
    let value = serde_json::to_value(error).unwrap();
    match value {
        Value::String(name) => vec![name],
        Value::Object(map) => {
            let (name, text) = map.into_iter().next().unwrap();
            vec![name, text.as_str().unwrap().to_owned()]
        }
        _ => unreachable!(),
    }
}

fn error_of(parts: &[String]) -> InflectError {
    let value = if parts.len() > 1 { json!({ &parts[0]: &parts[1] }) } else { json!(&parts[0]) };
    serde_json::from_value(value).unwrap()
}

/// What the engine answered to the last call on this thread.
pub fn given<T: DeserializeOwned>() -> Result<T> {
    let text = ANSWER.take();
    let mut answer: Answer<T> =
        serde_json::from_str(&text).unwrap_or_else(|error| panic!("{error} in {text}"));
    if answer.error.is_empty() { Ok(answer.ok.pop().unwrap()) } else { Err(error_of(&answer.error)) }
}

pub fn with_progress<T>(on_progress: Progress, f: impl FnOnce() -> T) -> T {
    // SAFETY: only the life time changes, and the pointer is gone when this returns.
    let at = unsafe {
        transmute::<*mut (dyn FnMut(DownloadProgress) + '_), *mut (dyn FnMut(DownloadProgress) + 'static)>(on_progress)
    };
    PROGRESS.with_borrow_mut(|all| all.push(at));
    let made = f();
    PROGRESS.with_borrow_mut(|all| all.pop());
    made
}

pub fn with_parts<T>(on_part: Parts, f: impl FnOnce() -> T) -> T {
    // SAFETY: only the life time changes, and the pointer is gone when this returns.
    let at = unsafe { transmute::<*mut (dyn FnMut(&str) + '_), *mut (dyn FnMut(&str) + 'static)>(on_part) };
    PARTS.with_borrow_mut(|all| all.push(at));
    let made = f();
    PARTS.with_borrow_mut(|all| all.pop());
    made
}

// What has no JSON of its own in Rust.

#[derive(Serialize, Deserialize)]
struct Page {
    in_browser: bool,
    hosts: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize)]
struct Secret {
    certain: bool,
    why: String,
    holder: String,
    role: Option<String>,
    blocked_by: Option<String>,
}

const WHYS: [(SecretWhy, &str); 7] = [
    (SecretWhy::SaysSo, "says_so"),
    (SecretWhy::SystemDialog, "system_dialog"),
    (SecretWhy::Terminal, "terminal"),
    (SecretWhy::OtherWindow, "other_window"),
    (SecretWhy::NotMarked, "not_marked"),
    (SecretWhy::ElementUnknown, "element_unknown"),
    (SecretWhy::FocusUnknown, "focus_unknown"),
];
const HOLDERS: [(InputHolder, &str); 4] = [
    (InputHolder::NotAsked, "not_asked"),
    (InputHolder::Unknown, "unknown"),
    (InputHolder::System, "system"),
    (InputHolder::OtherApp, "other_app"),
];

impl From<SecretField> for Secret {
    fn from(it: SecretField) -> Self {
        Self {
            certain: it.certain,
            why: WHYS.iter().find(|(why, _)| *why == it.why).unwrap().1.to_owned(),
            holder: HOLDERS.iter().find(|(holder, _)| *holder == it.holder).unwrap().1.to_owned(),
            role: it.role,
            blocked_by: it.blocked_by,
        }
    }
}

impl From<Secret> for SecretField {
    fn from(it: Secret) -> Self {
        Self {
            certain: it.certain,
            why: WHYS.iter().find(|(_, name)| *name == it.why).unwrap().0,
            holder: HOLDERS.iter().find(|(_, name)| *name == it.holder).unwrap().0,
            role: it.role,
            blocked_by: it.blocked_by,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Seen {
    app: Option<AppContext>,
    secret: Option<Secret>,
    page: Option<Page>,
    #[serde(default)]
    before: Option<String>,
}

impl Seen {
    pub fn of(app: Option<AppContext>, before: Option<char>) -> Self {
        let secret = app.as_ref().and_then(|app| app.secret.clone()).map(Secret::from);
        let page = app.as_ref().and_then(|app| app.page.clone());
        Self {
            app,
            secret,
            page: page.map(|WebPage { in_browser, hosts }| Page { in_browser, hosts }),
            before: before.map(String::from),
        }
    }

    fn app(self) -> AppContext {
        let mut app = self.app.unwrap();
        app.secret = self.secret.map(Into::into);
        app.page = self.page.map(|Page { in_browser, hosts }| WebPage { in_browser, hosts });
        app
    }
}

#[derive(Deserialize)]
pub struct Status {
    name: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    trigger: Option<Value>,
}

impl From<Status> for EngineStatus {
    fn from(it: Status) -> Self {
        let value = match it.name.as_str() {
            "NeedsPermission" | "LoadingModel" => json!({ it.name: it.id }),
            "Recording" => json!({ it.name: { "trigger": it.trigger } }),
            _ => json!(it.name),
        };
        serde_json::from_value(value).unwrap()
    }
}

#[derive(Deserialize)]
pub struct Chosen {
    app_name: Option<String>,
    style: Option<AppliedStyle>,
    mode: ModeId,
}

impl From<Chosen> for StyleChoice {
    fn from(it: Chosen) -> Self {
        Self { app_name: it.app_name, style: it.style, mode: it.mode }
    }
}

#[derive(Serialize, Deserialize)]
pub enum Verdict {
    Works,
    BadKey { detail: String },
    WrongModel { detail: String },
    Unreachable { detail: String },
    NotAvailable { detail: String },
}

impl From<Verdict> for ConnectionVerdict {
    fn from(it: Verdict) -> Self {
        match it {
            Verdict::Works => Self::Works,
            Verdict::BadKey { detail } => Self::BadKey { detail },
            Verdict::WrongModel { detail } => Self::WrongModel { detail },
            Verdict::Unreachable { detail } => Self::Unreachable { detail },
            Verdict::NotAvailable { detail } => Self::NotAvailable { detail },
        }
    }
}

impl From<ConnectionVerdict> for Verdict {
    fn from(it: ConnectionVerdict) -> Self {
        match it {
            ConnectionVerdict::Works => Self::Works,
            ConnectionVerdict::BadKey { detail } => Self::BadKey { detail },
            ConnectionVerdict::WrongModel { detail } => Self::WrongModel { detail },
            ConnectionVerdict::Unreachable { detail } => Self::Unreachable { detail },
            ConnectionVerdict::NotAvailable { detail } => Self::NotAvailable { detail },
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Account {
    state: String,
    #[serde(default)]
    plan_use: bool,
    email: Option<String>,
    knows_account: bool,
    limit_reached: bool,
    problem: Option<String>,
}

impl From<Account> for ChatGptStatus {
    fn from(it: Account) -> Self {
        Self {
            state: match it.state.as_str() {
                "SignedOut" => ChatGptState::SignedOut,
                "WaitingForBrowser" => ChatGptState::WaitingForBrowser,
                "Connected" => ChatGptState::Connected { plan_use: it.plan_use },
                _ => ChatGptState::SignInAgain,
            },
            email: it.email,
            knows_account: it.knows_account,
            limit_reached: it.limit_reached,
            problem: it.problem,
        }
    }
}

impl From<ChatGptStatus> for Account {
    fn from(it: ChatGptStatus) -> Self {
        let (state, plan_use) = match it.state {
            ChatGptState::SignedOut => ("SignedOut", false),
            ChatGptState::WaitingForBrowser => ("WaitingForBrowser", false),
            ChatGptState::Connected { plan_use } => ("Connected", plan_use),
            ChatGptState::SignInAgain => ("SignInAgain", false),
        };
        Self {
            state: state.to_owned(),
            plan_use,
            email: it.email,
            knows_account: it.knows_account,
            limit_reached: it.limit_reached,
            problem: it.problem,
        }
    }
}

#[derive(Deserialize)]
struct Request {
    id: u64,
    system_prompt: String,
    user_prompt: String,
    max_tokens: u32,
    temperature: f32,
    left_ns: u64,
}

impl Request {
    fn read(self) -> LlmRequest {
        LlmRequest {
            system_prompt: self.system_prompt,
            user_prompt: self.user_prompt,
            max_tokens: self.max_tokens,
            temperature: self.temperature,
            deadline: Instant::now() + Duration::from_nanos(self.left_ns),
        }
    }
}

#[derive(Deserialize)]
struct Timed {
    id: u64,
    ns: u64,
}

#[derive(Deserialize)]
struct Span {
    id: u64,
    start: usize,
    end: usize,
}

/// Work on a thread of its own that Blood waits for a little at a time, to notice a cancel. `N` is what it tells on
/// the way.
struct Job<N, T> {
    done: Mutex<(Vec<N>, Option<Result<T>>)>,
    changed: Condvar,
    stop: Box<dyn Fn() + Send + Sync>,
    /// The language model at work.
    writer: u64,
    /// How often Blood asked for the outcome, and whether its next wait ends at once.
    asked: AtomicU64,
    is_hurried: AtomicBool,
    has_panicked: AtomicBool,
}

impl<N: Send + 'static, T: Send + 'static> Job<N, T> {
    fn start(
        writer: u64,
        stop: impl Fn() + Send + Sync + 'static,
        work: impl FnOnce(&mut dyn FnMut(N)) -> Result<T> + Send + 'static,
    ) -> Arc<Self> {
        let job = Arc::new(Self {
            done: Mutex::new((Vec::new(), None)),
            changed: Condvar::new(),
            stop: Box::new(stop),
            writer,
            asked: AtomicU64::new(0),
            is_hurried: AtomicBool::new(false),
            has_panicked: AtomicBool::new(false),
        });
        let own = Arc::clone(&job);
        std::thread::spawn(move || {
            let made = catch_unwind(AssertUnwindSafe(|| {
                work(&mut |news| {
                    own.done.open().0.push(news);
                    own.changed.notify_all();
                })
            }));
            own.has_panicked.store(made.is_err(), Ordering::SeqCst);
            own.done.open().1 = made.ok();
            own.changed.notify_all();
        });
        job
    }

    fn wait(&self, ns: u64) -> (Vec<N>, Option<Result<T>>) {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let done = self.done.open();
        assert!(!self.has_panicked.load(Ordering::SeqCst), "the made-up model panicked");
        let ns = if self.is_hurried.load(Ordering::SeqCst) { 0 } else { ns };
        let (mut done, _) = self
            .changed
            .wait_timeout_while(done, Duration::from_nanos(ns), |done| {
                done.0.is_empty() && done.1.is_none() && !self.is_hurried.load(Ordering::SeqCst)
            })
            .unwrap();
        (std::mem::take(&mut done.0), done.1.take())
    }

    /// Returns once Blood has looked whether this is still wanted.
    fn let_blood_look(&self) {
        let before = self.asked.load(Ordering::SeqCst);
        self.is_hurried.store(true, Ordering::SeqCst);
        self.changed.notify_all();
        let from = Instant::now();
        while self.asked.load(Ordering::SeqCst) < before + 2 && from.elapsed() < Duration::from_millis(100) {
            if self.done.open().1.is_some() {
                break;
            }
            std::thread::yield_now();
        }
        self.is_hurried.store(false, Ordering::SeqCst);
    }
}

type Stream = Arc<Mutex<Box<dyn SttStream>>>;

/// Prints every question of the Blood engine with `ONSET_TRACE=1`.
static TRACED: LazyLock<bool> = LazyLock::new(|| std::env::var_os("ONSET_TRACE").is_some());

static WORLDS: LazyLock<Mutex<HashMap<u64, Arc<World>>>> = LazyLock::new(Mutex::default);
static NUMBERS: AtomicU64 = AtomicU64::new(1);

fn next() -> u64 {
    NUMBERS.fetch_add(1, Ordering::SeqCst)
}

pub struct World {
    pub number: u64,
    pub observer: RwLock<Option<Arc<dyn EngineObserver>>>,
    audio: Mutex<Box<dyn AudioSource>>,
    stt: Mutex<Box<dyn SttEngine>>,
    turns: Option<Arc<dyn SttInterrupt>>,
    streams: Mutex<HashMap<u64, Stream>>,
    hotkey: Mutex<Box<dyn HotkeyListener>>,
    /// Where keys go in Blood, or 0.
    door: Arc<AtomicU64>,
    injector: Box<dyn TextInjector>,
    permissions: Box<dyn Permissions>,
    front_app: Box<dyn FrontApp>,
    secrets: Arc<dyn SecretStore>,
    factory: Arc<dyn LlmProviderFactory>,
    models: Arc<dyn ModelRepository>,
    memory: Mutex<Box<dyn ComputerMemory>>,
    memory_watch: Mutex<Option<Box<dyn Send>>>,
    chatgpt: Arc<ChatGptAccount>,
    /// The language models, and how many hold each.
    writers: Mutex<HashMap<u64, (Arc<dyn LlmProvider>, u32)>>,
    answers: Mutex<HashMap<u64, Arc<Job<String, LlmResponse>>>>,
    pulls: Mutex<HashMap<u64, Arc<Job<DownloadProgress, InstalledModel>>>>,
}

impl World {
    pub fn new(paths: &DataPaths, adapters: EngineAdapters) -> Result<Arc<Self>> {
        let secrets: Arc<dyn SecretStore> = Arc::from(adapters.secrets);
        let chatgpt = Arc::new(ChatGptAccount::new(
            Arc::clone(&secrets),
            chatgpt_secret(),
            paths.local_root().join("chatgpt.lock"),
            &adapters.llm_factory.chatgpt_endpoints(),
        )?);
        let door = Arc::new(AtomicU64::new(0));
        let mut hotkey = adapters.hotkey;
        let (first, again) = (Arc::clone(&door), Arc::clone(&door));
        hotkey.set_tap_hooks(HotkeyTapHooks {
            on_first_event: Some(Arc::new(move |kind, unit| {
                let kind = u32::from(kind != HotkeyTapKind::Active);
                let unit = match unit {
                    HotkeyTimestampUnit::MachTicks => 0,
                    HotkeyTimestampUnit::Nanoseconds => 1,
                    HotkeyTimestampUnit::CallbackTime => 2,
                };
                // SAFETY: Blood looks the number up.
                unsafe { (Blood::get().key)(first.load(Ordering::SeqCst), 1, kind, unit) }
            })),
            on_reenable: Some(Arc::new(move |count| {
                // SAFETY: Blood looks the number up.
                unsafe { (Blood::get().key)(again.load(Ordering::SeqCst), 2, 0, count) }
            })),
        });
        let world = Arc::new(Self {
            number: next(),
            observer: RwLock::default(),
            audio: Mutex::new(adapters.audio),
            turns: adapters.stt.interrupter(),
            stt: Mutex::new(adapters.stt),
            streams: Mutex::default(),
            hotkey: Mutex::new(hotkey),
            door,
            injector: adapters.injector,
            permissions: adapters.permissions,
            front_app: adapters.front_app,
            secrets,
            factory: adapters.llm_factory,
            models: adapters.models,
            memory: Mutex::new(adapters.memory),
            memory_watch: Mutex::default(),
            chatgpt,
            writers: Mutex::default(),
            answers: Mutex::default(),
            pulls: Mutex::default(),
        });
        // For good: a thread that nobody waits for may still ask after the engine is gone.
        WORLDS.open().insert(world.number, Arc::clone(&world));
        Ok(world)
    }

    fn stream(&self, id: u64) -> Stream {
        Arc::clone(&self.streams.open()[&id])
    }

    fn writer(&self, id: u64) -> Option<Arc<dyn LlmProvider>> {
        self.writers.open().get(&id).map(|(writer, _)| Arc::clone(writer))
    }

    fn keep(&self, writer: Arc<dyn LlmProvider>) -> u64 {
        let id = next();
        self.writers.open().insert(id, (writer, 1));
        id
    }

    fn chatgpt_provider(&self, config: &ProviderConfig) -> Option<Result<ChatGptProvider>> {
        let ProviderKind::ChatGpt { model, .. } = &config.kind else { return None };
        Some(ChatGptProvider::new(config.id.clone(), model, Arc::clone(&self.chatgpt)))
    }

    fn tell(&self, f: impl FnOnce(&dyn EngineObserver)) -> String {
        let observer = self.observer.read().unwrap().clone();
        if let Some(observer) = observer {
            f(observer.as_ref());
        }
        "{}".to_owned()
    }

    #[allow(clippy::too_many_lines)]
    fn answer(&self, what: &str, input: &str, sound: &[f32]) -> (String, Vec<f32>) {
        let mut heard = Vec::new();
        let text = match what {
            "answer" => {
                ANSWER.with_borrow_mut(|answer| input.clone_into(answer));
                "{}".to_owned()
            }
            "answer.part" => {
                let at = PARTS.with_borrow(|all| *all.last().unwrap());
                // SAFETY: `with_parts` is on this stack.
                unsafe { (*at)(&read::<String>(input)) };
                "{}".to_owned()
            }
            "broken" => {
                eprintln!("Blood cannot read {input}");
                "{}".to_owned()
            }
            "audio.start" => {
                let device: Option<String> = read(input);
                done(self.audio.open().start(device.as_deref()))
            }
            "audio.drain" => done(self.audio.open().drain(&mut heard).map(drop)),
            "audio.stop" => done(self.audio.open().stop().map(|tail| heard = tail)),
            "audio.level" => write(&self.audio.open().level()),
            "audio.devices" => tried(self.audio.open().list_devices()),
            "audio.warm" => done(self.audio.open().set_warm_policy(read::<WarmPolicy>(input))),
            "audio.disarm" => {
                self.audio.open().disarm();
                "{}".to_owned()
            }
            "audio.exhausted" => write(&self.audio.open().is_exhausted()),
            "audio.asks" => write(&self.audio.open().requires_microphone_permission()),
            "audio.microphone" => write(&self.audio.open().microphone()),
            "memory.total" => write(&self.memory.open().total_bytes()),
            "memory.watch" => {
                let door: u64 = read(input);
                let watch = self.memory.open().watch(Box::new(move |pressure| {
                    let pressure = match pressure {
                        MemoryPressure::Normal => 0,
                        MemoryPressure::Short => 1,
                        MemoryPressure::Critical => 2,
                    };
                    // SAFETY: Blood looks the number up.
                    unsafe { (Blood::get().memory)(door, pressure) }
                }));
                // A fake that hands out no guard may still call.
                *self.memory_watch.open() = watch;
                write(&true)
            }
            "memory.stop" => {
                *self.memory_watch.open() = None;
                "{}".to_owned()
            }
            _ if what.starts_with("stt.") => self.recognizer(&what[4..], input, sound),
            "turns.turn" => write(&self.turns.as_ref().map_or(0, |it| it.turn())),
            "turns.interrupt" => {
                if let Some(it) = &self.turns {
                    it.interrupt();
                }
                "{}".to_owned()
            }
            "turns.stop" => {
                if let Some(it) = &self.turns {
                    it.stop();
                }
                "{}".to_owned()
            }
            _ if what.starts_with("keys.") => self.keys(&what[5..], input),
            "paste.deliver" => {
                #[derive(Deserialize)]
                struct Deliver {
                    text: String,
                    behavior: PasteBehavior,
                }
                let it: Deliver = read(input);
                tried::<DeliveryOutcome>(self.injector.deliver(&it.text, &it.behavior))
            }
            "paste.again" => tried(self.injector.paste_and_put_back(&read::<String>(input))),
            "rights.check" => write(&self.permissions.check(read(input))),
            "rights.request" => tried(self.permissions.request(read(input))),
            "rights.open" => done(self.permissions.open_settings(read::<PermissionKind>(input))),
            "rights.can_post" => write(&self.permissions.can_post_events()),
            "rights.secure_input" => write(&self.permissions.is_secure_keyboard_input_enabled()),
            _ if what.starts_with("front.") || what.starts_with("field.") => self.front(what, input),
            "secrets.get" => {
                let found = self.secrets.get(&read::<SecretRef>(input));
                tried(found.map(|it| it.into_iter().collect::<Vec<_>>()))
            }
            "secrets.set" => {
                #[derive(Deserialize)]
                struct Set {
                    key: SecretRef,
                    secret: String,
                }
                let it: Set = read(input);
                done(self.secrets.set(&it.key, &it.secret))
            }
            "secrets.delete" => done(self.secrets.delete(&read(input))),
            "tell.status" => self.tell(|it| it.on_status_changed(read::<Status>(input).into())),
            "tell.level" => self.tell(|it| it.on_audio_level(read(input))),
            "tell.partial" => self.tell(|it| it.on_partial_text(read(input))),
            "tell.finished" => self.tell(|it| it.on_dictation_finished(read::<HistoryEntry>(input))),
            "tell.saved" => self.tell(|it| it.on_dictation_saved(read(input))),
            "tell.unsaved" => self.tell(|it| it.on_dictation_unsaved(read(input))),
            "tell.style" => self.tell(|it| it.on_style_chosen(read::<Chosen>(input).into())),
            "tell.word" => self.tell(|it| it.on_word_learned(read::<LearnedWord>(input))),
            "tell.talk_started" => self.tell(|it| it.on_talk_started()),
            "tell.talk" => self.tell(|it| it.on_talk(read(input))),
            "tell.chat_started" => self.tell(|it| it.on_talk("<the chat begins>".to_owned())),
            "tell.chat_ended" => {
                let rest = if read::<bool>(input) { "<the chat ends>" } else { "<the chat breaks off>" };
                self.tell(|it| it.on_talk(rest.to_owned()))
            }
            "tell.escape" => self.tell(|it| it.on_escape()),
            "tell.progress" => self.tell(|it| it.on_download_progress(read(input))),
            "tell.error" => self.tell(|it| it.on_error(error_of(&read::<Vec<String>>(input)))),
            "tell.shows_live" => {
                let observer = self.observer.read().unwrap().clone();
                write(&observer.is_some_and(|it| it.shows_live_text()))
            }
            "pull.progress" => {
                let at = PROGRESS.with_borrow(|all| *all.last().unwrap());
                // SAFETY: `with_progress` is on this stack.
                unsafe { (*at)(read(input)) };
                "{}".to_owned()
            }
            _ if what.starts_with("models.") => self.repository(&what[7..], input),
            _ if what.starts_with("llm.") => self.language_model(&what[4..], input),
            _ if what.starts_with("plan.") => self.plan(&what[5..], input),
            _ => panic!("nothing answers {what}"),
        };
        (text, heard)
    }

    fn recognizer(&self, what: &str, input: &str, sound: &[f32]) -> String {
        match what {
            "warm_up" => done(self.stt.open().warm_up(&read::<PathBuf>(input))),
            "load" => done(self.stt.open().load(&read::<PathBuf>(input))),
            "unload" => {
                self.stt.open().unload();
                "{}".to_owned()
            }
            "own_voice" => {
                let model: Option<PathBuf> = read(input);
                self.stt.open().set_own_voice(model.as_deref());
                "{}".to_owned()
            }
            "is_loaded" => write(&self.stt.open().is_loaded()),
            "capabilities" => write(&self.stt.open().capabilities()),
            "transcribe" => tried(self.stt.open().transcribe(sound, &read::<SttOptions>(input))),
            "start_stream" => {
                let made = self.stt.open().start_stream(&read(input));
                tried(made.map(|stream| {
                    let id = next();
                    self.streams.open().insert(id, Arc::new(Mutex::new(stream)));
                    id
                }))
            }
            "feed" => done(self.stream(read(input)).open().feed(sound)),
            "listen_for" => {
                #[derive(Deserialize)]
                struct Listen {
                    id: u64,
                    names: Vec<String>,
                }
                let it: Listen = read(input);
                done(self.stream(it.id).open().listen_for(&it.names))
            }
            "live" => write(&self.stream(read(input)).open().live()),
            "finish" => {
                let stream = self.streams.open().remove(&read(input)).unwrap();
                let Some(stream) = Arc::into_inner(stream) else { panic!("the stream is in use") };
                tried(stream.into_inner().unwrap().finish())
            }
            "drop_stream" => {
                let stream = self.streams.open().remove(&read(input));
                drop(stream);
                "{}".to_owned()
            }
            "pid" => write(&self.stt.open().worker_pid()),
            "transcribe_unless" => {
                #[derive(Deserialize)]
                struct Unless {
                    opts: SttOptions,
                    turn: u64,
                }
                let it: Unless = read(input);
                let made = self
                    .stt
                    .lock()
                    .unwrap()
                    .transcribe_unless_interrupted(sound, &it.opts, it.turn);
                tried(made.map(|it| it.into_iter().collect::<Vec<_>>()))
            }
            _ => panic!("nothing answers stt.{what}"),
        }
    }

    fn keys(&self, what: &str, input: &str) -> String {
        #[derive(Deserialize)]
        struct Binding {
            binding: Option<HotkeyBinding>,
            door: u64,
        }
        let mut hotkey = self.hotkey.open();
        match what {
            "start" => {
                let it: Binding = read(input);
                let before = self.door.swap(it.door, Ordering::SeqCst);
                let door = it.door;
                let went = hotkey.start(
                    &it.binding.unwrap(),
                    Box::new(move |event| {
                        let kind = match event.kind {
                            HotkeyEventKind::Down => 0,
                            HotkeyEventKind::Up => 1,
                            HotkeyEventKind::DoubleTap => 2,
                            HotkeyEventKind::Cancel => 3,
                            HotkeyEventKind::PasteLast => 4,
                            HotkeyEventKind::TalkDown if event.at_ms & SECOND_TAP != 0 => 6,
                            HotkeyEventKind::TalkDown => 5,
                        };
                        // SAFETY: Blood looks the number up.
                        unsafe { (Blood::get().key)(door, 0, kind, event.at_ms & !SECOND_TAP) }
                        // One more thread stands between a key and the engine than in Rust. The
                        // tests ask what a key did right after it.
                        std::thread::sleep(Duration::from_millis(5));
                    }),
                );
                if went.is_err() {
                    self.door.store(before, Ordering::SeqCst);
                }
                tried(went.map(|()| before))
            }
            "update" => done(hotkey.update_binding(&read::<Binding>(input).binding.unwrap())),
            "check" => done(hotkey.validate_binding(&read::<Binding>(input).binding.unwrap())),
            "paste_last" => done(hotkey.set_paste_last(read::<Binding>(input).binding.as_ref())),
            "talk" => done(hotkey.set_talk(read::<Binding>(input).binding.as_ref())),
            "stop" => tried(hotkey.stop().map(|()| self.door.swap(0, Ordering::SeqCst))),
            "stats" => {
                let it = hotkey.tap_stats();
                json!({
                    "tap_kind": it.tap_kind,
                    "received_event": it.received_event,
                    "reenable_count": it.reenable_count,
                })
                .to_string()
            }
            "ensure" => tried(hotkey.ensure_active().map(|it| match it {
                HotkeyTapCheck::NotRunning => json!("NotRunning"),
                HotkeyTapCheck::AlreadyEnabled => json!("AlreadyEnabled"),
                HotkeyTapCheck::Reenabled { count } => json!({ "Reenabled": { "count": count } }),
                HotkeyTapCheck::Recreated { tap_kind } => json!({ "Recreated": { "tap_kind": tap_kind } }),
            })),
            _ => panic!("nothing answers keys.{what}"),
        }
    }

    fn front(&self, what: &str, input: &str) -> String {
        fn text(it: Option<FieldText>, else_: &str) -> String {
            match it {
                Some(it) => json!({
                    "kind": "text", "text": it.text, "start": it.start, "at_end": it.at_end, "cursor": it.cursor,
                })
                .to_string(),
                None => json!({ "kind": else_ }).to_string(),
            }
        }
        fn field<T>(id: u64, f: impl FnOnce(&mut dyn PastedField) -> T) -> T {
            FIELDS.with_borrow_mut(|all| f(all.get_mut(&id).unwrap().as_mut()))
        }
        match what {
            "front.own_field" => write(&IN_OWN_FIELD.load(Ordering::SeqCst)),
            "front.current" => tried(self.front_app.current().map(|app| Seen::of(app, None))),
            "front.secret_field" => {
                let found = self.front_app.secret_field();
                tried(found.map(|it| it.map(Secret::from).into_iter().collect::<Vec<_>>()))
            }
            "front.now" => {
                let now = self.front_app.current_and_char_before_cursor();
                tried(now.map(|(app, before)| Seen::of(app, before)))
            }
            "front.page" => {
                let page = self.front_app.web_page(&read::<Seen>(input).app());
                write(&page.map(|WebPage { in_browser, hosts }| Page { in_browser, hosts }))
            }
            "front.account" => write(&self.front_app.account_name()),
            "front.apps" => write(&self.front_app.app_names()),
            "front.screen" => {
                let it = self.front_app.screen_text(Duration::from_millis(read(input)));
                it.map_or("null".to_owned(), |it| {
                    json!({
                        "app_name": it.app_name, "window_title": it.window_title,
                        "before_cursor": it.before_cursor, "after_cursor": it.after_cursor, "pieces": it.pieces,
                    })
                    .to_string()
                })
            }
            "field.open" => {
                let it = self.front_app.pasted_field(&read::<Seen>(input).app());
                write(&it.map(|it| {
                    let id = next();
                    FIELDS.with_borrow_mut(|all| all.insert(id, it));
                    id
                }))
            }
            "field.cursor" => write(&field(read(input), |it| it.cursor())),
            "field.read" => {
                let at: Span = read(input);
                match field(at.id, |it| it.read(at.start..at.end)) {
                    FieldRead::Text(it) => text(Some(it), ""),
                    FieldRead::Unreadable => text(None, "unreadable"),
                    FieldRead::Left => text(None, "left"),
                }
            }
            "field.read_after" => {
                let at: Span = read(input);
                text(field(at.id, |it| it.read_after_leaving(at.start..at.end)), "none")
            }
            "field.is_back" => write(&field(read(input), |it| it.is_back())),
            "field.wait" => {
                let it: Timed = read(input);
                match field(it.id, |field| field.wait(Duration::from_nanos(it.ns))) {
                    FieldNews::Nothing => json!("Nothing"),
                    FieldNews::Changed => json!("Changed"),
                    FieldNews::Left => json!("Left"),
                }
                .to_string()
            }
            "field.forget" => {
                let it = FIELDS.with_borrow_mut(|all| all.remove(&read(input)));
                drop(it);
                "{}".to_owned()
            }
            _ => panic!("nothing answers {what}"),
        }
    }

    fn repository(&self, what: &str, input: &str) -> String {
        match what {
            "catalog" => tried(self.models.catalog()),
            "installed" => tried(self.models.list_installed()),
            "find" => {
                let found = self.models.find_installed(&read(input));
                tried(found.map(|it| it.into_iter().collect::<Vec<_>>()))
            }
            "pull" => {
                #[derive(Deserialize)]
                struct Pull {
                    id: Option<ModelId>,
                    spec: Option<ModelSpec>,
                }
                let it: Pull = read(input);
                let models = Arc::clone(&self.models);
                let cancel = DownloadCancel::new();
                let own = cancel.clone();
                let job = Job::start(0, move || cancel.cancel(), move |tell| match (it.id, it.spec) {
                    (Some(id), _) => models.pull_cancellable(&id, &own, tell),
                    (_, Some(spec)) => models.pull_spec(&spec, &own, tell),
                    _ => unreachable!(),
                });
                let id = next();
                self.pulls.open().insert(id, job);
                write(&id)
            }
            "cancel" => {
                (self.pulls.open()[&read::<u64>(input)].stop)();
                "{}".to_owned()
            }
            "pulled" => {
                let it: Timed = read(input);
                let job = Arc::clone(&self.pulls.open()[&it.id]);
                let (progress, done) = job.wait(it.ns);
                let done: Vec<_> = done.into_iter().map(answer_of).collect();
                json!({ "progress": progress, "done": done }).to_string()
            }
            "delays" => {
                let delays = self.models.retry_delays();
                write(&delays.iter().map(Duration::as_nanos).map(|ns| ns as u64).collect::<Vec<_>>())
            }
            "import" => {
                #[derive(Deserialize)]
                struct Import {
                    path: PathBuf,
                    kind: Option<ModelKind>,
                }
                let it: Import = read(input);
                tried(self.models.import_local(Path::new(&it.path), it.kind))
            }
            "remove" => tried(self.models.remove(&read(input))),
            "usage" => tried(self.models.disk_usage()),
            "lookup" => tried(self.models.lookup_huggingface(&read::<String>(input))),
            "search" => {
                #[derive(Deserialize)]
                struct Search {
                    query: String,
                    limit: usize,
                }
                let it: Search = read(input);
                tried(self.models.search_huggingface(&it.query, it.limit))
            }
            "inspect" => tried(self.models.inspect_huggingface(&read::<HuggingFaceCandidate>(input))),
            _ => panic!("nothing answers models.{what}"),
        }
    }

    fn language_model(&self, what: &str, input: &str) -> String {
        #[derive(Deserialize)]
        struct Build {
            config: ProviderConfig,
            warm: WarmPolicy,
            timeout_ns: u64,
        }
        let gone = || InflectError::Llm("this language model is gone".to_owned());
        match what {
            "build" => {
                let it: Build = read(input);
                let made: Result<Arc<dyn LlmProvider>> = match self.chatgpt_provider(&it.config) {
                    Some(made) => made.map(|it| Arc::new(it) as Arc<dyn LlmProvider>),
                    None => self.factory.build(&it.config, self.secrets.as_ref(), it.warm),
                };
                tried(made.map(|it| self.keep(it)))
            }
            "apple" => write(&self.factory.build_apple().map(|it| self.keep(it))),
            "check" => {
                let it: Build = read(input);
                let timeout = Duration::from_nanos(it.timeout_ns);
                let verdict = match self.chatgpt_provider(&it.config) {
                    Some(made) => made.unwrap().test_connection(timeout),
                    None => self.factory.test_connection(&it.config, self.secrets.as_ref(), timeout),
                };
                write(&Verdict::from(verdict))
            }
            "hold" => {
                if let Some((_, held)) = self.writers.open().get_mut(&read(input)) {
                    *held += 1;
                }
                "{}".to_owned()
            }
            "let_go" => {
                let id: u64 = read(input);
                let mut writers = self.writers.open();
                let is_last = writers.get_mut(&id).is_some_and(|(_, held)| {
                    *held -= 1;
                    *held == 0
                });
                let last = if is_last { writers.remove(&id) } else { None };
                drop(writers);
                drop(last);
                "{}".to_owned()
            }
            "warm" => {
                let it: Timed = read(input);
                let deadline = Instant::now() + Duration::from_nanos(it.ns);
                done(self.writer(it.id).ok_or_else(gone).and_then(|it| it.warm(deadline)))
            }
            "unload" => {
                if let Some(it) = self.writer(read(input)) {
                    it.unload();
                }
                "{}".to_owned()
            }
            "pid" => write(&self.writer(read(input)).and_then(|it| it.worker_pid())),
            "is_ready" => write(&self.writer(read(input)).is_some_and(|it| it.is_ready_now())),
            "for_dictation" => write(&self.writer(read(input)).is_some_and(|it| it.is_made_for_dictation())),
            "prime" => {
                let it: Request = read(input);
                done(self.writer(it.id).ok_or_else(gone).and_then(|writer| writer.prime(&it.read())))
            }
            "complete" => {
                let it: Request = read(input);
                let writer = self.writer(it.id).ok_or_else(gone);
                let it_is = it.id;
                let request = it.read();
                let cancel = LlmCancel::new();
                let own = cancel.clone();
                let job = Job::start(it_is, move || cancel.cancel(), move |tell| {
                    writer?.complete_cancellable(&request, &own, &mut |words| tell(words.to_owned()))
                });
                let id = next();
                self.answers.open().insert(id, job);
                write(&id)
            }
            "give_up" => {
                (self.answers.open()[&read::<u64>(input)].stop)();
                "{}".to_owned()
            }
            "completed" => {
                let it: Timed = read(input);
                let job = Arc::clone(&self.answers.open()[&it.id]);
                let (words, done) = job.wait(it.ns);
                if done.is_some() {
                    self.answers.open().remove(&it.id);
                }
                let done: Vec<_> = done.into_iter().map(answer_of).collect();
                json!({ "words": words, "done": done }).to_string()
            }
            "cancel" => {
                // As in Rust, a request knows that it is cancelled before its helper hears of it.
                let id: u64 = read(input);
                let jobs: Vec<_> = self.answers.open().values().cloned().collect();
                for job in jobs.iter().filter(|job| job.writer == id) {
                    job.let_blood_look();
                }
                if let Some(it) = self.writer(id) {
                    it.cancel_in_flight();
                }
                "{}".to_owned()
            }
            _ => panic!("nothing answers llm.{what}"),
        }
    }

    fn plan(&self, what: &str, input: &str) -> String {
        match what {
            "status" => tried(self.chatgpt.status().map(Account::from)),
            "sign_in" => {
                #[derive(Deserialize)]
                struct SignIn {
                    another: bool,
                    door: u64,
                }
                /// Tells Blood when the sign-in is over, however that comes.
                struct Door(u64);
                impl Drop for Door {
                    fn drop(&mut self) {
                        // SAFETY: Blood looks the number up.
                        unsafe { (Blood::get().signed_in)(self.0, false) }
                    }
                }
                let it: SignIn = read(input);
                let door = Door(it.door);
                tried(self.chatgpt.start_sign_in(it.another, move || {
                    let door = &door;
                    // SAFETY: Blood looks the number up.
                    unsafe { (Blood::get().signed_in)(door.0, true) }
                }))
            }
            "cancel" => {
                self.chatgpt.cancel_sign_in();
                "{}".to_owned()
            }
            "disconnect" => tried(self.chatgpt.disconnect()),
            "prepare" => done(self.chatgpt.prepare(Instant::now() + Duration::from_nanos(read(input)))),
            _ => panic!("nothing answers plan.{what}"),
        }
    }
}

/// Of a thread Blood started, too.
fn thread_name() -> String {
    let mut name = [0u8; 64];
    // SAFETY: the system writes a text of at most 64 bytes with its end.
    unsafe { libc::pthread_getname_np(libc::pthread_self(), name.as_mut_ptr().cast(), 64) };
    CStr::from_bytes_until_nul(&name).unwrap().to_string_lossy().into_owned()
}

fn read<T: DeserializeOwned>(input: &str) -> T {
    serde_json::from_str(input).unwrap_or_else(|error| panic!("{error} in {input}"))
}

fn write(it: &impl Serialize) -> String {
    serde_json::to_string(it).unwrap()
}

fn answer_of<T>(it: Result<T>) -> Answer<T> {
    match it {
        Ok(it) => Answer { ok: vec![it], error: Vec::new() },
        Err(error) => Answer { ok: Vec::new(), error: error_to(&error) },
    }
}

fn tried<T: Serialize>(it: Result<T>) -> String {
    write(&answer_of(it))
}

fn done(it: Result<()>) -> String {
    tried(it.map(|()| Nothing {}))
}
