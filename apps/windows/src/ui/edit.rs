//! What the pages change through the engine: modes, app styles, words, models and services. Each
//! is made on the window's worker thread, one after the other.

use crate::settings_menu::changing_settings;
use inflect_core::{
    AppStyles, Mode, ModeId, ModelId, ModelKind, ProviderConfig, ProviderId, ProviderKind, Result,
    SecretRef, Settings, Style, StyleRule, VocabEntry, VocabId,
};
use inflect_engine::Engine;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Words that no log and no failed check may show, such as an API key.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "empty" } else { "hidden" })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// One without an id is new.
    SaveWord(VocabEntry),
    DeleteWord(VocabId),
    /// One without an id is new.
    SaveMode(Mode),
    DeleteMode(ModeId),
    /// The style of the apps a rule names. `None` writes them in the selected mode.
    SetStyle {
        rule: String,
        style: Option<Style>,
    },
    AddApp {
        app: String,
        name: String,
    },
    RemoveApp(String),
    /// Rewrite on this device with this model.
    UseRewritingModel(ModelId),
    DeleteModel(ModelId, ModelKind),
    /// `key` is empty to keep the one there is.
    SaveService {
        config: ProviderConfig,
        key: Secret,
    },
    Disconnect(ProviderId),
}

pub fn apply(engine: &Engine, edit: Edit) -> Result<()> {
    match edit {
        Edit::SaveWord(word) if word.id.as_str().is_empty() => {
            engine.create_vocab(word)?;
        }
        Edit::SaveWord(word) => {
            engine.update_vocab(word)?;
        }
        Edit::DeleteWord(id) => {
            engine.delete_vocab(&id)?;
        }
        Edit::SaveMode(mut mode) if mode.id.as_str().is_empty() => {
            mode.id = ModeId::new(new_mode_id());
            let _changing = changing_settings();
            engine.create_mode(mode)?;
        }
        Edit::SaveMode(mode) => {
            let _changing = changing_settings();
            engine.update_mode(mode)?;
        }
        Edit::DeleteMode(id) => {
            let _changing = changing_settings();
            engine.delete_mode(&id)?;
        }
        Edit::SetStyle { rule, style } => change_rules(engine, |rules| {
            if let Some(rule) = rules.iter_mut().find(|it| it.id == rule) {
                rule.enabled = style.is_some();
                rule.style = style.unwrap_or(rule.style);
            }
        })?,
        Edit::AddApp { app, name } => change_rules(engine, |rules| {
            rules.push(StyleRule {
                id: format!("app-{app}"),
                name,
                style: Style::Professional,
                enabled: true,
                apps: vec![app],
                sites: Vec::new(),
                built_in: false,
            });
        })?,
        Edit::RemoveApp(id) => change_rules(engine, |rules| rules.retain(|rule| rule.id != id))?,
        Edit::UseRewritingModel(id) => change_settings(engine, |settings| {
            forget_rewriting_model(settings);
            settings.providers.push(ProviderConfig {
                id: ProviderId::local(),
                name: "Local Model".to_owned(),
                kind: ProviderKind::LocalLlama { model: id },
            });
        })?,
        Edit::DeleteModel(id, kind) => {
            engine.delete_model(&id)?;
            // The modes that rewrite here go on with another model, or with word rules.
            if kind == ModelKind::Llm && chosen_rewriting_model(&engine.settings()) == Some(&id) {
                change_settings(engine, forget_rewriting_model)?;
            }
        }
        Edit::SaveService { config, key } => {
            let is_known = engine
                .settings()
                .providers
                .iter()
                .any(|it| it.id == config.id);
            let key_ref = key_of(&config).cloned().filter(|_| !key.0.is_empty());
            if let Some(key_ref) = &key_ref {
                engine.set_provider_api_key(key_ref, &key.0)?;
            }
            let saved = {
                let _changing = changing_settings();
                if is_known {
                    engine.update_provider(config)
                } else {
                    engine.create_provider(config)
                }
            };
            if let (Err(_), Some(key_ref), false) = (&saved, &key_ref, is_known) {
                let _ = engine.delete_provider_api_key(key_ref);
            }
            saved?;
        }
        Edit::Disconnect(id) => {
            let settings = engine.settings();
            let config = settings.providers.iter().find(|it| it.id == id);
            // The key goes first: one that stays behind would belong to nothing on the page.
            if let Some(key_ref) = config.and_then(key_of)
                && engine.has_provider_api_key(key_ref)?
            {
                engine.delete_provider_api_key(key_ref)?;
            }
            let _changing = changing_settings();
            engine.delete_provider(&id)?;
        }
    }
    Ok(())
}

