use crate::table::Module;
use crate::texts::Random;
use inflect_core::settings::Settings;
use inflect_core::{
    AppContext, AppStyles, AppliedStyle, CodePlace, Mode, ModeId, SecretField, Style, StyleRule,
    WebPage, is_mail,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// An app with the page it shows, which is never saved. The twin of `App` in `style.blood`.
#[derive(Serialize, Deserialize, Clone)]
pub struct App {
    pub bundle_id: Option<String>,
    pub app_name: String,
    pub window_title: Option<String>,
    pub is_secure_field: bool,
    /// Whether it is certain that the field is secret, where the platform said why.
    pub certain: Option<bool>,
    pub in_browser: Option<bool>,
    pub addresses: Vec<String>,
}

impl App {
    pub fn context(&self) -> AppContext {
        AppContext {
            bundle_id: self.bundle_id.clone(),
            app_name: self.app_name.clone(),
            window_title: self.window_title.clone(),
            is_secure_field: self.is_secure_field,
            secret: self.certain.map(|certain| SecretField {
                certain,
                ..SecretField::password()
            }),
            page: self
                .in_browser
                .map(|in_browser| WebPage::from_addresses(in_browser, &self.addresses)),
        }
    }

    /// `ids` are app ids, and `texts` any titles, names and addresses.
    pub fn some(random: &mut Random, ids: &[String], texts: &[String]) -> Self {
        let id = random.mostly(ids, texts).clone();
        let title = match random.below(5) {
            0 => random.pick(ids).clone(),
            1 => random.pick(texts).clone(),
            _ => {
                let site = random.mostly(ids, texts);
                let before = random.pick(&["", "(3) ", "● ", "Inbox - me@x.com - ", "Notes | "]);
                let after = random.pick(&[
                    "",
                    " - Google Chrome",
                    " - Pinned - Google Chrome - Work",
                    " — Mozilla Firefox",
                    " and 2 more pages - Personal - Microsoft Edge",
                    " - Personal - Microsoft\u{200b} Edge",
                    " - Brave",
                    " | #general | Friends",
                    " - Odd Browser",
                    " - Odd Browser (Private)",
                ]);
                format!("{before}{site}{after}")
            }
        };
        let address = |random: &mut Random| {
            let host = random.mostly(ids, texts);
            let before = random.pick(&["https://", "http://www.", "https://me:key@", "file:///", ""]);
            let after = random.pick(&["", "/", ":443/a?b", "/mail/u/0/#inbox", "."]);
            format!("{before}{host}{after}")
        };
        Self {
            bundle_id: (!random.one_in(12)).then_some(id),
            app_name: random.pick(&["Odd Browser", " Mail ", "", "Gmail", "Discord"]).to_string(),
            window_title: (!random.one_in(6)).then_some(title),
            is_secure_field: random.one_in(10),
            certain: random.one_in(3).then(|| random.one_in(2)),
            in_browser: random.one_in(2).then(|| random.one_in(2)),
            addresses: (0..random.below(4)).map(|_| address(random)).collect(),
        }
    }
}

/// Every app id and site of the built-in rules, some spelled another way.
pub fn known_ids(random: &mut Random) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for rule in AppStyles::default().rules() {
        ids.extend(rule.apps);
        ids.extend(rule.sites);
    }
    // A personal assistant is in no rule, and rules and apps pick it often enough only when it is here often.
    ids.extend(vec!["com.anysphere.sand".to_owned(); 20]);
    let table = include_str!("../../../../crates/inflect-core/src/page.rs");
    ids.extend(table.split('"').skip(1).step_by(2).filter(|t| t.contains('.')).map(str::to_owned));
    for n in 0..ids.len() {
        let id = ids[n].clone();
        ids.push(id.to_uppercase());
        ids.push(format!("{id}x"));
        ids.push(format!(" {id}.beta "));
        ids.push(id.replace('*', random.pick(&["", "a", "abcdefghijklmnopabcdefghijklmnop", "abcdefghijklmnopabcdefghijklmnoq"])));
    }
    ids
}

pub const STYLES: &[&str] = &[
    "{}",
    r#"{"enabled":false,"changed":[{"id":"mail","style":"casual","enabled":true},{"id":"terminals","style":"prompt","enabled":false}],"added":[]}"#,
    r#"{"enabled":true,"changed":[],"added":[{"id":"r1","name":"Mail","style":"professional","apps":["com.apple.mail","com.google.Chrome"]},{"id":"r2","name":"All of mine","style":"prompt","enabled":false,"apps":["com.mine.*"," "]}]}"#,
];

