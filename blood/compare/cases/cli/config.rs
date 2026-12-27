use crate::table::Module;
use inflect_core::settings::Settings;
use inflect_core::{HotkeyBinding, SettingKind, setting_descriptor, setting_descriptors};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[path = "../../../../crates/inflect-cli/src/config.rs"]
mod rust;

#[derive(Serialize, Deserialize)]
struct Change {
    settings: Settings,
    key: String,
    value: String,
}

pub fn cases(module: &mut Module) {
    let files = crate::core_settings::files();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let settings = module.values::<Settings>(&files, 2_000);
    let texts = module.some_texts(2_000);
    let mut keys: Vec<String> = setting_descriptors().iter().map(|d| d.id.to_owned()).collect();
    for key in ["llm_timeout_ms", "warm.preroll_ms", "history.max_entries"] {
        keys.extend([key.to_owned(), key.to_owned(), key.to_owned()]);
    }
    let words: Vec<String> = [
        "true", "FALSE", " yes", "No ", "on", "off", "1", "0", "none", "NONE", "null", "Null", "", " ", "\u{a0}", "automatic", "Automatic ",
        "+5", "-5", "+", "++1", "007", "00000000000000000000000000031", "30", "365", "366", "300", "3600", "4294967295", "4294967296",
        "99999999999999999999999999", "1 2", "1_000", "3.0", "٣", "hold and double tap", "hold", "HOLD", "to ggle", "hold-and_double tap", "nightly", "Nightly", "stable",
        "s-table", "K", "ſtable", "İ", "raw", "casual", "en", "nl-NL", "any", "groq", "Right Option", "Control+Option+Space", "F9", "f10", "Cmd", "Hyper+Q", "Left Option + x",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut random = module.random();
    let changes: Vec<Change> = (0..40_000)
        .map(|_| {
            let key = random.mostly(&keys, &texts).clone();
            let settings = random.pick(&settings).clone();
            let value = match setting_descriptor(&key).map(|d| d.kind) {
                Some(SettingKind::Choice { choices }) if random.one_in(2) => {
                    let text = random.pick(&choices).id;
                    let text = if random.one_in(2) { text.to_uppercase() } else { text.replace('_', random.pick(&["-", " ", "", "__"])) };
                    format!("{}{text}{}", random.pick(&["", " ", "\t"]), random.pick(&["", " ", "\n"]))
                }
                Some(SettingKind::Shortcut) if random.one_in(2) => HotkeyBinding::to_string(&settings.hotkey),
                _ => random.mostly(&words, &texts).clone(),
            };
            Change { settings, key, value }
        })
        .collect();
    module.case("list", settings.clone(), rust::config_list);
    module.case("all", settings.clone(), |settings| rust::config_get(settings, None).unwrap());
    let gets: Vec<Change> = changes.iter().step_by(4).map(|c| Change { settings: c.settings.clone(), key: c.key.clone(), value: String::new() }).collect();
    module.case("get", gets, |c| {
        let said = rust::config_get(&c.settings, Some(&c.key));
        json!({"text": said.as_ref().ok(), "error": said.as_ref().err(), "settings": null})
    });
    module.case("set", changes, |c| {
        let mut settings = c.settings.clone();
        let said = rust::config_set(&mut settings, &c.key, &c.value);
        json!({"text": said.as_ref().ok(), "error": said.as_ref().err(), "settings": settings})
    });
}
