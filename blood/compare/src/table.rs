//! One module under comparison: asks both sides, compares, times.

use crate::texts::{self, Random};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::cell::OnceCell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::hint::black_box;
use std::mem::transmute;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// `compare_<module>` in `cases/<module>.blood`.
type Ask = unsafe extern "C" fn(*const u8, usize, *const u8, usize, bool, *mut u8, usize) -> u64;

/// The Blood side of one module.
struct Blood {
    ask: Ask,
    trap_code: unsafe extern "C" fn() -> i32,
    trap_message: unsafe extern "C" fn() -> *const c_char,
}

impl Blood {
    fn load(module: &str) -> Self {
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
        // SAFETY: `compare.answer` and the Blood runtime have these signatures.
        unsafe {
            Self {
                ask: transmute::<*mut c_void, Ask>(find(&format!(
                    "compare_{}",
                    module.replace('.', "_")
                ))),
                trap_code: transmute::<*mut c_void, unsafe extern "C" fn() -> i32>(find(
                    "blood_last_trap_code",
                )),
                trap_message: transmute::<*mut c_void, unsafe extern "C" fn() -> *const c_char>(
                    find("blood_last_trap_msg"),
                ),
            }
        }
    }
}

const REFUSED: &str = "\"refused\"";
/// How many of the differences of a case are shown, the ones with the shortest input.
const SHOWN: usize = 5;
/// How many inputs are timed, and how often.
const TIMED: usize = 2_000;
const ROUNDS: usize = 15;

pub struct Module {
    name: &'static str,
    blood: Blood,
    literals: OnceCell<Vec<String>>,
    texts: OnceCell<Vec<String>>,
    out: Vec<u8>,
    pub wrong: u64,
}

struct Difference {
    input: String,
    rust: String,
    blood: String,
}

