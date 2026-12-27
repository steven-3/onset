use super::update_check::plain;
use crate::table::Module;
use crate::texts::Random;
use inflect_core::{BuildChannel, BuildInfo, UpdateChannel};
use open_update::{
    Asset, AvailableUpdate, StagedUpdate, UpdatePolicy, download_update_with_policy, remove_stale_staged_files, verify_staged,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

const ASSET: &str = "https://github.com/steven-3/onset/releases/download/nightly/";

#[derive(Serialize, Deserialize, Clone)]
struct File {
    name: String,
    text: String,
}

#[derive(Serialize, Deserialize)]
struct Work {
    /// Each side makes a folder of its own in it.
    folder: PathBuf,
    /// What lies beside the feed as `Onset.zip`.
    served: Option<String>,
    url: String,
    name: String,
    size: u64,
    sha256: String,
    build: u64,
    staged: Vec<File>,
}

fn sha(text: &str) -> String {
    Sha256::digest(text).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn work(folder: &Path, random: &mut Random) -> Work {
    let texts = ["the app".to_owned(), "x".repeat(200_000), "Y".to_owned(), String::new()];
    let app = random.mostly(&texts[..2], &texts[2..]).clone();
    let served = match random.below(8) {
        0 => None,
        1 => Some(app[..app.len() / 2].to_owned()),
        2 => Some(format!("{app}!")),
        3 => Some(app.replacen(['t', 'x'], "z", 1)),
        _ => Some(app.clone()),
    };
    let right = sha(&app);
    let name = |random: &mut Random| (*random.mostly(&["7-Onset.zip", "6-Onset.zip", "8-Onset.zip"], &["notes.txt", "7-Onset.zip.part.1.2", "+5-a", "-1-a", "99999999999999999999-a", "7", "5-", "0-b.part.", "007-a"])).to_owned();
    let mut staged: Vec<File> = (0..random.below(4))
        .map(|_| File { name: name(random), text: random.pick(&[app.clone(), "old".to_owned()]).clone() })
        .collect();
    staged.sort_by(|a, b| a.name.cmp(&b.name));
    staged.dedup_by(|a, b| a.name == b.name);
    Work {
        folder: folder.to_owned(),
        served,
        url: format!("{ASSET}{}", random.mostly(&["Onset.zip"], &["../Onset.zip", "Other.zip", "Onset.zip?a", ""])),
        name: random.mostly(&["Onset.zip"], &["Other.zip", ""]).to_string(),
        size: *random.mostly(&[app.len() as u64], &[0, 1, u64::MAX, app.len() as u64 + 1, 2_147_483_649]),
        sha256: random.mostly(&[right.clone(), right.to_uppercase()], &[format!(" {right}"), sha("no"), "short".to_owned(), String::new()]).clone(),
        build: *random.mostly(&[7], &[0, 6, 8, u64::MAX]),
        staged,
    }
}

/// What is in the folder afterwards. A download that stopped half way has another name each time.
fn left(folder: &Path) -> Vec<File> {
    let mut all: Vec<File> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .map(|entry| {
            let entry = entry.unwrap();
            File { name: entry.file_name().into_string().unwrap(), text: sha(&fs::read_to_string(entry.path()).unwrap()) }
        })
        .collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

fn fresh(work: &Work) -> (PathBuf, PathBuf) {
    let root = work.folder.join("rust");
    let _ = fs::remove_dir_all(&root);
    let staging = root.join("staging");
    fs::create_dir_all(&staging).unwrap();
    for file in &work.staged {
        fs::write(staging.join(&file.name), &file.text).unwrap();
    }
    if let Some(served) = &work.served {
        fs::write(root.join("Onset.zip"), served).unwrap();
    }
    (root, staging)
}

fn running(build: u64) -> BuildInfo {
    BuildInfo { version: "0.1.0", build, channel: BuildChannel::Stable }
}

fn as_staged(work: &Work, path: PathBuf) -> StagedUpdate {
    StagedUpdate {
        channel: UpdateChannel::Nightly,
        version: "0.2.0".to_owned(),
        build: 7,
        commit: "c".to_owned(),
        notes_url: "n".to_owned(),
        asset_path: path,
        size: work.size,
        sha256: work.sha256.clone(),
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let folder = std::env::temp_dir().join(format!("onset-compare-download-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    // Few, because every one that succeeds goes all the way to the disk, on both sides.
    let some = |random: &mut Random, n: usize| (0..n).map(|_| work(&folder, random)).collect::<Vec<_>>();
    module.case("download", some(&mut random, 60), |work| {
        let (root, staging) = fresh(work);
        let update = AvailableUpdate {
            channel: UpdateChannel::Nightly,
            version: "0.2.0".to_owned(),
            build: 7,
            commit: "c".to_owned(),
            published: "p".to_owned(),
            notes_url: "n".to_owned(),
            asset: Asset { url: work.url.clone(), size: work.size, sha256: work.sha256.clone() },
            asset_filename: work.name.clone(),
        };
        let policy = UpdatePolicy::production_with_feed_override(Some(format!("file://{}/", root.display()))).unwrap();
        let (staged, said) = match download_update_with_policy(&update, &staging, running(1), &policy) {
            Ok(s) => {
                assert_eq!(s.asset_path, staging.join("7-Onset.zip"));
                (Some(json!({"version": s.version, "build": s.build, "commit": s.commit, "notes_url": s.notes_url, "channel": s.channel, "size": s.size, "sha256": s.sha256})), String::new())
            }
            Err(why) => (None, plain(&why)),
        };
        json!({"staged": staged, "said": said, "left": left(&staging)})
    });
    module.case("verify_staged", some(&mut random, 400), |work| {
        let (root, _) = fresh(work);
        verify_staged(&as_staged(work, root.join("Onset.zip"))).map_or_else(|why| plain(&why), |()| String::new())
    });
    module.case("remove_stale", some(&mut random, 300), |work| {
        let (_, staging) = fresh(work);
        fs::create_dir(staging.join("3-folder")).unwrap();
        remove_stale_staged_files(&staging, running(work.build));
        fs::remove_dir(staging.join("3-folder")).expect("a folder stays");
        left(&staging)
    });
    fs::remove_dir_all(&folder).unwrap();
}
