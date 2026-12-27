use crate::core_history::ENTRIES;
use crate::engine_storage::{File, Place, Spoil, temporary};
use crate::table::Module;
use crate::texts::{Random, changed_json};
use inflect_core::{HistoryEntry, HistoryId, HistoryPolicy, ModeId};
use open_engine::{HistoryQuery, HistoryStore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 86_400_000;

#[derive(Serialize, Deserialize, Clone)]
struct Step {
    what: String,
    query: HistoryQuery,
    policy: HistoryPolicy,
    entry: Option<HistoryEntry>,
    id: HistoryId,
    now: u64,
}

#[derive(Serialize, Deserialize, Clone)]
struct Steps {
    place: Place,
    has_legacy: bool,
    steps: Vec<Step>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Page {
    folder: PathBuf,
    query: HistoryQuery,
    policy: HistoryPolicy,
}

#[derive(Serialize)]
struct Done {
    removed: usize,
    oldest_kept: Option<u64>,
}

fn store(folder: &Path, has_legacy: bool) -> HistoryStore {
    let store = HistoryStore::new(folder.join("history.jsonl"));
    if has_legacy { store.migrating_from(folder.join("history.json")) } else { store }
}

fn steps(all: &Steps) -> Value {
    let mut store = store(&all.place.make(), all.has_legacy);
    let said: Vec<String> = all
        .steps
        .iter()
        .map(|step| match step.what.as_str() {
            "query" => all.place.said(store.query(&step.query, &step.policy)),
            "get" => all.place.said(store.get(&step.id, &step.policy)),
            "append" => all.place.said(store.append(step.entry.as_ref().unwrap(), &step.policy)),
            "delete" => all.place.said(store.delete(&step.id)),
            "clear" => all.place.said(store.clear().map(|()| true)),
            _ => all.place.said(store.apply_policy(&step.policy, step.now).map(|done| Done { removed: done.removed, oldest_kept: done.oldest_kept })),
        })
        .map(|said| said.split(".tmp.").next().unwrap().to_owned())
        .collect();
    json!({"said": said, "left": all.place.left()})
}

fn now() -> u64 {
    u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap()
}

/// What History can hold: entries of every version, some changed, with few ids and with times that are
/// not close to where a policy cuts.
struct Lines {
    entries: Vec<String>,
    changed: Vec<String>,
    now: u64,
}

impl Lines {
    fn id(&self, random: &mut Random) -> String {
        format!("dictation-{}", random.below(9))
    }

    fn time(&self, random: &mut Random) -> u64 {
        match random.below(12) {
            0 => 0,
            1 => u64::MAX,
            2 => self.now + DAY,
            _ => self.now - random.below(12) as u64 * DAY - DAY / 2,
        }
    }

    fn whole(&self, random: &mut Random) -> String {
        let mut entry: Value = serde_json::from_str(random.pick(&self.entries)).unwrap();
        entry["id"] = json!(self.id(random));
        entry["created_at"] = json!(self.time(random));
        if random.one_in(3) { entry["raw_text"] = json!(random.pick(&["Ünïcode straße", "İstanbul", "say \"hi\"", "a\tb", "ΟΔΟΣ"])) }
        serde_json::to_string(&entry).unwrap()
    }

    fn any(&self, random: &mut Random) -> String {
        let line = match random.below(12) {
            0 => " ".repeat(random.below(200)),
            1 => String::new(),
            2 => {
                let line = self.whole(random);
                line[..line.floor_char_boundary(random.below(line.len()))].to_owned()
            }
            3 | 4 => random.pick(&self.changed).replace('\n', " "),
            5 => (*random.pick(&[
                "{\"schema_version\":2}",
                "{\"id\":\"dictation-1\",\"created_at\":7}",
                "{\"id\":\"dictation-1\",\"created_at\":7,\"later\":\"\\ud800\"}",
                "{\"id\":\"dictation-1\",\"id\":\"dictation-2\",\"created_at\":7}",
                "{\"id\":\"dictation-\\u0031\",\"created_at\":7}",
                "{\"id\":\"dictation-1\",\"created_at\":7.0}",
                "{\"id\":\"dictation-1\",\"created_at\":-7}",
                "{\"id\":\"dictation-1\",\"created_at\":1e3}",
                "{\"id\":\"dictation-1\",\"created_at\":7} x",
                "{\"id\":\"dictation-1\",\"created_at\":7,}",
                "{\"id\":\"dictation-1\",\"created_at\":7,\"x\":01}",
                "{\"id\":\"dictation-1\",\"created_at\":7,\"x\":1e999}",
                "null",
                "\u{feff}{\"id\":\"dictation-1\",\"created_at\":7}",
            ]))
            .to_owned(),
            _ => self.whole(random),
        };
        if random.one_in(10) { line + "\r" } else { line }
    }

    fn file(&self, name: &str, random: &mut Random) -> File {
        let mut text = (*random.pick(&["{\"schema_version\":2}\n", "{\"schema_version\":2}\n", "{\"schema_version\":2}\n", "{\"schema_version\":3,\"later\":true}\n", "", "{\"schema_version\"", "\n"])).to_owned();
        for _ in 0..random.below(10) {
            text += &self.any(random);
            text.push('\n');
        }
        let has_blank = random.one_in(12);
        if has_blank {
            text += &" ".repeat(*random.pick(&[65_534, 65_535, 65_536, 131_072, 70_001]));
            text.push('\n');
            for _ in 0..random.below(5) { text = text + &self.any(random) + "\n" }
        }
        if random.one_in(12) || has_blank && random.one_in(2) {
            // A long dictation, so that a line starts in one piece that is read and ends in another.
            let mut entry: Value = serde_json::from_str(&self.whole(random)).unwrap();
            entry["final_text"] = json!("words 👋 ".repeat(5_000 + random.below(9_000)));
            text = text + &entry.to_string() + "\n" + &self.any(random) + "\n";
        }
        if random.one_in(4) { text.pop(); }
        let mut file = File::new(name, text);
        file.mode = *random.pick(&[Some(0o600), Some(0o600), Some(0o600), Some(0o644), Some(0o640)]);
        spoil(&mut file, random);
        file
    }

    fn legacy(&self, random: &mut Random) -> File {
        let entries: Vec<String> = (0..random.below(6)).map(|_| self.whole(random)).collect();
        let entries = entries.join(",");
        let text = match random.below(9) {
            0 => String::new(),
            1 => "{}".to_owned(),
            2 => format!("{{\"schema_version\":1,\"entries\":[{entries}"),
            3 => format!("{{\"schema_version\":1,\"entries\":[{},{}]}}", self.whole(random), random.pick(&self.changed)),
            _ => format!("{{\n  \"schema_version\": 1,\n  \"entries\": [{entries}]\n}}"),
        };
        let mut file = File::new("history.json", text);
        file.mode = *random.pick(&[Some(0o600), Some(0o644)]);
        spoil(&mut file, random);
        file
    }

    fn policy(&self, random: &mut Random) -> HistoryPolicy {
        HistoryPolicy {
            enabled: !random.one_in(9),
            max_entries: *random.pick(&[None, None, Some(0), Some(1), Some(3), Some(1000)]),
            retention_days: *random.pick(&[None, None, Some(0), Some(1), Some(7), Some(u32::MAX)]),
        }
    }

    fn query(&self, random: &mut Random) -> HistoryQuery {
        let before = random.one_in(3).then(|| HistoryId::new(self.id(random)));
        HistoryQuery {
            search: random.one_in(2).then(|| {
                (*random.pick(&["", " ", "hello", " HELLO there ", "straSSe", "ünï", "i̇stanbul", "\"hi\"", "a\tb", "mail", "Inbox \"3\"", "\\", "👋", "οδος", "οδοσ", "null", "x"])).to_owned()
            }),
            mode: random.one_in(4).then(|| ModeId::new(*random.pick(&["casual", "clean", "raw", "none"]))),
            limit: *random.pick(&[None, None, Some(0), Some(1), Some(2), Some(50)]),
            offset: *random.pick(&[None, None, Some(0), Some(1), Some(3)]),
            before,
        }
    }

    fn step(&self, what: &[&str], random: &mut Random) -> Step {
        Step {
            what: (*random.pick(what)).to_owned(),
            query: self.query(random),
            policy: self.policy(random),
            entry: Some(serde_json::from_str(&self.whole(random)).unwrap()),
            id: HistoryId::new(self.id(random)),
            now: self.now,
        }
    }
}

fn spoil(file: &mut File, random: &mut Random) {
    if random.one_in(6) && !file.text.is_empty() {
        for _ in 0..=random.below(3) {
            file.spoiled.push(Spoil { at: random.below(file.text.len()), byte: *random.pick(&[0, 0xff, 0x80, b'\n', b' ', b'"', b'}']) });
        }
    }
}

const READS: &[&str] = &["query", "query", "query", "get"];
const CHANGES: &[&str] = &["query", "get", "append", "append", "delete", "delete", "apply_policy", "apply_policy", "clear"];

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let files: Vec<String> = ENTRIES.iter().map(ToString::to_string).collect();
    let lines = Lines { changed: changed_json(&files, module.literals(), 3_000, &mut random), entries: files, now: now() };
    let folder = temporary("history");

    let mut some = |n: usize, what: &[&str], most: usize| -> Vec<Steps> {
        (0..n)
            .map(|_| {
                let random = &mut random;
                let mut files = Vec::new();
                if !random.one_in(9) { files.push(lines.file("history.jsonl", random)) }
                if random.one_in(3) { files.push(lines.legacy(random)) }
                if random.one_in(4) {
                    for name in [".history.jsonl.tmp.7.0", ".history.json.tmp.7.0", ".other.tmp.1", "history.json.unreadable-5", "history.jsonl.unreadable-5"] {
                        files.push(File::new(name, "words"));
                    }
                }
                if random.one_in(20) && !files.is_empty() { files[0].mode = *random.pick(&[Some(0o400), Some(0), None]) }
                if random.one_in(20) { files.push(File { mode: *random.pick(&[Some(0o400), Some(0o644), None]), ..File::new("history.lock", "") }) }
                let mode = if random.one_in(20) { 0o500 } else { 0o700 };
                Steps {
                    place: Place { folder: folder.clone(), files, mode },
                    has_legacy: !random.one_in(5),
                    steps: (0..=random.below(most)).map(|_| lines.step(what, random)).collect(),
                }
            })
            .collect()
    };
    let reads = some(4_000, READS, 4);
    let changes = some(1_200, CHANGES, 5);
    module.case("read", reads, steps);
    module.case("change", changes, steps);

    // How long a page takes when History is long.
    let long = folder.join("long");
    fs::create_dir_all(&long).unwrap();
    let mut text = "{\"schema_version\":2}\n".to_owned();
    for i in 0..20_000 {
        let mut entry: Value = serde_json::from_str(&lines.entries[i % 2]).unwrap();
        entry["id"] = json!(format!("dictation-{i}"));
        entry["created_at"] = json!(lines.now - (20_000 - i as u64) * 1_000);
        entry["final_text"] = json!("The words of a dictation that is as long as most are. ".repeat(3));
        text = text + &entry.to_string() + "\n";
    }
    fs::write(long.join("history.jsonl"), text).unwrap();
    let policy = HistoryPolicy { enabled: true, max_entries: None, retention_days: Some(90) };
    let page = |query: HistoryQuery| vec![Page { folder: long.clone(), query, policy: policy.clone() }; 3];
    let ask = |page: &Page| store(&page.folder, false).query(&page.query, &page.policy).unwrap();
    module.case("newest_50_of_20000", page(HistoryQuery { limit: Some(50), ..HistoryQuery::default() }), ask);
    module.case("search_20000", page(HistoryQuery { search: Some("not in it".to_owned()), ..HistoryQuery::default() }), ask);
    module.case("page_after_10000", page(HistoryQuery { limit: Some(50), before: Some(HistoryId::new("dictation-10000")), ..HistoryQuery::default() }), ask);

    together(module, &folder, &lines);
    full_disk(module, &folder, &lines);
    fs::remove_dir_all(&folder).unwrap();
}

fn wrong(module: &mut Module, name: &str, asked: usize, why: Option<String>) {
    println!("{:<48} {asked:>9} {:>7}", format!("engine.history_store.{name}"), u8::from(why.is_some()));
    if let Some(why) = why {
        println!("  {why}");
        module.wrong += 1;
    }
}

/// Both write one History at the same time: Rust saves while Blood saves, deletes and tidies, then the
/// other way round. Nothing that was saved may be lost, and no line cut.
fn together(module: &mut Module, folder: &Path, lines: &Lines) {
    const EACH: usize = 60;
    let policy = HistoryPolicy { enabled: true, max_entries: None, retention_days: Some(30) };
    let step = |what: &str, id: String, days: u64| {
        let mut entry: HistoryEntry = serde_json::from_str(&lines.entries[0]).unwrap();
        entry.id = HistoryId::new(id.clone());
        entry.created_at = lines.now - days * DAY;
        Step { what: what.to_owned(), query: HistoryQuery::default(), policy: policy.clone(), entry: Some(entry), id: HistoryId::new(id), now: lines.now }
    };
    let saves = |who: &str| (0..EACH).map(|i| step("append", format!("{who}-{i}"), 0)).collect::<Vec<_>>();
    let tidies = |who: &str| {
        let round = |i: usize| [step("append", format!("{who}-gone-{i}"), 0), step("append", format!("{who}-old-{i}"), 90), step("delete", format!("{who}-gone-{i}"), 0), step("apply_policy", String::new(), 0), step("append", format!("{who}-{i}"), 0)];
        (0..EACH / 4).flat_map(round).collect::<Vec<_>>()
    };
    for (round, (rust, blood)) in [(saves("rust"), tidies("blood")), (tidies("rust"), saves("blood"))].into_iter().enumerate() {
        let shared = folder.join(format!("shared-{round}"));
        fs::create_dir_all(&shared).unwrap();
        // One long blank line, so that every tidy writes the whole file again.
        fs::write(shared.join("history.jsonl"), format!("{{\"schema_version\":2}}\n{}\n", " ".repeat(70_000))).unwrap();
        let expected = rust.iter().chain(&blood).filter(|step| step.what == "append" && !step.id.as_str().contains("gone") && !step.id.as_str().contains("old")).count();
        let ours = Steps { place: Place { folder: shared.clone(), files: Vec::new(), mode: 0o700 }, has_legacy: false, steps: rust };
        let theirs = serde_json::to_string(&Steps { steps: blood, ..ours.clone() }).unwrap();
        let said = std::thread::scope(|scope| {
            let folder = &shared;
            scope.spawn(move || {
                let mut store = store(folder, false);
                for step in &ours.steps {
                    match step.what.as_str() {
                        "append" => assert!(store.append(step.entry.as_ref().unwrap(), &step.policy).unwrap()),
                        "delete" => assert!(store.delete(&step.id).unwrap(), "{} was lost", step.id),
                        _ => drop(store.apply_policy(&step.policy, step.now).unwrap()),
                    }
                }
            });
            module.answer("on_shared", &theirs)
        });
        let text = fs::read_to_string(shared.join("history.jsonl")).unwrap();
        let ids: std::collections::BTreeSet<String> = text.lines().skip(1).filter(|line| !line.trim().is_empty()).map(|line| serde_json::from_str::<HistoryEntry>(line).expect(line).id.to_string()).collect();
        let words = text.contains("gone") || text.contains("-old-");
        // The last old entry may have come after the last tidy of the other side.
        let why = (said != "[]" || ids.len() != expected || words).then(|| format!("Blood said {said}, {} of {expected} are there, removed words stayed: {words}", ids.len()));
        wrong(module, &format!("together_{round}"), expected, why);
    }
}

/// The disk is full in the middle of a save. The kernel stops the write where the file may grow no
/// further, as in the Rust test.
fn full_disk(module: &mut Module, folder: &Path, lines: &Lines) {
    let entry: Value = serde_json::from_str(&lines.entries[0]).unwrap();
    let main = format!("{{\"schema_version\":2}}\n{entry}\n");
    let blank = format!("{main}{}\n", " ".repeat(70_000));
    let legacy = format!("{{\"entries\":[{},{},{}]}}", lines.entries[1], lines.entries[2], lines.entries[3]);
    let mut differ = None;
    let mut asked = 0;
    // SAFETY: only this process gets the limit, and it is taken back below.
    unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN) };
    for what in ["append", "apply_policy", "delete", "clear"] {
        for room in [0, 1, 20, 300, 700, 3_000] {
            for (text, has_legacy) in [(&main, false), (&main, true), (&blank, false), (&blank, true)] {
                let limit = text.len().max(if has_legacy { legacy.len() } else { 0 }) + room;
                let mut step = lines.step(&[what], &mut Random::new(what));
                step.policy = HistoryPolicy { enabled: true, max_entries: None, retention_days: None };
                let mut files = vec![File::new("history.jsonl", text.clone())];
                if has_legacy { files.push(File::new("history.json", legacy.clone())) }
                let input = Steps { place: Place { folder: folder.to_owned(), files, mode: 0o700 }, has_legacy: true, steps: vec![step] };
                let asks = [serde_json::to_string(&input).unwrap()];
                let ours = limited(limit, || steps(&input));
                let theirs: Value = serde_json::from_str(&limited(limit, || module.answer("change", &asks[0]))).unwrap();
                asked += 1;
                if ours != theirs && differ.is_none() {
                    let short = |v: &Value| v.to_string().replace(&" ".repeat(1_000), "").chars().take(900).collect::<String>();
                    differ = Some(format!("{what} with room for {room}\n  Rust  {}\n  Blood {}", short(&ours), short(&theirs)));
                }
            }
        }
    }
    wrong(module, "full_disk", asked, differ);
}

fn limited<T>(size: usize, f: impl FnOnce() -> T) -> T {
    let mut old = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: both point to a limit that lives here.
    unsafe {
        assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut old), 0);
        assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &libc::rlimit { rlim_cur: size as u64, ..old }), 0);
    }
    let out = f();
    // SAFETY: as above.
    unsafe { assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &old), 0) };
    out
}
