use crate::engine_storage::{File, Place, Spoil, temporary};
use crate::table::Module;
use crate::texts::{Random, changed_json};
use serde_json::{Value, json};
use std::fs;

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut files = Vec::new();
    for file in crate::core_settings::files() {
        files.push(file.clone());
        for version in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 99] {
            let mut file: Value = serde_json::from_str(&file).unwrap();
            file["schema_version"] = json!(version);
            if random.one_in(2) { file["mode"] = json!(random.pick(&["raw", "casual", "casual-2", "prompt", "clean"])) }
            if random.one_in(2) && let Some(modes) = file["modes"].as_array_mut() { drop(modes.pop()) }
            if random.one_in(3) { file["history"] = json!({"enabled": true, "max_entries": 1000, "retention_days": 30}) }
            if random.one_in(3) { file["warm"] = json!({"unload_after_idle_secs": 300, "preroll_ms": 250}) }
            files.push(serde_json::to_string_pretty(&file).unwrap());
        }
    }
    let folder = temporary("settings");
    let place = |text: String, random: &mut Random| {
        let mut file = File::new("settings.json", text);
        file.mode = if random.one_in(60) { *random.pick(&[Some(0), None]) } else { *random.pick(&[Some(0o600), Some(0o644)]) };
        if random.one_in(30) && !file.text.is_empty() { file.spoiled.push(Spoil { at: random.below(file.text.len()), byte: *random.pick(&[0, 0xff, b' ', b'"']) }) }
        let files = if random.one_in(50) { Vec::new() } else { vec![file] };
        Place { folder: folder.clone(), files, mode: 0o700 }
    };
    let all = changed_json(&files, module.literals(), 12_000, &mut random);
    let loads: Vec<Place> = all.into_iter().map(|text| place(text, &mut random)).collect();
    module.case("load", loads.clone(), |place| place.said(open_engine::SettingsStore::new(place.make().join("settings.json")).load()));
    module.case("load_and_save", loads.into_iter().step_by(12), |place| {
        let store = open_engine::SettingsStore::new(place.make().join("settings.json"));
        let said = place.said(store.load().and_then(|settings| store.save(&settings)).map(|()| true));
        json!({"said": said.split(".tmp.").next(), "left": place.left()})
    });
    fs::remove_dir_all(&folder).unwrap();
}
