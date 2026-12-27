use crate::table::Module;
use inflect_core::settings::Settings;
use inflect_core::{
    HotkeyBinding, IOS_SETTINGS, NON_USER_FACING_SETTINGS, SettingDescriptor, SettingKind,
    SettingPlatform, SettingValue, get_setting, set_setting, setting_descriptor,
    setting_descriptors,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
enum New {
    Bool { v: bool },
    Choice { v: String },
    Number { v: Option<u32> },
    Shortcut { v: HotkeyBinding },
    ListItem { v: Option<String> },
}

#[derive(Serialize, Deserialize)]
struct Change {
    settings: Settings,
    id: String,
    value: New,
}

fn value_json(value: &SettingValue) -> Value {
    match value {
        SettingValue::Bool(v) => json!({"Bool": v}),
        SettingValue::Choice(v) => json!({"Choice": v}),
        SettingValue::Number(v) => json!({"Number": v}),
        SettingValue::Shortcut(v) => json!({"Shortcut": v}),
        SettingValue::ListItem(v) => json!({"ListItem": v}),
    }
}

fn descriptor_json(d: &SettingDescriptor) -> Value {
    let kind = match &d.kind {
        SettingKind::Switch => json!("Switch"),
        SettingKind::Choice { choices } => {
            let choices = choices.iter().map(|c| json!({"id": c.id, "label": c.label}));
            json!({"Choice": choices.collect::<Vec<_>>()})
        }
        SettingKind::Number { min, max, unit, nullable, none_label, automatic_label } => {
            json!({"Number": {"min": min, "max": max, "unit": unit, "nullable": nullable,
                "none_label": none_label, "automatic_label": automatic_label}})
        }
        SettingKind::Shortcut => json!("Shortcut"),
        SettingKind::PlatformList { source, nullable } => {
            json!({"PlatformList": {"source": source, "nullable": nullable}})
        }
    };
    json!({"id": d.id, "group": d.group, "label": d.label, "help": d.help, "kind": kind,
        "default": value_json(&d.default), "platforms": d.platforms})
}

pub fn cases(module: &mut Module) {
    module.case("all", [true], |_| {
        setting_descriptors().iter().map(descriptor_json).collect::<Vec<_>>()
    });
    let mut ids: Vec<String> = setting_descriptors().iter().map(|d| d.id.to_owned()).collect();
    ids.extend(NON_USER_FACING_SETTINGS.iter().map(|s| s.id.to_owned()));
    let texts = module.some_texts(1_000);
    module.case("one", ids.iter().chain(&texts).cloned(), |id| {
        setting_descriptor(id).map(|d| {
            let on = [SettingPlatform::MacOs, SettingPlatform::Windows, SettingPlatform::Linux, SettingPlatform::Ios];
            json!({"descriptor": descriptor_json(&d), "group": d.group.label(), "kind": d.kind.cli_label(),
                "default_text": d.default.format_cli(), "help_on": on.map(|p| d.help_on(p)),
                "label_is_enough": d.label_is_enough()})
        })
    });
    let files = crate::core_settings::files();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let settings = module.values::<Settings>(&files, 1_000);
    let words: Vec<String> = [
        "hold", "toggle", "hold_and_double_tap", "true", "false", "stable", "nightly", "any", "en", "nl-NL", "", "clean", "raw", "mode-1", " x ", "groq", "chatgpt", "local", "mine",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut random = module.random();
    let changes: Vec<Change> = (0..30_000)
        .map(|_| {
            let id = random.mostly(&ids, &texts).clone();
            let kind = setting_descriptor(&id).map(|d| d.kind);
            // Mostly a value of the kind that the setting takes.
            let which = match kind {
                Some(_) if random.one_in(6) => random.below(5),
                Some(SettingKind::Choice { .. }) => 1,
                Some(SettingKind::Number { .. }) => 2,
                Some(SettingKind::Shortcut) => 3,
                Some(SettingKind::PlatformList { .. }) => 4,
                _ => 0,
            };
            let number = *random.pick(&[0, 1, 29, 30, 31, 60, 300, 365, 366, 3_600, 3_601, 86_400, 86_401, u32::MAX]);
            let value = match which {
                0 => New::Bool { v: random.one_in(2) },
                1 => New::Choice { v: random.mostly(&words, &texts).clone() },
                2 => New::Number { v: (!random.one_in(4)).then_some(number) },
                3 => New::Shortcut { v: random.pick(&settings).hotkey.clone() },
                _ => New::ListItem { v: (!random.one_in(4)).then(|| random.mostly(&words, &texts).clone()) },
            };
            Change { settings: random.pick(&settings).clone(), id, value }
        })
        .collect();
    module.case("change", changes, |c| {
        let mut settings = c.settings.clone();
        let value = match &c.value {
            New::Bool { v } => SettingValue::Bool(*v),
            New::Choice { v } => SettingValue::Choice(v.clone()),
            New::Number { v } => SettingValue::Number(*v),
            New::Shortcut { v } => SettingValue::Shortcut(v.clone()),
            New::ListItem { v } => SettingValue::ListItem(v.clone()),
        };
        let before = get_setting(&settings, &c.id).ok().map(|value| value_json(&value));
        let error = set_setting(&mut settings, &c.id, value).err();
        json!({"before": before, "error": error, "settings": settings})
    });
    module.case("iphone", [true], |_| {
        let all = IOS_SETTINGS.iter().map(|s| json!({"id": s.id, "label": s.label, "help": s.help}));
        all.collect::<Vec<_>>()
    });
    module.case("left_out", [true], |_| {
        let all = NON_USER_FACING_SETTINGS.iter().map(|s| json!({"id": s.id, "reason": s.reason}));
        all.collect::<Vec<_>>()
    });
}
