use super::models_download::left;
use crate::table::Module;
use crate::texts::{Random, changed_json};
use crate::wire::plain;
use inflect_core::{DataPaths, InflectError, ModelId, ModelKind, ModelSpec};
use open_models::{DownloadCancel, ModelDownloader, ModelStore, builtin_catalog};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone)]
struct File {
    name: String,
    text: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Step {
    /// `installed`, `find`, `remove`, `usage`, `import`, `import_as`, `pull`, `pull_spec` or `space`.
    what: String,
    /// An id, or a file below the folder.
    of: String,
    kind: ModelKind,
    spec: Option<ModelSpec>,
}

#[derive(Serialize, Deserialize)]
struct Work {
    folder: PathBuf,
    files: Vec<File>,
    manifest: Option<String>,
    steps: Vec<Step>,
}

const MANIFEST: &str = r#"{"version":1,"entries":[{"model":{"spec":{"id":"ours","kind":"Llm","name":"Ours","source":{"Url":{"url":"https://example.com/ours"}},"sha256":null,"size_bytes":10,"license":"MIT","languages":["en"],"capabilities":{"vocabulary_hints":false,"word_timings":false,"streaming":false},"description":null,"recommended":false,"benchmarks":null},"path":"{root}/models/ours.gguf","size_bytes":10,"sha256":"ab","installed_at":5},"managed_file":true},{"model":{"spec":{"id":"theirs","kind":"Speech","name":"Theirs","source":{"LocalFile":{"path":"{root}/theirs.gguf"}},"size_bytes":10,"license":"local"},"path":"{root}/theirs.gguf","size_bytes":10,"sha256":null,"installed_at":6},"managed_file":false},{"model":{"spec":{"id":"outside","kind":"Llm","name":"Outside","source":{"Url":{"url":"https://example.com/x"}},"size_bytes":10,"license":"MIT"},"path":"{root}/models-2/x.gguf","size_bytes":10,"sha256":null,"installed_at":7},"managed_file":true}]}"#;

fn gguf(arch: &str, name: &str) -> String {
    let mut out = "GGUF\u{3}\0\0\0\u{1}\0\0\0\0\0\0\0\u{4}\0\0\0\0\0\0\0".to_owned();
    let mut text = |key: &str, value: &str| {
        for (text, kind) in [(key, "\u{8}\0\0\0"), (value, "")] {
            out.push(char::from(u8::try_from(text.len()).unwrap()));
            out += "\0\0\0\0\0\0\0";
            out += text;
            out += kind;
        }
    };
    text("general.architecture", arch);
    text("general.name", name);
    text("general.license", " ");
    text(&format!("{arch}.block_count"), "a");
    out
}

fn step(random: &mut Random, catalog: &[ModelSpec]) -> Step {
    let ids = ["ours", "theirs", "outside", "none", "local-theirs", "local-theirs-2", "a/b"];
    let known = random.pick(catalog);
    let files = ["theirs.gguf", "models/ours.gguf", "none.gguf", "models", "a link.gguf", "Ünter  weg_.v1.gguf", ".gguf", "words.txt"];
    let what = *random.pick(&["installed", "find", "remove", "remove", "usage", "import", "import_as", "import_as", "pull", "pull_spec", "pull_spec", "space"]);
    let of = match what {
        "import" | "import_as" => random.pick(&files).to_string(),
        "pull" => "none".to_owned(),
        _ if random.one_in(3) => known.id.to_string(),
        _ => random.pick(&ids).to_string(),
    };
    let source = match random.below(6) {
        0 => json!({"LocalFile": {"path": format!("{{root}}/{}", random.pick(&files))}}),
        1 | 2 => json!({"Url": {"url": "http://127.0.0.1:1/x"}}),
        _ => json!({"HuggingFace": {"repo": random.pick(&["Acme/My Model", "a.b/c--d", "x/ -."]), "revision": "main", "filename": random.pick(&["a.gguf", "q/ü b.gguf", "..", ".hid", "x/", "a:b*c?.gguf"])}}),
    };
    let spec = match random.below(4) {
        0 => known.clone(),
        n => serde_json::from_value(json!({
            "id": if n == 1 { of.as_str() } else { *random.pick(&["Wild  Id!", "x.gguf", "-.-", "é"]) },
            "kind": random.pick(&["Llm", "Speech", "Speaker"]), "name": "N", "source": source, "size_bytes": random.pick(&[0, 10]), "license": "MIT",
        })).unwrap(),
    };
    Step { what: what.to_owned(), of, kind: *random.pick(&[ModelKind::Speech, ModelKind::Llm]), spec: Some(spec) }
}

fn work(folder: &Path, random: &mut Random, manifests: &[String], catalog: &[ModelSpec]) -> Work {
    let mut files = vec![
        File { name: "theirs.gguf".to_owned(), text: gguf("whisper", "Theirs") },
        File { name: "Ünter  weg_.v1.gguf".to_owned(), text: gguf("qwen3", " ") },
        File { name: "words.txt".to_owned(), text: "no model at all, though it is long enough".to_owned() },
        File { name: ".gguf".to_owned(), text: gguf("bert", "") },
    ];
    let mut more = |random: &mut Random, name: &str, text: &str| if random.one_in(2) { files.push(File { name: name.to_owned(), text: text.to_owned() }) };
    more(random, "models/ours.gguf", "0123456789");
    more(random, "models/ours.gguf.part", "0123");
    more(random, "models-2/x.gguf", "0123456789");
    more(random, "models/stray.gguf", "stray");
    more(random, "models/.manifest.1.2.tmp", "{");
    more(random, "models/none.gguf", "0123456789");
    more(random, "models/folder/a.gguf", "deep");
    for spec in catalog {
        if let inflect_core::ModelSource::HuggingFace { filename, .. } = &spec.source {
            if random.one_in(6) { more(random, &format!("models/{filename}"), "of another size") }
        }
    }
    Work {
        folder: folder.to_owned(),
        files,
        manifest: match random.below(8) { 0 => None, 1 | 2 => Some(random.pick(manifests).clone()), _ => Some(MANIFEST.to_owned()) },
        steps: (0..=random.below(5)).map(|_| step(random, catalog)).collect(),
    }
}

/// The text of a list with the times of now left out.
fn timeless(text: &str) -> String {
    let line = |line: &str| match line.split_once("\"installed_at\": ") {
        Some((before, time)) if time.len() >= 10 => format!("{before}now"),
        _ => line.to_owned(),
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let folder = std::env::temp_dir().canonicalize().unwrap().join(format!("onset-compare-store-{}", std::process::id()));
    let words = ["ours", "theirs", "{root}/models/ours.gguf", "{root}/models/../theirs.gguf", "{root}/models", ""].map(str::to_owned);
    let manifests = changed_json(&[MANIFEST.to_owned()], &words, 500, &mut random);
    let catalog = builtin_catalog().unwrap();
    let some: Vec<Work> = (0..700).map(|_| work(&folder, &mut random, &manifests, &catalog)).collect();
    module.case("steps", some, |work| {
        let root = work.folder.join("rusty"); // As long as the name on the other side, which a cut text shows.
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("models/folder")).unwrap();
        fs::create_dir_all(root.join("models-2")).unwrap();
        let place = root.to_str().unwrap().to_owned();
        for file in &work.files { fs::write(root.join(&file.name), &file.text).unwrap() }
        std::os::unix::fs::symlink(root.join("theirs.gguf"), root.join("a link.gguf")).unwrap();
        if let Some(text) = &work.manifest { fs::write(root.join("models/manifest.json"), text.replace("{root}", &place)).unwrap() }
        // One more step would go to the network, so every download is cancelled before it starts.
        let cancel = DownloadCancel::new();
        cancel.cancel();
        let downloader = ModelDownloader::new().with_progress_interval(Duration::from_secs(1_000)).with_min_free_margin(u64::MAX);
        let store = ModelStore::with_downloader(DataPaths::from_root(&root), downloader);
        fn as_text<T: Serialize>(result: Result<T, InflectError>) -> Result<String, InflectError> { result.map(|value| serde_json::to_string_pretty(&value).unwrap()) }
        let mut told: Vec<String> = Vec::new();
        for step in &work.steps {
            let id = ModelId::new(step.of.clone());
            let path = root.join(&step.of);
            let spec: Option<ModelSpec> = step.spec.as_ref().map(|spec| serde_json::from_str(&serde_json::to_string(spec).unwrap().replace("{root}", &place)).unwrap());
            let result = match step.what.as_str() {
                "installed" => as_text(store.list_installed()),
                "find" => as_text(store.resolve_path(&id)),
                "remove" => as_text(store.remove(&id)),
                "usage" => as_text(store.disk_usage()),
                "import" => as_text(store.import_local(&path)),
                "import_as" => as_text(store.import_local_as(&path, step.kind)),
                "pull" => as_text(store.pull_cancellable(&id, &cancel, &mut |_| {})),
                "pull_spec" => as_text(store.pull_spec(spec.as_ref().unwrap(), &cancel, &mut |_| {})),
                _ => as_text(store.space_short(spec.as_ref().unwrap()).map(|short| short.is_some_and(|short| short.needed == u64::MAX && short.free > 0))),
            };
            told.push(match result {
                Ok(value) => timeless(&value.replace(&place, "{root}")),
                Err(why) => plain(&why.to_string().replace(&place, "{root}")),
            });
        }
        let manifest = fs::read_to_string(root.join("models/manifest.json")).unwrap_or_default().replace(&place, "{root}");
        let locks = if root.join("models/.locks").exists() { left(&root.join("models/.locks")) } else { Vec::new() };
        json!({"told": told, "left": left(&root.join("models")).into_iter().filter(|file| file[0] != "manifest.json").collect::<Vec<_>>(), "outside": left(&root), "locks": locks, "manifest": timeless(&manifest)})
    });
    fs::remove_dir_all(&folder).unwrap();
}
