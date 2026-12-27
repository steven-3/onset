//! `blood/proof/engine.blood` and `parts.blood` in Rust: the same C functions, so the same Swift
//! app runs on both.
use inflect_core::{AudioSource, HotkeyBinding, ProviderId, SecretRef};
use inflect_platform::macos::{
    ax, hotkey::MacosHotkeyListener, inject, secrets::KeychainSecretStore,
};
use objc2_application_services::AXUIElement;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[allow(dead_code)]
struct HistoryQuery {
    search: Option<String>,
    mode_id: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
    before_id: Option<String>,
}

#[derive(Clone, Serialize)]
struct AppContext {
    bundle_id: Option<String>,
    app_name: String,
    window_title: Option<String>,
    is_secure_field: bool,
}

#[derive(Clone, Serialize)]
#[allow(dead_code)]
enum NotPastedReason {
    DeliveryFailed,
    SecureField,
}

#[derive(Clone, Serialize)]
#[allow(dead_code)]
enum HistoryStatus {
    Delivered,
    NotPasted { reason: NotPastedReason },
    Cancelled,
}

#[derive(Clone, Serialize)]
struct HistoryEntry {
    id: String,
    created_at: u64,
    raw_text: String,
    final_text: String,
    app: Option<AppContext>,
    status: HistoryStatus,
    blocked_by: Option<String>,
}

#[derive(Serialize)]
enum Failure {
    Io { message: String },
}

#[derive(Serialize)]
enum Event {
    DictationFinished { entry: HistoryEntry },
}

enum Message {
    Dictate(bool),
    Query(HistoryQuery, std::sync::mpsc::SyncSender<Vec<HistoryEntry>>),
    Trap,
    Quit,
}

enum Notice {
    Level(f32, f32),
    Tell(Event),
}

type Text = extern "C" fn(*mut c_void, *const u8, usize);

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Observer {
    context: *mut c_void,
    level: extern "C" fn(*mut c_void, f32, f32),
    event: Text,
    ended: extern "C" fn(*mut c_void),
}

// SAFETY: the app says that its functions may be called from any thread.
unsafe impl Send for Observer {}

#[repr(C)]
pub struct Reply {
    context: *mut c_void,
    call: Text,
}

impl Reply {
    fn give<T: Serialize>(&self, answer: Result<T, Failure>) -> i32 {
        let (json, status) = match answer {
            Ok(value) => (serde_json::to_vec(&value), 1),
            Err(error) => (serde_json::to_vec(&error), 2),
        };
        let json = json.expect("JSON");
        (self.call)(self.context, json.as_ptr(), json.len());
        status
    }
}

thread_local! { static TRAP: RefCell<CString> = RefCell::default(); }

/// Runs a call, and records its panic for the app instead of ending it.
fn guard<T: Default>(call: impl FnOnce() -> T) -> T {
    TRAP.with(|trap| *trap.borrow_mut() = CString::default());
    catch_unwind(AssertUnwindSafe(call)).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<String>().cloned();
        let text = text.or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()));
        let text = CString::new(text.unwrap_or_default()).unwrap_or_default();
        TRAP.with(|trap| *trap.borrow_mut() = text);
        T::default()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn onset_last_trap_code() -> i32 {
    TRAP.with(|trap| i32::from(!trap.borrow().is_empty()))
}

#[unsafe(no_mangle)]
pub extern "C" fn onset_last_trap_msg() -> *const c_char {
    TRAP.with(|trap| CStr::as_ptr(&trap.borrow()))
}

struct Engine {
    door: Mutex<Sender<Message>>,
    turns: Arc<AtomicU64>,
    threads: Vec<JoinHandle<()>>,
}

const LEVEL_EVERY: Duration = Duration::from_millis(33);

