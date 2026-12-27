//! What the stores are compared with: a folder with files in it, a few steps, and all that is in the
//! folder afterwards. Not a module of its own: it has the two functions of `storage` that others call.

use crate::table::Module;
use inflect_core::InflectError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone)]
pub struct Spoil {
    pub at: usize,
    pub byte: u8,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct File {
    pub name: String,
    pub text: String,
    /// Bytes that a failing disk changed, so that it need not be UTF-8 any more.
    pub spoiled: Vec<Spoil>,
    /// Who may read it, or none for a folder in its place.
    pub mode: Option<u32>,
}

impl File {
    pub fn new(name: &str, text: impl Into<String>) -> Self {
        Self { name: name.to_owned(), text: text.into(), spoiled: Vec::new(), mode: Some(0o600) }
    }
}

/// A folder that each side makes for itself, `rusty` and `blood`.
#[derive(Serialize, Deserialize, Clone)]
pub struct Place {
    pub folder: PathBuf,
    pub files: Vec<File>,
    /// Who may do what in it.
    pub mode: u32,
}

pub fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().canonicalize().unwrap().join(format!("onset-compare-{name}-{}", std::process::id()))
}

fn allow(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

impl Place {
    pub fn root(&self) -> PathBuf {
        self.folder.join("rusty")
    }

    pub fn make(&self) -> PathBuf {
        let root = self.root();
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for file in &self.files {
            let path = root.join(&file.name);
            let Some(mode) = file.mode else {
                fs::create_dir_all(path).unwrap();
                continue;
            };
            let mut bytes = file.text.clone().into_bytes();
            for spoil in &file.spoiled {
                if let Some(byte) = bytes.get_mut(spoil.at) { *byte = spoil.byte }
            }
            fs::write(&path, bytes).unwrap();
            allow(&path, mode);
        }
        allow(&root, self.mode);
        root
    }

    /// Every file that is there now, with who may read it. Names have no numbers that differ by chance.
    pub fn left(&self) -> Vec<Value> {
        let root = self.root();
        allow(&root, 0o700);
        let mut all: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let mut name = entry.file_name().into_string().unwrap();
                if let Some(at) = name.find(".unreadable-") { name.truncate(at + 12) }
                let kind = entry.metadata().unwrap();
                let mode = if kind.is_file() { format!("{:03o}", kind.permissions().mode() & 0o777) } else { "a folder".to_owned() };
                if kind.is_file() { allow(&entry.path(), 0o600) }
                let bytes = if kind.is_file() { fs::read(entry.path()).unwrap() } else { Vec::new() };
                (name, mode, bytes.len(), String::from_utf8_lossy(&bytes).into_owned())
            })
            .collect();
        all.sort_by(|a, b| (&a.0, &a.3).cmp(&(&b.0, &b.3)));
        all.into_iter().map(|(name, mode, size, text)| json!({"name": name, "mode": mode, "size": size, "text": text})).collect()
    }

    pub fn said<T: Serialize>(&self, result: Result<T, InflectError>) -> String {
        match result {
            Ok(value) => serde_json::to_string_pretty(&value).unwrap(),
            Err(why) => {
                let text = why.to_string().replace(self.root().to_str().unwrap(), "{root}");
                // What is wrong with the JSON is told in other words.
                match text.find("error: parse ") {
                    Some(at) => text[..text[at + 13..].find(": ").map_or(text.len(), |end| at + 13 + end)].to_owned(),
                    None => text,
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Write {
    place: Place,
    path: String,
    text: String,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let folder = temporary("storage");
    let writes: Vec<Write> = (0..400)
        .map(|_| {
            let mut files = vec![File::new("a file", "x"), File::new("there.json", "old")];
            files[1].mode = *random.pick(&[Some(0o600), Some(0o644), Some(0o400), None]);
            let place = Place { folder: folder.clone(), files, mode: *random.pick(&[0o700, 0o700, 0o700, 0o500]) };
            let path = *random.pick(&["there.json", "new.json", "deep/er/new.json", "a file/new.json", "deep//new.json", "é.json"]);
            Write { place, path: path.to_owned(), text: random.pick(&["", "new\n", "🙂"]).to_string() }
        })
        .collect();
    module.case("write", writes, |write| {
        let path = write.place.make().join(&write.path);
        let result = write.place.said(open_engine::storage::write_bytes_atomic(&path, write.text.as_bytes()));
        // The name of the unfinished copy has a number in it.
        let result = result.split(".tmp.").next().unwrap().to_owned();
        json!({"said": result, "left": write.place.left()})
    });
    fs::remove_dir_all(&folder).unwrap();
}