#[derive(Serialize, Deserialize)]
struct Asked {
    styles: AppStyles,
    selected: Mode,
    app: Option<App>,
}

fn rule_json(rule: &StyleRule) -> Value {
    json!({"id": rule.id, "name": rule.name, "style": rule.style, "enabled": rule.enabled,
        "apps": rule.apps, "sites": rule.sites, "built_in": rule.built_in})
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let ids = known_ids(&mut random);
    let texts = module.some_texts(3_000);
    let files: Vec<String> = STYLES.iter().map(ToString::to_string).collect();
    module.saved::<AppStyles>("saved", &files, 20_000);
    let applied = r#"{"style":"casual","rule":"mail","app_changed":true}"#.to_owned();
    module.saved::<AppliedStyle>("applied", &[applied], 5_000);
    let mut styles = module.values::<AppStyles>(STYLES, 3_000);
    // Rules of the user's own that name real apps.
    for one in &mut styles {
        for rule in &mut one.added {
            if random.one_in(2) {
                rule.apps.push(random.pick(&ids).clone());
            }
        }
    }
    let modes = [Mode::raw(), Mode::clean(), Mode::professional(), Mode::casual(), Mode::prompt()];
    let mut modes = modes.to_vec();
    modes.extend(module.values::<Mode>(crate::core_mode::MODES, 100));
    let default = Settings::default().app_styles;
    let asked: Vec<Asked> = (0..60_000)
        .map(|_| Asked {
            styles: if random.one_in(2) { default.clone() } else { random.pick(&styles).clone() },
            selected: random.pick(&modes).clone(),
            app: (!random.one_in(50)).then(|| App::some(&mut random, &ids, &texts)),
        })
        .collect();
    module.case("told", asked, |a| {
        let app = a.app.as_ref().map(App::context);
        json!({
            "style": a.styles.style_for(&a.selected.kind, app.as_ref()),
            "can_choose": app.as_ref().map(|app| a.styles.can_choose_for(app)),
            "is_mail": app.as_ref().map(is_mail),
            "code": match CodePlace::of(app.as_ref(), &a.selected.kind) {
                CodePlace::Prose => "Prose",
                CodePlace::Code => "Code",
                CodePlace::Terminal => "Terminal",
            },
            "wants_model": a.styles.want_local_model(&a.selected),
        })
    });
    module.case("rules", styles.iter().cloned(), |styles| {
        styles.rules().iter().map(rule_json).collect::<Vec<_>>()
    });
    let lists: Vec<Vec<Value>> = styles
        .iter()
        .map(|styles| {
            let mut rules = styles.rules();
            for _ in 0..random.below(4) {
                let at = random.below(rules.len());
                let mut rule = rules[at].clone();
                rule.enabled = random.one_in(2);
                if random.one_in(2) {
                    rule.id = random.pick(&texts).clone();
                }
                rule.style = *random.pick(&Style::ALL);
                rules.insert(random.below(rules.len()), rule);
            }
            rules.iter().map(rule_json).collect()
        })
        .collect();
    module.case("with_rules", lists, |rules| {
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let list = |value: &Value| value.as_array().unwrap().iter().map(text).collect();
        let rules: Vec<StyleRule> = rules
            .iter()
            .map(|r| StyleRule {
                id: text(&r["id"]),
                name: text(&r["name"]),
                style: serde_json::from_value(r["style"].clone()).unwrap(),
                enabled: r["enabled"].as_bool().unwrap(),
                apps: list(&r["apps"]),
                sites: list(&r["sites"]),
                built_in: r["built_in"].as_bool().unwrap(),
            })
            .collect();
        AppStyles::with_rules(false, &rules)
    });
    module.case("is_terminal", ids.iter().chain(&texts).cloned(), |id| {
        inflect_core::style::is_terminal(id)
    });
    module.case("named", Style::ALL, |style| {
        json!({"name": style.name(), "text": style.as_str(), "mode": style.mode(), "mode_id": style.mode_id()})
    });
    module.case("from_mode_id", texts.into_iter().map(ModeId), Style::from_mode_id);
}
