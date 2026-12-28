use crate::table::Module;
use inflect_core::settings::Settings;
use inflect_core::{HotkeyBinding, Mode, ModeId, Modifier};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Settings files as every version wrote them, down to the first.
pub fn files() -> Vec<String> {
    let new = serde_json::to_value(Settings::default()).unwrap();
    let mut mine = new.clone();
    mine["hotkey"] = json!({"modifiers": ["Control", "LeftOption"], "key": "Space"});
    mine["mic_device"] = json!("mic-1");
    mine["speech_model"] = json!("parakeet-tdt-0.6b-v3");
    mine["spoken_language"] = json!("nl");
    mine["mode_for_other_apps"] = json!("clean");
    mine["modes"] = crate::core_mode::MODES.iter().map(|m| read(m)).collect();
    mine["providers"] = crate::core_provider::PROVIDERS.iter().map(|p| read(p)).collect();
    mine["fix_slips"] = json!("groq");
    mine["app_styles"] = read(crate::core_style::STYLES[2]);
    mine["paste_last"] = json!({"enabled": true, "shortcut": {"modifiers": [], "key": "F9"}});
    mine["warm"] = json!({"unload_after_idle_secs": null, "preroll_ms": 250});
    mine["history"] = json!({"enabled": false, "max_entries": 500, "retention_days": 30});
    mine["updates"] = json!({"channel": "nightly", "auto_check": false});
    mine["helper"] = json!({"waiting": true, "finished": false, "failed": true,
        "servers": [{"server": "https://mini.example.ts.net", "name": "Mini"}],
        "calendar": true, "flights": false, "reminders": true, "today": false,
        "talk": true, "talk_shortcut": {"modifiers": ["RightControl"], "key": null}, "answers": "groq",
        "told": [{"key": 9_007_199_254_740_991u64, "at": 1_798_360_920_000u64, "again": 1_798_361_820_000u64, "own": true},
            {"key": 1, "at": 2, "again": null, "own": false}],
        "timers": [{"id": 3, "name": "Pasta timer", "ends": 1_798_360_920_000u64, "length_ms": 600_000}]});
    // What the first version wrote, with the switch that did nothing.
    let mut first = new.clone();
    for later in [
        "spoken_language", "mode_for_other_apps", "llm_timeout_ms", "learn_from_edits", "smart_formatting",
        "read_screen", "app_styles", "live_words", "fix_slips", "own_voice", "updates",
        "helper", "paste_last",
    ] {
        first.as_object_mut().unwrap().remove(later);
    }
    first["learn_from_corrections"] = json!(false);
    first["paste"] = json!({"restore_clipboard": false});
    first["hotkey"] = json!({"key": "F5"});
    [new, mine, first, json!({}), json!({"hotkey": {}, "warm": {}, "history": {}, "updates": {}})]
        .iter()
        .map(|file| serde_json::to_string_pretty(file).unwrap())
        .collect()
}

fn read(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[derive(Serialize, Deserialize)]
struct Wanted {
    settings: Settings,
    id: ModeId,
}

pub fn cases(module: &mut Module) {
    let files = files();
    module.saved::<Settings>("saved", &files, 40_000);
    module.case("new", [true], |_| Settings::default());
    let mut texts = module.texts();
    texts.truncate(12_000);
    let tokens: Vec<String> = module.literals().iter().filter(|t| t.len() < 16).cloned().collect();
    let mut random = module.random();
    texts.extend((0..60_000).map(|_| {
        let mut parts = Vec::new();
        for _ in 0..=random.below(4) {
            let token = random.pick(&tokens);
            let spelled = match random.below(5) {
                0 => token.to_uppercase(),
                1 => format!(" {token} "),
                2 => format!("{}{token}", random.pick(&["left ", "right-", "f1", "F_"])),
                _ => token.clone(),
            };
            parts.push(spelled);
        }
        parts.join("+")
    }));
    module.case("parse", texts.iter().cloned(), |text| match HotkeyBinding::parse(text) {
        Ok(b) => json!({"binding": b, "error": null, "text": b.to_string(), "symbols": b.display_symbols()}),
        Err(e) => json!({"binding": null, "error": e.to_string(), "text": "", "symbols": ""}),
    });
    module.case("modifier", texts.iter().cloned(), |text| match Modifier::parse(text) {
        Ok(m) => format!("{m} {} {}", m.symbol(), m.is_side_specific()),
        Err(e) => e.to_string(),
    });
    let all = [
        Modifier::Control, Modifier::LeftControl, Modifier::RightControl, Modifier::Option,
        Modifier::LeftOption, Modifier::RightOption, Modifier::Shift, Modifier::LeftShift,
        Modifier::RightShift, Modifier::Command, Modifier::LeftCommand, Modifier::RightCommand,
        Modifier::Fn,
    ];
    let bindings: Vec<HotkeyBinding> = (0..30_000)
        .map(|_| HotkeyBinding {
            modifiers: (0..random.below(4)).map(|_| *random.pick(&all)).collect(),
            key: random.one_in(2).then(|| random.mostly(&tokens, &texts).clone()),
        })
        .collect();
    module.case("check", bindings, |b| {
        json!({"error": b.validate().err().map(|e| e.to_string()), "text": b.to_string(),
            "symbols": b.display_symbols(), "modifier_only": b.is_modifier_only()})
    });
    // Few keys, so that many of them clash.
    let mut some = || HotkeyBinding {
        modifiers: (0..random.below(3)).map(|_| *random.pick(&all)).collect(),
        key: random.one_in(2).then(|| (*random.pick(&["V", "Space", "v", "nothing"])).to_owned()),
    };
    let shortcuts: Vec<Settings> = (0..40_000usize)
        .map(|n| {
            let mut settings = Settings { hotkey: some(), ..Settings::default() };
            (settings.paste_last.shortcut, settings.helper.talk_shortcut) = (some(), some());
            (settings.paste_last.enabled, settings.helper.talk) = (n % 4 > 1, n % 2 == 0);
            settings
        })
        .collect();
    module.case("shortcuts", shortcuts, |s| {
        let mut freed = s.clone();
        freed.free_talk_shortcut();
        json!({"trouble": s.check_shortcuts().err(), "paste": s.paste_last_shortcut(), "talk": s.talk_shortcut(), "freed": freed.helper.talk_shortcut})
    });
    let refs: Vec<&str> = files.iter().map(String::as_str).collect();
    let ids: Vec<ModeId> = Mode::built_in().into_iter().map(|m| m.id).chain([ModeId::raw(), ModeId::new("mode-1"), ModeId::new("x")]).collect();
    let wanted: Vec<Wanted> = module
        .values::<Settings>(&refs, 2_000)
        .into_iter()
        .map(|settings| Wanted { settings, id: random.pick(&ids).clone() })
        .collect();
    module.case("find_mode", wanted, |w| w.settings.find_mode(&w.id));
    let mut services = module.values::<Settings>(&refs, 2_000);
    // Ids of the services in the file, one of the model here, and one of nobody.
    services.iter_mut().for_each(|settings| settings.fix_slips = Some((*random.pick(&["groq", "local", "mine", "chatgpt", "gone"])).into()));
    module.case("suggested_answers", services.clone(), |s| s.suggested_answers().cloned());
    module.case("is_a_service", services, |s| s.fix_slips.as_ref().is_some_and(|id| s.is_a_service(id)));
}