impl Module {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            blood: Blood::load(name),
            literals: OnceCell::new(),
            texts: OnceCell::new(),
            out: vec![0; 1 << 16],
            wrong: 0,
        }
    }

    /// Every string in the Rust source of this module, its tests included.
    pub fn literals(&self) -> &[String] {
        self.literals.get_or_init(|| texts::literals(self.name))
    }

    /// `literals`, every text in `fixtures/`, and 20,000 changed copies of them.
    pub fn texts(&self) -> Vec<String> {
        self.texts
            .get_or_init(|| {
                let mut all = self.literals().to_vec();
                all.extend(texts::fixtures());
                texts::with_changed_copies(all, 20_000, &mut self.random())
            })
            .clone()
    }

    /// `literals` and `n` changed copies of them, for a case that takes long or wants few kinds.
    pub fn some_texts(&self, n: usize) -> Vec<String> {
        texts::with_changed_copies(self.literals().to_vec(), n, &mut self.random())
    }

    /// `files` and `copies` changed copies of them, as far as they still are a `T`.
    pub fn values<T: DeserializeOwned>(&self, files: &[&str], copies: usize) -> Vec<T> {
        let files: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();
        texts::changed_json(&files, self.literals(), copies, &mut self.random())
            .iter()
            .filter_map(|text| serde_json::from_str(text).ok())
            .collect()
    }

    /// The same numbers in every run.
    pub fn random(&self) -> Random {
        Random::new(self.name)
    }

    /// Holds `f` against the Blood case of the same name. Results have to be the same as
    /// JSON; `saved` compares to the byte.
    pub fn case<I, O>(
        &mut self,
        name: &str,
        inputs: impl IntoIterator<Item = I>,
        f: impl Fn(&I) -> O,
    ) where
        I: Serialize + DeserializeOwned,
        O: Serialize,
    {
        self.near(name, 0.0, inputs, f);
    }

    /// `case` for results with fractions that may be `apart` from each other, as a part of the
    /// larger one or, under 1, as a number.
    pub fn near<I, O>(
        &mut self,
        name: &str,
        apart: f64,
        inputs: impl IntoIterator<Item = I>,
        f: impl Fn(&I) -> O,
    ) where
        I: Serialize + DeserializeOwned,
        O: Serialize,
    {
        let lines = inputs
            .into_iter()
            .map(|input| serde_json::to_string(&input).unwrap());
        let read = |line: &str| serde_json::from_str::<I>(line).expect("reads what it wrote");
        let time = |lines: &[String]| {
            let inputs: Vec<I> = lines.iter().map(|line| read(line)).collect();
            let mut answers = Vec::with_capacity(inputs.len());
            let started = Instant::now();
            for input in &inputs {
                answers.push(f(black_box(input)));
            }
            let took = started.elapsed();
            black_box(&answers);
            took
        };
        self.compare(
            name,
            Some(apart),
            lines,
            |line| serde_json::to_string(&f(&read(line))).unwrap(),
            time,
        );
    }

    /// Holds how `T` is read from a saved file and written again against `c.saved<T>()`: `files` as
    /// they are, and `copies` of them with keys lost, doubled and unknown and values of other kinds.
    pub fn saved<T>(&mut self, name: &str, files: &[String], copies: usize)
    where
        T: Serialize + DeserializeOwned,
    {
        let lines = texts::changed_json(files, self.literals(), copies, &mut self.random());
        let again = |line: &str| {
            serde_json::from_str::<T>(line).map_or_else(
                |_| REFUSED.to_owned(),
                |saved| {
                    let pretty = serde_json::to_string_pretty(&saved).unwrap();
                    format!("{pretty}\n{}", serde_json::to_string(&saved).unwrap())
                },
            )
        };
        self.compare(name, None, lines, again, |lines| {
            let started = Instant::now();
            for line in lines {
                black_box(again(black_box(line)));
            }
            started.elapsed()
        });
    }

    fn compare(
        &mut self,
        name: &str,
        apart: Option<f64>,
        lines: impl IntoIterator<Item = String>,
        rust: impl Fn(&str) -> String,
        time: impl Fn(&[String]) -> Duration,
    ) {
        let full = format!("{}.{name}", self.name);
        let (saved, apart) = (apart.is_none(), apart.unwrap_or(0.0));
        let (mut asked, mut wrong) = (0_usize, 0);
        let mut shown: Vec<Difference> = Vec::new();
        let mut timed: Vec<String> = Vec::new();
        for line in lines {
            now_at(&full, &line);
            QUIET.store(true, Relaxed);
            let ours = catch_unwind(AssertUnwindSafe(|| rust(&line)))
                .unwrap_or_else(|_| "Rust panicked".to_owned());
            QUIET.store(false, Relaxed);
            let theirs = self.ask(name, &line, false);
            asked += 1;
            // Every now and then one, so that they are of all kinds.
            if (asked.is_power_of_two() || asked % 7 == 0) && timed.len() < TIMED {
                timed.push(line.clone());
            }
            if ours != theirs && (saved || !close(&ours, &theirs, apart)) {
                wrong += 1;
                if shown.iter().all(|difference| difference.input != line) {
                    shown.push(Difference {
                        input: line,
                        rust: ours,
                        blood: theirs,
                    });
                }
                shown.sort_by_key(|difference| difference.input.len());
                shown.truncate(SHOWN);
            }
        }
        // The time of an answer that is wrong says nothing.
        let (ours, theirs) = if wrong == 0 {
            self.time(&full, name, &timed, time)
        } else {
            (String::new(), String::new())
        };
        now_at("", "");
        println!("{full:<48} {asked:>9} {wrong:>7} {ours:>10} {theirs:>10}");
        for difference in shown {
            println!("  input {}", short(&difference.input));
            let (rust, blood) = apart_at(&difference.rust, &difference.blood);
            println!("  Rust  {}", short(&rust));
            println!("  Blood {}", short(&blood));
        }
        nowhere();
        self.wrong += wrong;
        if asked == 0 {
            println!("  no input");
            self.wrong += 1;
        }
    }

    /// The middle time of an answer on each side, taken in turns so that other work on this
    /// computer slows both.
    fn time(
        &mut self,
        full: &str,
        name: &str,
        lines: &[String],
        rust: impl Fn(&[String]) -> Duration,
    ) -> (String, String) {
        let joined = lines.join("\n");
        let (mut ours, mut theirs) = (Vec::new(), Vec::new());
        let started = Instant::now();
        while ours.len() < ROUNDS && (ours.len() < 3 || started.elapsed().as_secs() < 1) {
            now_at(full, "all the timed ones");
            ours.push(rust(lines).as_nanos() as f64);
            now_at(full, "all the timed ones");
            theirs.push(self.ask(name, &joined, true).parse().unwrap_or(f64::NAN));
        }
        let middle = |mut runs: Vec<f64>| {
            runs.sort_by(f64::total_cmp);
            format!("{:.0} ns", runs[runs.len() / 2] / lines.len() as f64)
        };
        (middle(ours), middle(theirs))
    }

    /// What the Blood case `name` says to `input`, for what is no matter of being the same.
    pub fn answer(&mut self, name: &str, input: &str) -> String {
        self.ask(name, input, false)
    }

    fn ask(&mut self, name: &str, input: &str, time: bool) -> String {
        loop {
            // SAFETY: every pointer goes with the length of what it points to, and Blood keeps none.
            let len = unsafe {
                (self.blood.ask)(
                    name.as_ptr(),
                    name.len(),
                    input.as_ptr(),
                    input.len(),
                    time,
                    self.out.as_mut_ptr(),
                    self.out.len(),
                )
            } as usize;
            if len == 0 {
                // An answer is never empty, so this was a trap.
                // SAFETY: Blood gives a text that lives until its next call on this thread.
                let said = unsafe {
                    let message = (self.blood.trap_message)();
                    if message.is_null() {
                        String::new()
                    } else {
                        CStr::from_ptr(message).to_string_lossy().into_owned()
                    }
                };
                let code = unsafe { (self.blood.trap_code)() };
                return format!("Blood trapped, code {code}: {said}");
            }
            if len <= self.out.len() {
                return String::from_utf8_lossy(&self.out[..len]).into_owned();
            }
            self.out.resize(len, 0);
        }
    }
}

