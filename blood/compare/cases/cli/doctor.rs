use crate::table::Module;
use inflect_core::{DataPaths, InstalledModel, ModelId, PermissionKind, PermissionState};
use open_cli::doctor::inside as rust;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;

#[derive(Serialize, Deserialize)]
struct Models {
    active: Option<ModelId>,
    all: Vec<InstalledModel>,
}

#[derive(Serialize, Deserialize)]
struct Right {
    kind: PermissionKind,
    state: PermissionState,
}

#[derive(Serialize, Deserialize)]
struct Homes {
    root: String,
    local: String,
    models: Option<String>,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let made = |id: usize, kind: &str, recommended: bool| -> InstalledModel {
        serde_json::from_value(json!({
            "spec": {
                "id": format!("m{id}"), "kind": kind, "name": "M", "source": { "LocalFile": { "path": "/m" } }, "sha256": null, "size_bytes": 1,
                "license": "MIT", "languages": [], "description": null, "recommended": recommended, "benchmarks": null,
            },
            "path": format!("/models/m {id}.gguf"), "size_bytes": 1, "sha256": null, "installed_at": 1,
        }))
        .unwrap()
    };
    let installed: Vec<Models> = (0..5_000)
        .map(|_| {
            let all = (0..random.below(5)).map(|n| made(n, random.pick(&["Speech", "Llm", "Speaker"]), random.one_in(3))).collect();
            Models { active: (!random.one_in(3)).then(|| ModelId::new(format!("m{}", random.below(5)))), all }
        })
        .collect();
    module.case("model", installed, |it| rust::model(it.active.as_ref(), &it.all));
    let mut states = Vec::new();
    for kind in [PermissionKind::Microphone, PermissionKind::Accessibility, PermissionKind::InputMonitoring] {
        for state in [PermissionState::Granted, PermissionState::Denied, PermissionState::NotDetermined] {
            states.push(Right { kind, state });
        }
    }
    module.case("permission", states, |it| rust::permission(it.kind, it.state, it.kind == PermissionKind::Microphone));
    let homes = [("/a", "/a", None), ("/a b", "/c", None), ("/a", "/a", Some("/m\u{e9}")), ("/a/", "/a", None), ("a", "a", Some("")), ("/x", "/y", Some("m"))];
    module.case("folders", homes.map(|(root, local, models)| Homes { root: root.to_owned(), local: local.to_owned(), models: models.map(str::to_owned) }), |it| {
        let paths = DataPaths::from_roots(&it.root, &it.local);
        rust::folders(&match &it.models {
            Some(dir) => paths.with_models_dir(dir),
            None => paths,
        })
    });

    let dir = std::env::temp_dir().join(format!("onset-blood-doctor-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("in")).unwrap();
    fs::write(dir.join("file"), "x").unwrap();
    std::os::unix::fs::symlink(dir.join("nowhere"), dir.join("lost")).unwrap();
    let here = dir.to_string_lossy().into_owned();
    let mut paths: Vec<String> = ["", "/", "//", "a", "a/b/c", "src", "src/main.rs", "src/main.rs/x", "nope/x/", ".", "..", "/nope/x"].map(str::to_owned).to_vec();
    for end in ["", "/", "/in", "/in/", "/in/a/b", "/file", "/file/a", "/file/a/b/", "/lost", "/lost/a", "/new", "/new//more", "/in/./x"] {
        paths.push(format!("{here}{end}"));
    }
    module.case("is_folder", paths, |path| rust::is_folder(path));

    let lines = [
        "2026-12-19T10:00:00.000Z event=readiness trigger=launch", "  T event=readiness  trigger=x \r", "T event=dictation.started session=1", "T event=dictation.delivered",
        "event=readiness first", "", " ", "T event=readinessx", "T event=model.loaded", "\u{a0}T event=dictation.x \u{a0}",
    ];
    let mut logs = Vec::new();
    for n in 0..400 {
        let path = dir.join(format!("{n}.log"));
        for (at, path) in [path.clone(), dir.join(format!("{n}.log.1"))].iter().enumerate() {
            if random.one_in(5) {
                continue;
            }
            let mut text = (0..random.below(6)).map(|_| *random.pick(&lines)).collect::<Vec<_>>().join("\n").into_bytes();
            if random.one_in(9) {
                text.push(0xff);
            }
            if at == 0 && random.one_in(3) {
                text.push(b'\n');
            }
            fs::write(path, text).unwrap();
        }
        logs.push(path.to_string_lossy().into_owned());
    }
    module.case("last_lines", logs, |log| rust::last_lines(log));
    let _ = fs::remove_dir_all(&dir);
}