fn change_settings(engine: &Engine, change: impl FnOnce(&mut Settings)) -> Result<()> {
    let _changing = changing_settings();
    let mut settings = engine.settings();
    change(&mut settings);
    engine.update_settings(settings)
}

fn change_rules(engine: &Engine, change: impl FnOnce(&mut Vec<StyleRule>)) -> Result<()> {
    change_settings(engine, |settings| {
        let mut rules = settings.app_styles.rules();
        change(&mut rules);
        settings.app_styles = AppStyles::with_rules(settings.app_styles.enabled, &rules);
    })
}

fn new_mode_id() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    format!("custom-{}", now.unwrap_or_default().as_millis())
}

fn forget_rewriting_model(settings: &mut Settings) {
    settings.providers.retain(|it| it.id != ProviderId::local());
}

/// The rewriting model that was chosen. Without one the engine takes the recommended one.
pub fn chosen_rewriting_model(settings: &Settings) -> Option<&ModelId> {
    let local = settings
        .providers
        .iter()
        .find(|it| it.id == ProviderId::local())?;
    match &local.kind {
        ProviderKind::LocalLlama { model } => Some(model),
        _ => None,
    }
}

pub fn key_of(config: &ProviderConfig) -> Option<&SecretRef> {
    match &config.kind {
        ProviderKind::LocalLlama { .. } => None,
        ProviderKind::OpenAiCompatible { key, .. } => key.as_ref(),
        ProviderKind::Anthropic { key, .. } | ProviderKind::Gemini { key, .. } => Some(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{DataPaths, ModeKind, PolishBackend, VocabSource};

    // Failure modes covered:
    // 1. A new mode or word replaces another one, or an edit makes a second one.
    // 2. A change of one app's style loses the other rules or the switch above them.
    // 3. Choosing the model that rewrites here takes modes off it, or leaves two chosen.
    // 4. A service that is disconnected leaves a mode on it.
    // 5. An API key shows in a log.
    // 6. A change made in the tray menu undoes one that the window makes at the same moment.

    fn with_engine(test: impl FnOnce(&Engine)) {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("onset-edit-{}-{count}", std::process::id()));
        // Not started: it listens for no key and opens no microphone.
        let engine = Engine::new(DataPaths::from_root(&root)).unwrap();
        test(&engine);
        engine.shutdown().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    fn mode(id: &str, name: &str, polish: PolishBackend) -> Mode {
        Mode {
            id: ModeId::new(id),
            name: name.to_owned(),
            kind: ModeKind::Custom {
                instructions: "Keep it brief.".to_owned(),
            },
            polish,
        }
    }

    #[test]
    fn a_mode_is_made_changed_and_deleted_without_touching_another() {
        with_engine(|engine| {
            let before = engine.settings().modes;
            let new = mode("", "Notes", PolishBackend::Rules);
            apply(engine, Edit::SaveMode(new)).unwrap();
            let modes = engine.settings().modes;
            assert_eq!(modes[..before.len()], before);
            let mut made = modes.last().unwrap().clone();
            assert_eq!(made.name, "Notes");

            made.name = "Meeting notes".to_owned();
            apply(engine, Edit::SaveMode(made.clone())).unwrap();
            let modes = engine.settings().modes;
            assert_eq!(modes.len(), before.len() + 1);
            assert_eq!(modes.last(), Some(&made));

            apply(engine, Edit::DeleteMode(made.id)).unwrap();
            assert_eq!(engine.settings().modes, before);
        });
    }

    #[test]
    fn a_word_is_made_changed_and_deleted() {
        with_engine(|engine| {
            let word = |id: &str, heard: &str| VocabEntry {
                id: VocabId::new(id),
                term: "NoteSector".to_owned(),
                heard_as: vec![heard.to_owned()],
                source: VocabSource::Manual,
                enabled: true,
                hits: 0,
                in_names: Vec::new(),
            };
            apply(engine, Edit::SaveWord(word("", "note sector"))).unwrap();
            let made = engine.list_vocab().unwrap();
            assert_eq!(made.len(), 1);
            let id = made[0].id.as_str().to_owned();
            apply(engine, Edit::SaveWord(word(&id, "note secter"))).unwrap();
            let changed = engine.list_vocab().unwrap();
            assert_eq!(changed.len(), 1);
            assert_eq!(changed[0].heard_as, ["note secter"]);
            apply(engine, Edit::DeleteWord(VocabId::new(id))).unwrap();
            assert!(engine.list_vocab().unwrap().is_empty());
        });
    }

    #[test]
    fn one_style_changes_and_the_rest_stays() {
        with_engine(|engine| {
            let style = |rule: &str, style| Edit::SetStyle {
                rule: rule.to_owned(),
                style,
            };
            let rule = |id: &str| {
                let rules = engine.settings().app_styles.rules();
                rules.into_iter().find(|rule| rule.id == id)
            };
            change_settings(engine, |settings| settings.app_styles.enabled = false).unwrap();
            apply(engine, style("mail", Some(Style::Casual))).unwrap();
            apply(engine, style("code", None)).unwrap();
            let add = Edit::AddApp {
                app: "notepad.exe".to_owned(),
                name: "Notepad".to_owned(),
            };
            apply(engine, add).unwrap();
            assert_eq!(rule("mail").unwrap().style, Style::Casual);
            assert!(!rule("code").unwrap().enabled);
            assert_eq!(rule("app-notepad.exe").unwrap().apps, ["notepad.exe"]);
            assert!(!engine.settings().app_styles.enabled);

            apply(engine, Edit::RemoveApp("app-notepad.exe".to_owned())).unwrap();
            assert!(rule("app-notepad.exe").is_none());
            assert_eq!(rule("mail").unwrap().style, Style::Casual);
        });
    }

    #[test]
    fn the_model_that_rewrites_here_is_chosen_once_and_modes_stay_on_it() {
        with_engine(|engine| {
            let on_it = |engine: &Engine| {
                let modes = engine.settings().modes;
                let local = PolishBackend::Llm(ProviderId::local());
                modes.iter().filter(|mode| mode.polish == local).count()
            };
            let before = on_it(engine);
            assert!(before > 0);
            for id in ["small", "large"] {
                apply(engine, Edit::UseRewritingModel(ModelId::new(id))).unwrap();
                let settings = engine.settings();
                assert_eq!(chosen_rewriting_model(&settings), Some(&ModelId::new(id)));
                assert_eq!(settings.providers.len(), 1);
            }
            assert_eq!(on_it(engine), before);
        });
    }

    #[test]
    fn a_service_without_a_key_connects_and_disconnects() {
        with_engine(|engine| {
            let preset = inflect_core::find_provider_preset("ollama").unwrap();
            let config = preset.to_config(None, None);
            let save = |config: &ProviderConfig| Edit::SaveService {
                config: config.clone(),
                key: Secret::default(),
            };
            apply(engine, save(&config)).unwrap();
            apply(engine, save(&config)).unwrap();
            assert_eq!(engine.settings().providers, std::slice::from_ref(&config));
            let mode = mode("", "Notes", PolishBackend::Llm(config.id.clone()));
            apply(engine, Edit::SaveMode(mode)).unwrap();

            apply(engine, Edit::Disconnect(config.id)).unwrap();
            let settings = engine.settings();
            assert!(settings.providers.is_empty());
            assert_eq!(settings.modes.last().unwrap().polish, PolishBackend::Rules);
        });
    }

    #[test]
    fn a_change_in_the_menu_and_one_in_the_window_both_stay() {
        use crate::settings_menu::{RunningSettings, SettingChange, apply_setting_change};
        use inflect_core::SettingValue;
        use std::time::Duration;

        /// The window adds an app right after the menu has read the settings.
        struct Meanwhile<'a>(&'a Engine, std::sync::mpsc::Sender<()>);

        impl RunningSettings for Meanwhile<'_> {
            fn current(&self) -> Settings {
                let settings = self.0.settings();
                let (engine, done) = (self.0.clone(), self.1.clone());
                std::thread::spawn(move || {
                    let (app, name) = ("notepad.exe".to_owned(), "Notepad".to_owned());
                    apply(&engine, Edit::AddApp { app, name }).unwrap();
                    done.send(()).unwrap();
                });
                std::thread::sleep(Duration::from_millis(200));
                settings
            }

            fn update(&self, settings: Settings) -> Result<()> {
                self.0.update_settings(settings)
            }
        }

        with_engine(|engine| {
            let (done, added) = std::sync::mpsc::channel();
            let sounds = !engine.settings().sounds;
            let change = SettingChange {
                id: "sounds",
                value: SettingValue::Bool(sounds),
            };
            apply_setting_change(&Meanwhile(engine, done), &change, false).unwrap();
            added.recv_timeout(Duration::from_secs(60)).unwrap();
            let settings = engine.settings();
            assert_eq!(settings.sounds, sounds);
            let rules = settings.app_styles.rules();
            assert!(rules.iter().any(|rule| rule.id == "app-notepad.exe"));
        });
    }

    #[test]
    fn a_key_is_never_written_out() {
        let shown = format!("{:?}", Secret("sample-key".to_owned()));
        assert!(!shown.contains("sample"), "{shown}");
    }
}