/// Whether two answers are the same but for fractions that are only `apart` from each other, and
/// for a variant with one value in parentheses: serde writes `{"Name":value}`, and
/// `@derive(std.Json)` in Blood `{"Name":{"0":value}}`.
fn close(ours: &str, theirs: &str, apart: f64) -> bool {
    fn as_serde(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Array(items) => items.iter_mut().for_each(as_serde),
            serde_json::Value::Object(map) => {
                map.values_mut().for_each(as_serde);
                if map.len() == 1
                    && let Some(only) = map.remove("0")
                {
                    *value = only;
                }
            }
            _ => {}
        }
    }
    fn same(a: &serde_json::Value, b: &serde_json::Value, apart: f64) -> bool {
        use serde_json::Value::{Array, Number, Object};
        match (a, b) {
            (Number(a), Number(b)) if a.is_f64() && b.is_f64() => {
                let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
                (a - b).abs() <= apart * a.abs().max(b.abs()).max(1.0)
            }
            (Array(a), Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, apart))
            }
            (Object(a), Object(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .all(|(key, a)| b.get(key).is_some_and(|b| same(a, b, apart)))
            }
            _ => a == b,
        }
    }
    match (serde_json::from_str(ours), serde_json::from_str(theirs)) {
        (Ok(ours), Ok(mut theirs)) => {
            as_serde(&mut theirs);
            same(&ours, &theirs, apart)
        }
        _ => false,
    }
}

