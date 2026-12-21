//! The tray menu's Mode submenu and settings switches ("Write for the app" and "Play sounds when
//! recording starts and stops"). They show and change the running engine's settings. An edit
//! `inflect config` makes to the file while the app runs is neither shown nor applied, and the
//! next change here replaces it, as on the Mac.

use crate::recent::{escape_mnemonics, one_line_preview};
use inflect_core::{InflectError, ModeId, Result, Settings};
use inflect_engine::Engine;

pub const MODE_SUBMENU_LABEL: &str = "Mode";
pub const WRITE_FOR_THE_APP_LABEL: &str = "Write for the app";
pub const PLAY_SOUNDS_LABEL: &str = "Play sounds when recording starts and stops";

/// Upper bound on mode items assigned Win32 menu command IDs (4 built-in + up to 60 custom).
pub const MAX_MENU_MODES: usize = 64;

/// One mode as the Mode submenu lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuMode {
    pub id: ModeId,
    /// The name as a menu item takes it: one line, cut, `&` doubled.
    pub label: String,
}

/// The settings fields the tray menu shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuSettings {
    pub mode: ModeId,
    pub modes: Vec<MenuMode>,
    pub sounds: bool,
    pub app_styles_enabled: bool,
}

impl Default for MenuSettings {
    fn default() -> Self {
        Self::from_settings(&Settings::default())
    }
}

impl MenuSettings {
    pub fn from_settings(settings: &Settings) -> Self {
        let modes = settings
            .modes
            .iter()
            .take(MAX_MENU_MODES)
            .map(|mode| {
                let name = match one_line_preview(&mode.name) {
                    name if name.is_empty() => one_line_preview(mode.id.as_str()),
                    name => name,
                };
                MenuMode {
                    id: mode.id.clone(),
                    label: escape_mnemonics(&name),
                }
            })
            .collect();
        Self {
            mode: settings.mode.clone(),
            modes,
            sounds: settings.sounds,
            app_styles_enabled: settings.app_styles.enabled,
        }
    }

    pub fn mode_id_at(&self, slot: usize) -> Option<&ModeId> {
        self.modes.get(slot).map(|mode| &mode.id)
    }

    pub fn selected_mode_slot(&self) -> Option<usize> {
        self.modes.iter().position(|mode| mode.id == self.mode)
    }
}

/// One single-field setting change chosen from the tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingChange {
    Mode(ModeId),
    Sounds(bool),
    AppStylesEnabled(bool),
}

/// The settings the running app works with.
pub trait RunningSettings {
    fn current(&self) -> Settings;
    /// Applies `settings` and saves them.
    fn update(&self, settings: Settings) -> Result<()>;
}

impl RunningSettings for Engine {
    fn current(&self) -> Settings {
        self.settings()
    }

    fn update(&self, settings: Settings) -> Result<()> {
        self.update_settings(settings)
    }
}