fn run(inbox: &Receiver<Message>, notices: &Sender<Notice>, turns: &AtomicU64) {
    let mut history = vec![example(1)];
    let mut next_level: Option<Instant> = None;
    loop {
        turns.fetch_add(1, Ordering::Relaxed);
        let message = match next_level {
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match message {
            Ok(Message::Dictate(on)) => {
                next_level = on.then(Instant::now);
                if !on {
                    history.push(example(history.len() + 1));
                    let entry = example(history.len());
                    let _ = notices.send(Notice::Tell(Event::DictationFinished { entry }));
                }
            }
            Ok(Message::Query(query, reply)) => {
                let wanted = query.search.as_deref().unwrap_or_default();
                let limit = query.limit.unwrap_or(u32::MAX) as usize;
                let found = history
                    .iter()
                    .filter(|entry| entry.final_text.contains(wanted));
                let _ = reply.try_send(found.take(limit).cloned().collect());
            }
            Ok(Message::Trap) => panic!("asked to"),
            Ok(Message::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                next_level = Some(Instant::now() + LEVEL_EVERY);
                let _ = notices.send(Notice::Level(0.1, 0.2));
            }
        }
    }
}

fn example(number: usize) -> HistoryEntry {
    HistoryEntry {
        id: format!("entry-{number}"),
        created_at: 1_767_000_000_000 + number as u64,
        raw_text: "see you at five müller".to_owned(),
        final_text: "See you at five, Müller 🎙.".to_owned(),
        app: (number % 2 == 1).then(|| AppContext {
            bundle_id: Some("com.apple.mail".to_owned()),
            app_name: "Mail".to_owned(),
            window_title: None,
            is_secure_field: false,
        }),
        status: if number % 2 == 1 {
            HistoryStatus::Delivered
        } else {
            HistoryStatus::NotPasted {
                reason: NotPastedReason::SecureField,
            }
        },
        blocked_by: None,
    }
}

/// # Safety
/// `observer` points to an `Observer` whose context lives until `onset_proof_engine_stop` returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn onset_proof_engine_start(observer: *const Observer) -> u64 {
    // SAFETY: as above.
    let observer = unsafe { *observer };
    let last = observer;
    guard(|| {
        let (door, inbox) = channel();
        let (notices, told) = channel();
        let turns = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&turns);
        let engine = std::thread::Builder::new()
            .name("onset-engine".to_owned())
            .spawn(move || {
                let last = last;
                guard(|| run(&inbox, &notices, &count));
                if onset_last_trap_code() != 0 {
                    (last.ended)(last.context);
                }
            });
        let observer = std::thread::Builder::new()
            .name("onset-observer".to_owned())
            .spawn(move || {
                let observer = observer;
                for notice in told {
                    match notice {
                        Notice::Level(rms, peak) => (observer.level)(observer.context, rms, peak),
                        Notice::Tell(event) => {
                            let json = serde_json::to_vec(&event).expect("JSON");
                            (observer.event)(observer.context, json.as_ptr(), json.len());
                        }
                    }
                }
            });
        let threads = vec![engine.expect("a thread"), observer.expect("a thread")];
        Box::into_raw(Box::new(Engine {
            door: Mutex::new(door),
            turns,
            threads,
        })) as u64
    })
}

fn engine<'a>(number: u64) -> &'a Engine {
    // SAFETY: the app only gives a number that `onset_proof_engine_start` returned, before it stops
    // that engine.
    unsafe { &*(number as *const Engine) }
}

fn send(number: u64, message: Message) {
    let _ = engine(number).door.lock().expect("a door").send(message);
}

