//! Plays the same made-up events on the Rust engine and on the Blood engine, and compares every
//! message, paste, question to a model, History entry and log line.
//!
//! sequences [--seconds N] [--steps N] [--seed N] [--at-once N] [--write FOLDER]

mod act;
#[allow(unused_must_use, reason = "a note gives the state to those who need more of it")]
mod stage;

mod blood {
    use inflect_engine::Engine;
    include!("play.rs");
}

mod rust {
    use rust_engine::Engine;
    include!("play.rs");
}

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// A line of the log without what differs from run to run: the time, how long something took.
fn log_line(line: &str) -> String {
    let words = line.split(' ').filter(|word| !word.starts_with("ts=") && !word.starts_with("pid="));
    let words = words.map(|word| match word.split_once('=') {
        Some((name, value)) if name.ends_with("_ms") && name != "audio_ms" && value.parse::<u64>().is_ok() => format!("{name}=N"),
        _ => word.to_owned(),
    });
    let text = words.collect::<Vec<_>>().join(" ");
    // A line starts with its time.
    text.split_once(' ').map_or(text.clone(), |(first, rest)| if first.starts_with("20") { rest.to_owned() } else { text.clone() })
}

/// `line` without what a race decides in either engine. The Rust tests check each of these alone.
fn without_chance(line: &str) -> String {
    // A look at the field and a rewrite have the same time limit, and either may be the first to
    // miss it. Without the look the words count as sensitive.
    let mut line = line.replace("reason=password_field", "reason=too_slow").replace("Refused(\"password_field\")", "TooSlow");
    if line.contains("outcome: TooSlow") {
        line = line.replace("sensitive=true", "sensitive=?").replace("sensitive=false", "sensitive=?");
    }
    // Of two looks at one field that end together, the first is written down.
    if line.contains("event=dictation.field ") {
        line = line.replace("look=key_down", "look=?").replace("look=release", "look=?").replace("look=paste", "look=?");
    }
    // The name of a file that is written before it takes the place of another ends in numbers.
    let Some((before, after)) = line.split_once(".tmp.") else { return line };
    format!("{before}.tmp{}", after.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.'))
}

type Seen = BTreeMap<&'static str, Vec<String>>;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("onset-sequences-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn both(acts: &[act::Act], name: &str) -> (Seen, Seen) {
    let (one, other) = (folder(&format!("{name}-rust")), folder(&format!("{name}-blood")));
    let made = std::thread::scope(|scope| {
        let rust = scope.spawn(|| rust::play(acts, &one));
        let blood = blood::play(acts, &other);
        (rust.join().unwrap(), blood)
    });
    let _ = std::fs::remove_dir_all(one);
    let _ = std::fs::remove_dir_all(other);
    made
}

/// The act after which the first difference shows, and what it is.
fn difference(rust: &Seen, blood: &Seen) -> Option<(usize, String)> {
    let mut found: Vec<(usize, String)> = Vec::new();
    let none = Vec::new();
    for kind in rust.keys().chain(blood.keys()) {
        let (one, other) = (rust.get(kind).unwrap_or(&none), blood.get(kind).unwrap_or(&none));
        let same = one.iter().zip(other).take_while(|(a, b)| a == b).count();
        if same == one.len().max(other.len()) {
            continue;
        }
        let step = one[..same].iter().rev().find_map(|line| line.strip_prefix("--- ")?.parse().ok()).unwrap_or(usize::MAX);
        let part = |all: &Vec<String>| {
            all[same.min(all.len())..].iter().take(4).map(|line| format!("      {}", line.chars().take(700).collect::<String>())).collect::<Vec<_>>().join("\n")
        };
        found.push((step, format!("  {kind}, line {same}\n    Rust:\n{}\n    Blood:\n{}", part(one), part(other))));
    }
    found.sort_by_key(|(step, _)| *step);
    let first = found.first()?.0;
    Some((first, found.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join("\n")))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let number = |name: &str, default: u64| {
        args.iter().position(|arg| arg == name).map_or(default, |at| args[at + 1].parse().unwrap())
    };
    let steps = number("--steps", 40) as usize;
    let seed = number("--seed", 0);
    if seed > 0 {
        let acts = act::script(seed, steps);
        let (rust, blood) = both(&acts, "one");
        if let Some(at) = args.iter().position(|arg| arg == "--write") {
            for (name, seen) in [("rust", &rust), ("blood", &blood)] {
                let lines = seen.iter().flat_map(|(kind, all)| all.iter().map(move |line| format!("{kind}: {line}\n")));
                std::fs::write(std::path::Path::new(&args[at + 1]).join(name), lines.collect::<String>()).unwrap();
            }
        }
        for (at, act) in acts.iter().enumerate() {
            println!("{at} {act:?}");
        }
        match difference(&rust, &blood) {
            Some((step, text)) => println!("seed {seed}: different after act {step}\n{text}"),
            None => println!("seed {seed}: the same"),
        }
        return;
    }
    let until = Instant::now() + Duration::from_secs(number("--seconds", 60));
    let (next, played, wrong) = (AtomicU64::new(number("--from", 1)), AtomicU64::new(0), AtomicU64::new(0));
    let reached = Mutex::new(BTreeMap::<String, u64>::new());
    let count = |seen: &Seen| {
        let mut reached = reached.lock().unwrap();
        for (kind, lines) in seen {
            for line in lines.iter().filter(|line| !line.starts_with("---")) {
                let name = match *kind {
                    "log" => line.split(' ').find_map(|word| word.strip_prefix("event=")).unwrap_or("?").to_owned(),
                    "told" | "recognizer" => format!("{kind} {}", line.split([' ', '(']).next().unwrap_or("")),
                    _ => (*kind).to_owned(),
                };
                *reached.entry(name).or_default() += 1;
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..number("--at-once", 12) {
            scope.spawn(|| {
                while Instant::now() < until {
                    let seed = next.fetch_add(1, SeqCst);
                    let acts = act::script(seed, steps);
                    let (rust, blood) = both(&acts, &seed.to_string());
                    count(&blood);
                    let Some((step, _)) = difference(&rust, &blood) else {
                        played.fetch_add(acts.len() as u64, SeqCst);
                        continue;
                    };
                    // One that three more tries do not all show was a matter of milliseconds.
                    let mut last = None;
                    for _ in 0..3 {
                        let (rust, blood) = both(&acts, &format!("{seed}-again"));
                        last = difference(&rust, &blood);
                        if last.is_none() {
                            break;
                        }
                    }
                    let Some((again, text)) = last else {
                        println!("seed {seed}: once different after act {step}, the same when played again");
                        played.fetch_add(acts.len() as u64, SeqCst);
                        continue;
                    };
                    wrong.fetch_add(1, SeqCst);
                    let from = (again.min(acts.len())).saturating_sub(6);
                    println!("seed {seed}: DIFFERENT after act {again}: {:?}\n{text}", &acts[from..(again.saturating_add(1)).min(acts.len())]);
                }
            });
        }
    });
    let (played, wrong) = (played.load(SeqCst), wrong.load(SeqCst));
    println!("{} sequences, {played} events with the same outcome, {wrong} sequences with a difference", next.load(SeqCst) - 1);
    let reached = reached.into_inner().unwrap();
    println!("reached: {}", reached.iter().map(|(name, n)| format!("{name} {n}")).collect::<Vec<_>>().join(", "));
    let traps = inflect_engine::traps();
    println!("{traps} traps");
    if wrong > 0 || traps > 0 {
        std::process::exit(1);
    }
}