/// Makes `change`, and only that, to the running settings and returns them. Settings another
/// process wrote to the file are not taken up: a new shortcut or speech model must not reach the
/// engine because the user chose a mode. During a dictation it touches nothing and returns `None`.
pub fn apply_setting_change(
    running: &impl RunningSettings,
    change: SettingChange,
    session_in_progress: bool,
) -> Result<Option<Settings>> {
    if session_in_progress {
        return Ok(None);
    }
    let mut settings = running.current();
    match change {
        SettingChange::Mode(id) => {
            // Not `find_mode`: it also finds built-in modes the list does not hold.
            if !settings.modes.iter().any(|mode| mode.id == id) {
                return Err(InflectError::Io(format!("mode no longer exists: {id}")));
            }
            settings.mode = id;
        }
        SettingChange::Sounds(on) => settings.sounds = on,
        SettingChange::AppStylesEnabled(on) => settings.app_styles.enabled = on,
    }
    running.update(settings.clone())?;
    Ok(Some(settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{DataPaths, HotkeyBinding, Mode, ModeKind, ModelId, PolishBackend};
    use inflect_engine::SettingsStore;
    use std::cell::{Cell, RefCell};

    // Failure modes covered:
    // 1. Default modes are missing Casual/Clean/Professional/Prompt, are in the wrong order,
    //    or still list Raw.
    // 2. Custom modes are dropped or reordered, or a name reaches the menu with a `&`, a line
    //    break, a control or a direction control in it, or long enough to stretch the menu.
    // 3. An unlisted mode (such as Raw set via CLI) marks a wrong mode instead of leaving
    //    no radio mark selected.
    // 4. A click hands the engine settings another process wrote to the file, such as a new
    //    shortcut, which releases the key the user holds.
    // 5. A click changes more than its own field.
    // 6. A click during a dictation reaches the engine.
    // 7. A mode that left the list while the menu was open is saved, or a deleted custom mode
    //    with a built-in mode's id quietly becomes that built-in mode.
    // 8. A failed save is reported as done.

    struct FakeEngine {
        settings: RefCell<Settings>,
        update_fails: bool,
        calls: Cell<usize>,
    }

    impl FakeEngine {
        fn new(settings: Settings) -> Self {
            Self {
                settings: RefCell::new(settings),
                update_fails: false,
                calls: Cell::new(0),
            }
        }
    }

    impl RunningSettings for FakeEngine {
        fn current(&self) -> Settings {
            self.calls.set(self.calls.get() + 1);
            self.settings.borrow().clone()
        }

        fn update(&self, settings: Settings) -> Result<()> {
            self.calls.set(self.calls.get() + 1);
            if self.update_fails {
                return Err(InflectError::Io("settings.json locked".to_owned()));
            }
            *self.settings.borrow_mut() = settings;
            Ok(())
        }
    }

    fn custom_mode(id: &str, name: &str) -> Mode {
        Mode {
            id: ModeId::new(id),
            name: name.to_owned(),
            kind: ModeKind::Custom {
                instructions: "Keep it brief.".to_owned(),
            },
            polish: PolishBackend::Rules,
        }
    }

    #[test]
    fn default_menu_settings_matches_mac_mode_bar_order_and_defaults() {
        let menu = MenuSettings::default();
        let names: Vec<&str> = menu.modes.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(names, vec!["Casual", "Clean", "Professional", "Prompt"]);
        let ids: Vec<&str> = menu.modes.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["casual", "clean", "professional", "prompt"]);
        assert_eq!(menu.mode, ModeId::clean());
        assert_eq!(menu.selected_mode_slot(), Some(1));
        assert!(menu.sounds);
        assert!(menu.app_styles_enabled);
    }

    #[test]
    fn custom_modes_appear_in_order_and_sanitize_win32_menu_text() {
        let mut settings = Settings::default();
        settings
            .modes
            .push(custom_mode("qa-notes", "Q&A\tNotes\r\n\u{202e}draft\u{0}"));
        settings.modes.push(custom_mode("blank-name", " \t\u{0} "));
        settings.mode = ModeId::new("qa-notes");

        let menu = MenuSettings::from_settings(&settings);
        let names: Vec<&str> = menu.modes.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Casual",
                "Clean",
                "Professional",
                "Prompt",
                "Q&&A Notes draft",
                "blank-name",
            ]
        );
        assert_eq!(menu.selected_mode_slot(), Some(4));
        assert_eq!(menu.mode_id_at(4), Some(&ModeId::new("qa-notes")));
        assert_eq!(menu.mode_id_at(6), None);
    }

    #[test]
    fn unlisted_mode_such_as_raw_selects_no_radio_item() {
        let settings = Settings {
            mode: ModeId::raw(),
            ..Settings::default()
        };
        let menu = MenuSettings::from_settings(&settings);
        assert_eq!(menu.selected_mode_slot(), None);
        assert_eq!(menu.modes.len(), 4);
    }

    #[test]
    fn a_long_mode_name_is_cut_and_its_id_kept() {
        let id = "m".repeat(200);
        let settings = Settings {
            modes: vec![
                custom_mode(&id, &format!("Q&A {}", "n".repeat(200))),
                custom_mode(&id, " "),
            ],
            ..Settings::default()
        };
        let menu = MenuSettings::from_settings(&settings);
        assert_eq!(menu.modes[0].label, format!("Q&&A {}…", "n".repeat(35)));
        assert_eq!(menu.modes[1].label, format!("{}…", "m".repeat(39)));
        assert_eq!(menu.mode_id_at(0), Some(&ModeId::new(id)));
    }

    #[test]
    fn a_click_does_not_bring_another_process_s_edits_into_the_running_engine() {
        let root = std::env::temp_dir().join(format!("onset-settings-menu-{}", std::process::id()));
        let paths = DataPaths::from_root(&root);
        let store = SettingsStore::new(paths.settings_path());
        // Not started: it listens for no key and opens no microphone.
        let engine = Engine::new(paths).unwrap();
        let running = engine.settings();

        let mut edited = running.clone();
        edited.hotkey = HotkeyBinding::parse("Ctrl+Shift+J").unwrap();
        edited.speech_model = Some(ModelId::new("another-model"));
        edited.paste.paste_at_cursor = !running.paste.paste_at_cursor;
        edited.history.enabled = !running.history.enabled;
        edited.mode = ModeId::prompt();
        assert_ne!(edited.hotkey, running.hotkey);
        store.save(&edited).unwrap();

        let returned = apply_setting_change(&engine, SettingChange::Sounds(false), false);
        let (now, saved) = (engine.settings(), store.load());
        engine.shutdown().unwrap();
        let _ = std::fs::remove_dir_all(&root);

        let expected = Settings {
            sounds: false,
            ..running
        };
        assert_eq!(now, expected);
        assert_eq!(saved.unwrap(), expected);
        assert_eq!(returned.unwrap(), Some(expected));
    }

    #[test]
    fn a_click_changes_its_own_field_only() {
        let mut before = Settings {
            sounds: false,
            smart_formatting: true,
            ..Settings::default()
        };
        before.modes.push(custom_mode("mine", "Mine"));
        for (change, expected) in [
            (
                SettingChange::Mode(ModeId::new("mine")),
                Settings {
                    mode: ModeId::new("mine"),
                    ..before.clone()
                },
            ),
            (
                SettingChange::Sounds(true),
                Settings {
                    sounds: true,
                    ..before.clone()
                },
            ),
            (SettingChange::AppStylesEnabled(false), {
                let mut settings = before.clone();
                settings.app_styles.enabled = false;
                settings
            }),
        ] {
            let engine = FakeEngine::new(before.clone());
            let returned = apply_setting_change(&engine, change, false).unwrap();
            assert_eq!(returned.as_ref(), Some(&expected));
            assert_eq!(engine.settings.into_inner(), expected);
        }
    }

    #[test]
    fn a_click_during_a_dictation_never_reaches_the_engine() {
        let engine = FakeEngine::new(Settings::default());
        for change in [
            SettingChange::Mode(ModeId::prompt()),
            SettingChange::Sounds(false),
            SettingChange::AppStylesEnabled(false),
        ] {
            assert_eq!(apply_setting_change(&engine, change, true).unwrap(), None);
        }
        assert_eq!(engine.calls.get(), 0);
    }

    #[test]
    fn a_mode_that_left_the_list_is_refused_even_when_a_built_in_has_its_id() {
        // The menu showed a custom mode with the id "raw", and it is gone when it is chosen.
        for id in [ModeId::raw(), ModeId::new("deleted")] {
            let engine = FakeEngine::new(Settings::default());
            let change = SettingChange::Mode(id.clone());
            let refused = apply_setting_change(&engine, change, false).unwrap_err();
            assert!(refused.to_string().contains(id.as_str()));
            assert_eq!(*engine.settings.borrow(), Settings::default());
        }
    }

    #[test]
    fn a_failed_save_is_an_error() {
        let engine = FakeEngine {
            update_fails: true,
            ..FakeEngine::new(Settings::default())
        };
        assert!(apply_setting_change(&engine, SettingChange::Sounds(false), false).is_err());
    }
}