#[unsafe(no_mangle)]
pub extern "C" fn onset_proof_engine_stop(number: u64) {
    guard(|| {
        send(number, Message::Quit);
        // SAFETY: the app stops an engine once.
        let engine = unsafe { Box::from_raw(number as *mut Engine) };
        for thread in engine.threads {
            let _ = thread.join();
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn onset_proof_dictate(number: u64, on: bool) {
    guard(|| send(number, Message::Dictate(on)));
}

#[unsafe(no_mangle)]
pub extern "C" fn onset_proof_trap_engine(number: u64) {
    guard(|| send(number, Message::Trap));
}

#[unsafe(no_mangle)]
pub extern "C" fn onset_proof_engine_turns(number: u64) -> u64 {
    guard(|| engine(number).turns.load(Ordering::Relaxed))
}

/// # Safety
/// `query` points to `length` bytes and `reply` to a `Reply`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn onset_proof_query_history(
    number: u64,
    query: *const u8,
    length: usize,
    reply: *const Reply,
) -> i32 {
    // SAFETY: as above.
    let (query, reply) = unsafe { (std::slice::from_raw_parts(query, length), &*reply) };
    guard(|| {
        reply.give(match serde_json::from_slice(query) {
            Ok(query) => {
                let (answer, answered) = sync_channel(1);
                send(number, Message::Query(query, answer));
                Ok(answered.recv().ok())
            }
            Err(_) => Err(Failure::Io {
                message: "the query cannot be read".to_owned(),
            }),
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn onset_proof_retry_delay_secs(failures: u32) -> u64 {
    guard(|| inflect_update::retry_delay(failures).as_secs())
}

#[unsafe(no_mangle)]
pub extern "C" fn onset_proof_trap(at: u64) -> u64 {
    guard(|| [1, 2, 3][at as usize])
}

#[derive(Serialize)]
struct Part {
    name: &'static str,
    result: String,
}

/// Asks nobody outside: the service it calls is one on this Mac that is not there.
///
/// # Safety
/// `reply` points to a `Reply`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn onset_proof_parts(
    _url: *const u8,
    _length: usize,
    listen: bool,
    reply: *const Reply,
) -> i32 {
    // SAFETY: as above.
    let reply = unsafe { &*reply };
    guard(|| {
        let mut parts = Vec::new();
        let mut part = |name, result| parts.push(Part { name, result });
        let mut microphone = inflect_audio::mic::MicAudioSource::new();
        part(
            "microphone",
            match microphone.list_devices() {
                Ok(devices) if devices.is_empty() => "NoMicrophone".to_owned(),
                Ok(_) if !listen => "there is one, not opened".to_owned(),
                Ok(_) => format!(
                    "{:?}",
                    microphone
                        .start(None)
                        .and_then(|()| microphone.stop())
                        .map(|heard| heard.len())
                ),
                Err(why) => why.to_string(),
            },
        );
        let mut listener = MacosHotkeyListener::new();
        let started = listener.start(&HotkeyBinding::right_option(), Box::new(|_| ()));
        part("shortcut", format!("{started:?}, {:?}", listener.stop()));
        part(
            "pasteboard",
            format!(
                "{:?}",
                inject::verify_private_pasteboard_restore(Duration::from_millis(1))
            ),
        );
        part(
            "keychain",
            format!(
                "{:?}",
                KeychainSecretStore::with_service("onset.proof").get(&SecretRef::new("none"))
            ),
        );
        let (_, key) = inflect_update::generate_keypair().expect("a key");
        part(
            "signature",
            format!(
                "{:?}",
                inflect_update::verify_bytes(&key, b"words", "AAAA").is_err()
            ),
        );
        let service = inflect_llm::OpenAiCompatibleProvider::new(
            ProviderId::new("proof"),
            "http://127.0.0.1:9",
            "none",
            None,
        );
        part(
            "https",
            format!(
                "{:?}",
                service.map(|service| service.test_connection(Duration::from_secs(1)))
            ),
        );
        reply.give(Ok(parts))
    })
}

#[derive(Serialize)]
struct Field {
    role: String,
    before_cursor: Option<String>,
    secure: bool,
    micros: u64,
}

fn read_field(within: &AXUIElement, began: Instant) -> Option<Field> {
    ax::copy_children(within).into_iter().find_map(|child| {
        let role = ax::copy_string_attribute(&child, "AXRole").unwrap_or_default();
        match role.as_str() {
            "AXTextArea" | "AXTextField" => Some(Field {
                role,
                before_cursor: ax::char_before_cursor(&child, Duration::from_millis(120))
                    .map(String::from),
                secure: ax::is_element_secure(&child),
                micros: began.elapsed().as_micros() as u64,
            }),
            // While the display is asleep, an app has no window and is its own child.
            "AXApplication" => None,
            _ => read_field(&child, began),
        }
    })
}

/// # Safety
/// `reply` points to a `Reply`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn onset_proof_field(pid: i32, reply: *const Reply) -> i32 {
    // SAFETY: as above.
    let reply = unsafe { &*reply };
    guard(|| {
        // SAFETY: any process id is allowed.
        let app = unsafe { AXUIElement::new_application(pid) };
        ax::set_messaging_timeout(&app, 0.12);
        reply.give(Ok(read_field(&app, Instant::now())))
    })
}
