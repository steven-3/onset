//! History shared by more than one process: the app's engine, the `inflect` CLI, and a second
//! launch of the app can all write the same file at once.
//!
//! The parent test starts copies of this test binary as child processes. Each child runs
//! `history_child_process` with its role in the environment, waits for a line on stdin before
//! each round, does the round's work on the shared store, and prints one result line. The
//! parent starts every round in all children at once, so their work overlaps every round.

use inflect_core::{
    AppContext, HistoryEntry, HistoryId, HistoryPolicy, HistoryStatus, ModeId, ModelId, Timings,
};
use inflect_engine::HistoryStore;
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const ROLE_ENV: &str = "INFLECT_HISTORY_TEST_ROLE";
const DIR_ENV: &str = "INFLECT_HISTORY_TEST_DIR";
const RESULT_PREFIX: &str = "@@history ";
const DAY_MS: u64 = 86_400_000;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap()
}

fn entry(id: &str, created_at: u64, words: &str) -> HistoryEntry {
    HistoryEntry {
        id: HistoryId::new(id),
        created_at,
        raw_text: words.to_owned(),
        final_text: words.to_owned(),
        mode: ModeId::new("clean"),
        model: ModelId::new("cohere-nano"),
        app: Some(AppContext {
            bundle_id: None,
            app_name: "Editor".to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        }),
        audio_ms: 1_000,
        timings: Timings::default(),
        status: HistoryStatus::Delivered,
        sensitive: false,
        blocked_by: None,
        style: None,
        rewrite: None,
        made: None,
    }
}

fn unlimited() -> HistoryPolicy {
    HistoryPolicy {
        enabled: true,
        max_entries: None,
        retention_days: None,
    }
}

fn one_day() -> HistoryPolicy {
    HistoryPolicy {
        enabled: true,
        max_entries: None,
        retention_days: Some(1),
    }
}

