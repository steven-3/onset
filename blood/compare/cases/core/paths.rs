use crate::table::Module;
use inflect_core::DataPaths;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Env {
    home: Option<String>,
    inflect_home: Option<String>,
    models_dir: Option<String>,
}

fn places(p: &DataPaths) -> Value {
    json!({"root": p.root(), "local_root": p.local_root(), "models_dir": p.models_dir(),
        "settings": p.settings_path(), "history": p.history_path(),
        "legacy_history": p.legacy_history_path(), "vocab": p.vocab_path(),
        "logs": p.logs_dir(), "log": p.log_path(), "updates": p.updates_dir()})
}

/// `DataPaths::resolve` reads the variables of this process, which has one thread that does.
fn set(name: &str, value: Option<&String>) {
    // SAFETY: only the thread that runs the cases reads or writes a variable.
    unsafe {
        match value {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
    }
}

pub fn cases(module: &mut Module) {
    let mut texts: Vec<String> = module.some_texts(3_000);
    texts.extend(["/a/", "/a//b/", ".", "./x", "..", "a/..", "//", "a/.", "/."].map(str::to_owned));
    // A variable holds no zero byte.
    texts.retain(|text| !text.contains('\0') && text.len() < 2_000);
    let mut random = module.random();
    let mut some = || (!random.one_in(4)).then(|| random.pick(&texts).clone());
    let mut envs: Vec<Env> = (0..5_000)
        .map(|_| Env { home: some(), inflect_home: some(), models_dir: some() })
        .collect();
    envs.extend((0..3_000).map(|_| Env { home: some(), inflect_home: None, models_dir: None }));
    module.case("resolve", envs, |env| {
        set("HOME", env.home.as_ref());
        set("INFLECT_HOME", env.inflect_home.as_ref());
        set("INFLECT_MODELS_DIR", env.models_dir.as_ref());
        match DataPaths::resolve() {
            Ok(paths) => json!({"Ok": {"places": places(&paths)}}),
            Err(error) => json!({"Err": {"error": error}}),
        }
    });
    let mut few = || -> [String; 3] { [(); 3].map(|()| random.pick(&texts).clone()) };
    let roots: Vec<[String; 3]> = (0..3_000).map(|_| few()).collect();
    module.case("roots", roots.iter().cloned(), |[root, local, models]| {
        places(&DataPaths::from_roots(root, local).with_models_dir(models))
    });
    module.case("join", roots, |[dir, name, _]| Path::new(dir).join(name));
    module.case("file_name", texts, |path| {
        Path::new(path).file_name().map(|name| name.to_str().unwrap().to_owned())
    });
}
