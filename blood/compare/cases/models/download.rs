use crate::table::Module;
use crate::texts::Random;
use crate::wire::{Reply, Seen, Server, BROKE, plain};
use inflect_core::{DownloadPhase, ModelSpec};
use open_models::{DownloadCancel, ModelDownloader};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Serialize, Deserialize)]
struct Work {
    /// Each side makes a folder of its own in it.
    folder: PathBuf,
    base: String,
    spec: ModelSpec,
    /// What an earlier try left, and what is at the place of the model already.
    part: Option<String>,
    there: Option<String>,
    margin: u64,
    stall_ms: u64,
    /// Cancelled before it starts, or when the first piece should come.
    cancelled: bool,
    cancel_at_download: bool,
}

fn sha(text: &str) -> String {
    Sha256::digest(text).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What the server does with a wish for a part of the file.
#[derive(Clone, Copy)]
enum Ranges {
    Good,
    NoTotal,
    Ignored,
    Shifted,
    Unreadable,
    Refused,
}

fn work(folder: &Path, server: &Server, random: &mut Random) -> Work {
    let whole: String = (0..*random.pick(&[10_usize, 1_000, 200_000])).map(|n| char::from(b'a' + (n * n % 23) as u8)).collect();
    let served = match random.below(12) {
        0 => format!("{whole}!"),
        1 => whole.to_uppercase(),
        2 => whole[..whole.len() - 1].to_owned(),
        _ => whole.clone(),
    };
    let left = |random: &mut Random| {
        let at = random.below(whole.len());
        match random.below(12) {
            0 => format!("{whole}more"),
            1 => whole.clone(),
            2 => whole.to_uppercase(),
            3 => String::new(),
            4 => "z".repeat(at),
            _ => whole[..at].to_owned(),
        }
    };
    let part = random.one_in(2).then(|| left(random));
    let there = random.one_in(8).then(|| left(random));
    let ranges = *random.mostly(&[Ranges::Good], &[Ranges::NoTotal, Ranges::Ignored, Ranges::Shifted, Ranges::Unreadable, Ranges::Refused]);
    let status = *random.mostly(&[200], &[200, 206, 204, 403, 404, 429, 500, 503]);
    let hops = *random.mostly(&[0], &[1, 1, 2, 10, 11]);
    let to = *random.mostly(&["{here}/file"], &["", "nowhere"]);
    let how = Reply::new(0, vec![0; served.len()]).sent(random);
    let stalls = random.one_in(60);
    let how = if stalls { Reply { pieces: 2, pause: Duration::from_millis(500), ..how } } else { how };
    let file = served.clone();
    let base = server.script(move |seen: &Seen, before| {
        if before < hops {
            let reply = Reply::new([301, 302, 303, 307, 308][before % 5], "moved");
            return if to.is_empty() { reply } else { reply.header("location", to) };
        }
        if status != 200 { return Reply::new(status, "no") }
        let from = seen.headers.iter().find(|(name, _)| name == "range").and_then(|(_, range)| range.strip_prefix("bytes=")?.strip_suffix('-')?.parse::<usize>().ok());
        let all = file.len();
        let whole = Reply { status: 200, body: file.clone().into_bytes(), ..how.clone() };
        let Some(from) = from else { return whole };
        if matches!(ranges, Ranges::Ignored) { return whole }
        if from >= all || matches!(ranges, Ranges::Refused) {
            return Reply::new(416, "").header("content-range", &if matches!(ranges, Ranges::Unreadable) { "bytes *".to_owned() } else { format!("bytes */{all}") });
        }
        let range = match ranges {
            Ranges::NoTotal => format!("bytes {from}-{}/*", all - 1),
            Ranges::Shifted => format!("bytes {}-{}/{all}", from + 1, all - 1),
            Ranges::Unreadable => "bytes x-y/z".to_owned(),
            _ => format!("bytes {from}-{}/{all}", all - 1),
        };
        Reply { status: 206, body: file.as_bytes()[from..].to_vec(), ..how.clone() }.header("content-range", &range)
    });
    let right = sha(&whole);
    let sum = random.mostly(&[json!(right), json!(right.to_uppercase()), json!(format!(" {right}\n"))], &[json!(null), json!(sha("no")), json!("")]).clone();
    let size = *random.mostly(&[whole.len() as u64], &[0, 0, whole.len() as u64 + 1]);
    let source = random.mostly(&[json!({"Url": {"url": format!("{base}/file")}})], &[json!({"Url": {"url": "ftp://x"}}), json!({"LocalFile": {"path": "/m"}}), json!({"Url": {"url": "http://127.0.0.1:1/x"}})]).clone();
    Work {
        folder: folder.to_owned(),
        base,
        spec: serde_json::from_value(json!({"id": "m", "kind": "Llm", "name": "M", "source": source, "sha256": sum, "size_bytes": size, "license": "MIT"})).unwrap(),
        part,
        there,
        margin: *random.mostly(&[0], &[1 << 24, u64::MAX]),
        stall_ms: if stalls { 150 } else { 5_000 },
        cancelled: random.one_in(30),
        cancel_at_download: random.one_in(20),
    }
}

/// What is in the folder afterwards.
pub fn left(folder: &Path) -> Vec<Value> {
    let mut all: Vec<(String, String)> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let text = if entry.path().is_file() { sha(&fs::read_to_string(entry.path()).unwrap()) } else { "a folder".to_owned() };
            (entry.file_name().into_string().unwrap(), text)
        })
        .collect();
    all.sort();
    all.into_iter().map(|(name, text)| json!([name, text])).collect()
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let server = Server::start();
    let folder = std::env::temp_dir().join(format!("onset-compare-models-{}", std::process::id()));
    let some: Vec<Work> = (0..1_000).map(|_| work(&folder, &server, &mut random)).collect();
    let ask = |work: &Work| {
        let root = work.folder.join("rusty"); // As long as the name on the other side, which a cut text shows.
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for (name, text) in [("m.gguf.part", &work.part), ("m.gguf", &work.there)] {
            if let Some(text) = text { fs::write(root.join(name), text).unwrap() }
        }
        let cancel = DownloadCancel::new();
        if work.cancelled { cancel.cancel() }
        let downloader = ModelDownloader::new()
            .with_progress_interval(Duration::from_secs(1_000))
            .with_min_free_margin(work.margin)
            .with_read_timeout(Duration::from_millis(work.stall_ms));
        let place = root.to_str().unwrap().to_owned();
        let shown = |text: &str| plain(&text.replace(&place, "{root}"));
        let mut told = Vec::new();
        let result = downloader.download_cancellable(&work.spec, &root.join("m.gguf"), &cancel, &mut |progress| {
            if work.cancel_at_download && matches!(progress.phase, DownloadPhase::Downloading) { cancel.cancel() }
            let (phase, why) = match &progress.phase {
                DownloadPhase::Failed { message } => ("Failed".to_owned(), shown(message)),
                other => (format!("{other:?}"), String::new()),
            };
            told.push(json!([progress.model_id.as_str(), progress.downloaded_bytes.to_string(), progress.total_bytes.map_or_else(String::new, |all| all.to_string()), phase, why]));
        });
        let broke = matches!(&result, Err(why) if plain(&why.to_string()).contains(BROKE));
        let mut left = left(&root);
        // Whether that is before or after the first bytes, and after how many, is up to the system.
        if broke {
            left.retain(|file| file[0] != "m.gguf.part");
            told.clear();
        }
        let (value, said) = match result {
            Ok(got) => (json!({"path": shown(got.path.to_str().unwrap()), "size_bytes": got.size_bytes, "sha256": got.sha256, "already_installed": got.already_installed}), String::new()),
            Err(why) => (json!(null), shown(&why.to_string())),
        };
        (json!({"value": value, "said": said, "told": told, "left": left, "seen": server.seen(&work.base)}), value.is_object())
    };
    let good = some.iter().filter(|work| ask(work).1).count();
    assert!((250..850).contains(&good), "{good} arrive");
    module.case("download", some, |work| ask(work).0);
    fs::remove_dir_all(&folder).unwrap();
}