/// Long answers from where they part on, so that `short` shows the difference.
fn apart_at(ours: &str, theirs: &str) -> (String, String) {
    fn find(ours: &serde_json::Value, theirs: &serde_json::Value, at: String) -> Option<(String, String)> {
        use serde_json::Value::{Array, Null, Object, String as Text};
        if ours == theirs {
            return None;
        }
        let found = match (ours, theirs) {
            (Array(a), Array(b)) if a.len() == b.len() => {
                a.iter().zip(b).enumerate().find_map(|(n, (a, b))| find(a, b, format!("{at}/{n}")))
            }
            (Object(a), Object(b)) => a.iter().find_map(|(key, a)| find(a, b.get(key).unwrap_or(&Null), format!("{at}/{key}"))),
            (Text(a), Text(b)) => {
                let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count().saturating_sub(60);
                let rest = |text: &str| text.chars().skip(same).collect::<String>();
                Some((format!("{at} from {same}: {}", rest(a)), format!("{at} from {same}: {}", rest(b))))
            }
            _ => None,
        };
        found.or_else(|| Some((format!("{at}: {ours}"), format!("{at}: {theirs}"))))
    }
    if ours.len().max(theirs.len()) > MOST
        && let (Ok(a), Ok(b)) = (serde_json::from_str(ours), serde_json::from_str(theirs))
        && let Some(found) = find(&a, &b, String::new())
    {
        return found;
    }
    (ours.to_owned(), theirs.to_owned())
}

const MOST: usize = 600;

fn short(text: &str) -> String {
    if text.len() <= MOST {
        return text.replace('\n', "\n        ");
    }
    let end = text.floor_char_boundary(MOST);
    format!("{}… ({} bytes)", &text[..end], text.len())
}

// What a trap cannot report: a stack that ran over, a crash in unsafe code, a loop without an end.

static NAME: AtomicPtr<u8> = AtomicPtr::new(std::ptr::null_mut());
static NAME_LEN: AtomicUsize = AtomicUsize::new(0);
static INPUT: AtomicPtr<u8> = AtomicPtr::new(std::ptr::null_mut());
static INPUT_LEN: AtomicUsize = AtomicUsize::new(0);
/// The Rust side of a case is running. When it panics, the table says so.
static QUIET: AtomicBool = AtomicBool::new(false);
static ASKED: AtomicU64 = AtomicU64::new(0);
const STUCK: Duration = Duration::from_secs(20);

fn now_at(name: &str, input: &str) {
    NAME.store(name.as_ptr().cast_mut(), Relaxed);
    NAME_LEN.store(name.len(), Relaxed);
    INPUT.store(input.as_ptr().cast_mut(), Relaxed);
    INPUT_LEN.store(input.len(), Relaxed);
    ASKED.fetch_add(1, Relaxed);
}

/// No case is running: the next one makes its inputs, which may take longer than an answer.
fn nowhere() {
    now_at("", "");
}

/// Says which input it was, with nothing but `write`, and ends the run.
fn end_at_input(what: &[u8]) -> ! {
    let say = |start: *const u8, len: usize| {
        // SAFETY: the case that is running keeps its name and its input.
        unsafe { libc::write(2, start.cast(), len) };
    };
    say(what.as_ptr(), what.len());
    say(NAME.load(Relaxed), NAME_LEN.load(Relaxed));
    say(b"\n  input ".as_ptr(), 9);
    say(INPUT.load(Relaxed), INPUT_LEN.load(Relaxed).min(4_000));
    say(b"\n".as_ptr(), 1);
    // SAFETY: ends the process.
    unsafe { libc::_exit(1) }
}

extern "C" fn crashed(_signal: libc::c_int) {
    end_at_input(b"the process crashed in ");
}

pub fn report_crashes() {
    let say = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        if !QUIET.load(Relaxed) {
            say(panic);
        }
    }));
    // SAFETY: the handler only writes and exits. The main thread has a second stack from Rust.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = crashed as *const () as usize;
        action.sa_flags = libc::SA_ONSTACK;
        for signal in [
            libc::SIGSEGV,
            libc::SIGBUS,
            libc::SIGABRT,
            libc::SIGTRAP,
            libc::SIGILL,
        ] {
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
    std::thread::spawn(|| {
        let mut last = u64::MAX;
        loop {
            std::thread::sleep(STUCK);
            let asked = ASKED.load(Relaxed);
            // Between two cases the inputs of the next one are made, which may take longer.
            if asked == last && NAME_LEN.load(Relaxed) > 0 {
                end_at_input(b"no answer for 20 seconds in ");
            }
            last = asked;
        }
    });
}