fn store_in(dir: &Path) -> HistoryStore {
    HistoryStore::new(dir.join("history.jsonl")).migrating_from(dir.join("history.json"))
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "inflect-history-processes-{label}-{}-{}",
        std::process::id(),
        now_ms()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

const ROUND_DIRS_ENV: &str = "INFLECT_HISTORY_TEST_ROUND_DIRS";
const LOST_MARK: &str = "lost:";

/// One round of a child's work. Returns the ids it saved and expects to find afterwards.
///
/// The saver only appends. The other process deletes and rewrites the whole file, in about the
/// same time, so the two overlap every round.
fn child_round(role: &str, round: usize, store: &mut HistoryStore) -> Vec<String> {
    if role == "twin" {
        // Both processes name a dictation at the same moment: the next 50 ms mark after "go".
        let mark = (now_ms() / 50 + 1) * 50;
        while now_ms() < mark {}
        let id = inflect_core::unique_id("hist");
        let words = format!("words {id}");
        store
            .append(&entry(&id, now_ms(), &words), &unlimited())
            .unwrap();
        return vec![id];
    }
    let mut saved = Vec::new();
    for i in 0..5 {
        let now = now_ms();
        if role == "saver" {
            let id = format!("kept-{round}-{i}");
            let words = format!("kept words {id}");
            if store
                .append(&entry(&id, now, &words), &unlimited())
                .unwrap()
            {
                saved.push(id);
            }
            continue;
        }
        let scratch = format!("scratch-{round}-{i}");
        let expired = format!("expired-{round}-{i}");
        store
            .append(&entry(&scratch, now, "scratch words"), &unlimited())
            .unwrap();
        store
            .append(
                &entry(&expired, now - 3 * DAY_MS, "old words"),
                &unlimited(),
            )
            .unwrap();
        // Its own entry, saved a moment ago, must still be there to delete.
        if !store.delete(&HistoryId::new(&scratch)).unwrap() {
            saved.push(format!("{LOST_MARK}{scratch}"));
        }
        store.apply_policy(&one_day(), now).unwrap();
    }
    saved
}

/// Not a test of its own. The parent below runs it in child processes.
#[test]
fn history_child_process() {
    let (Ok(role), Ok(dir)) = (std::env::var(ROLE_ENV), std::env::var(DIR_ENV)) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let round_dirs = std::env::var_os(ROUND_DIRS_ENV).is_some();
    let mut store = store_in(&dir);
    let stdin = std::io::stdin();
    for (round, line) in stdin.lock().lines().enumerate() {
        if line.unwrap() != "go" {
            break;
        }
        if round_dirs {
            store = store_in(&round_dir(&dir, round));
        }
        let saved = child_round(&role, round, &mut store);
        println!("\n{RESULT_PREFIX}{}", saved.join(" "));
    }
}

fn round_dir(dir: &Path, round: usize) -> PathBuf {
    dir.join(format!("round-{round}"))
}

struct ChildProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl ChildProcess {
    fn start(role: &str, dir: &Path, round_dirs: bool) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "history_child_process",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(ROLE_ENV, role)
            .env(DIR_ENV, dir);
        if round_dirs {
            command.env(ROUND_DIRS_ENV, "1");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn go(&mut self) {
        writeln!(self.stdin, "go").unwrap();
        self.stdin.flush().unwrap();
    }

    fn result(&mut self) -> Vec<String> {
        let mut line = String::new();
        loop {
            line.clear();
            assert!(
                self.stdout.read_line(&mut line).unwrap() > 0,
                "a child process ended early"
            );
            // The test harness starts the line with the test's name.
            if let Some(at) = line.find(RESULT_PREFIX) {
                let ids = &line[at + RESULT_PREFIX.len()..];
                return ids.split_whitespace().map(str::to_owned).collect();
            }
        }
    }

    fn finish(mut self) {
        writeln!(self.stdin, "end").unwrap();
        drop(self.stdin);
        assert!(self.child.wait().unwrap().success());
    }
}

/// Runs `rounds` rounds in two child processes at once and returns every id they saved. With
/// `round_dirs`, each round works in its own folder under `dir`.
fn run_two_processes(dir: &Path, rounds: usize, round_dirs: bool) -> BTreeSet<String> {
    let mut children = [
        ChildProcess::start("saver", dir, round_dirs),
        ChildProcess::start("rewriter", dir, round_dirs),
    ];
    let mut saved = BTreeSet::new();
    for _ in 0..rounds {
        for child in &mut children {
            child.go();
        }
        for child in &mut children {
            saved.extend(child.result());
        }
    }
    for child in children {
        child.finish();
    }
    let lost: Vec<_> = saved
        .iter()
        .filter(|id| id.starts_with(LOST_MARK))
        .collect();
    assert!(
        lost.is_empty(),
        "a process lost entries it had just saved: {lost:?}"
    );
    saved
}

fn ids_on_disk(dir: &Path) -> BTreeSet<String> {
    store_in(dir)
        .list(&unlimited())
        .unwrap()
        .into_iter()
        .map(|e| e.id.as_str().to_owned())
        .collect()
}

#[test]
fn an_entry_saved_while_another_process_rewrites_history_stays_on_disk() {
    let dir = temp_dir("rewrite");
    let saved = run_two_processes(&dir, 40, false);
    assert_eq!(saved.len(), 200);

    let on_disk = ids_on_disk(&dir);
    let lost: Vec<_> = saved.difference(&on_disk).collect();
    assert!(lost.is_empty(), "saved, then lost: {lost:?}");
    let extra: Vec<_> = on_disk.difference(&saved).collect();
    assert!(
        extra.is_empty(),
        "deleted or expired, still listed: {extra:?}"
    );

    // Every line is the header, an entry, or a deletion left blank: a delete aimed at an old
    // offset would leave part of another line behind.
    let text = fs::read_to_string(dir.join("history.jsonl")).unwrap();
    for line in text.lines().skip(1) {
        let line = line.trim();
        assert!(
            line.is_empty() || serde_json::from_str::<HistoryEntry>(line).is_ok(),
            "damaged line: {line:?}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn two_processes_saving_at_the_same_moment_give_every_dictation_its_own_id() {
    let dir = temp_dir("ids");
    let mut children = [
        ChildProcess::start("twin", &dir, false),
        ChildProcess::start("twin", &dir, false),
    ];
    let mut named = Vec::new();
    for _ in 0..10 {
        for child in &mut children {
            child.go();
        }
        for child in &mut children {
            named.extend(child.result());
        }
    }
    for child in children {
        child.finish();
    }
    assert_eq!(named.len(), 20);
    let distinct: BTreeSet<_> = named.iter().collect();
    assert_eq!(distinct.len(), 20, "two dictations got one id: {named:?}");

    let mut store = store_in(&dir);
    assert_eq!(store.list(&unlimited()).unwrap().len(), 20);
    assert!(store.delete(&HistoryId::new(&named[0])).unwrap());
    assert_eq!(
        store.list(&unlimited()).unwrap().len(),
        19,
        "one Delete removed more than one dictation"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn two_processes_moving_the_old_history_file_at_once_keep_every_entry() {
    let dir = temp_dir("move");
    let rounds = 20;
    for round in 0..rounds {
        let legacy: Vec<_> = (0..200u64)
            .map(|i| entry(&format!("old-{i}"), now_ms() - i * 1_000, "old words"))
            .collect();
        let doc = serde_json::json!({ "schema_version": 1, "entries": legacy });
        let round_dir = round_dir(&dir, round);
        fs::create_dir_all(&round_dir).unwrap();
        fs::write(
            round_dir.join("history.json"),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
    }

    // In every round both children open a store on a folder that still has the old file, and
    // save at once, so both try to move it.
    let saved = run_two_processes(&dir, rounds, true);
    for round in 0..rounds {
        let round_dir = round_dir(&dir, round);
        let on_disk = ids_on_disk(&round_dir);
        for i in 0..200 {
            assert!(
                on_disk.contains(&format!("old-{i}")),
                "round {round}: old-{i} was lost"
            );
        }
        let lost: Vec<_> = saved
            .iter()
            .filter(|id| id.starts_with(&format!("kept-{round}-")))
            .filter(|id| !on_disk.contains(*id))
            .collect();
        assert!(lost.is_empty(), "round {round}: saved, then lost: {lost:?}");
        assert!(!round_dir.join("history.json").exists());
    }
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
const SHORT_WRITE_ENV: &str = "INFLECT_HISTORY_TEST_SHORT_WRITE_DIR";

/// Not a test of its own: `a_save_cut_short_leaves_no_fragment_in_the_file` runs it in a child
/// process, because the file size limit it sets applies to the whole process.
#[cfg(unix)]
#[test]
fn history_short_write_child() {
    let Ok(dir) = std::env::var(SHORT_WRITE_ENV) else {
        return;
    };
    let mut store = store_in(Path::new(&dir));
    let now = now_ms();
    assert!(
        store
            .append(&entry("a", now, "first words"), &unlimited())
            .unwrap()
    );
    let len = fs::metadata(Path::new(&dir).join("history.jsonl"))
        .unwrap()
        .len();
    // The disk fills up part way through the words of the next line.
    let limit = |bytes: libc::rlim_t| {
        let rl = libc::rlimit {
            rlim_cur: bytes,
            rlim_max: libc::RLIM_INFINITY,
        };
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_FSIZE, &rl) }, 0);
    };
    unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN) };
    limit(len + 80);
    let long = "cut short words ".repeat(20);
    assert!(store.append(&entry("b", now, &long), &unlimited()).is_err());
    limit(libc::RLIM_INFINITY);
    assert!(
        store
            .append(&entry("c", now, "last words"), &unlimited())
            .unwrap()
    );
}

#[cfg(unix)]
#[test]
fn a_save_cut_short_leaves_no_fragment_in_the_file() {
    let dir = temp_dir("short-write");
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["history_short_write_child", "--exact", "--test-threads=1"])
        .env(SHORT_WRITE_ENV, &dir)
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());

    let ids: Vec<_> = store_in(&dir)
        .list(&unlimited())
        .unwrap()
        .into_iter()
        .map(|e| e.id.as_str().to_owned())
        .collect();
    assert_eq!(ids, ["c", "a"]);
    let text = fs::read_to_string(dir.join("history.jsonl")).unwrap();
    assert!(
        !text.contains("cut short"),
        "a fragment stayed on disk: {text}"
    );
    let _ = fs::remove_dir_all(&dir);
}
