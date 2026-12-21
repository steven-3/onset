//! Pure model for the tray menu's Mode submenu and settings switches ("Write for the app" and
//! "Play sounds when recording starts and stops"), plus single-field saving on fresh settings so
//! a menu choice does not overwrite another Onset process's changes.

use inflect_core::{InflectError, ModeId, Result, Settings};

pub const MODE_SUBMENU_LABEL: &str = "Mode";
pub const WRITE_FOR_THE_APP_LABEL: &str = "Write for the app";
pub const PLAY_SOUNDS_LABEL: &str = "Play sounds when recording starts and stops";

/// Upper bound on mode items assigned Win32 menu command IDs (4 built-in + up to 60 custom).
pub const MAX_MENU_MODES: usize = 64;

/// One mode as the Mode submenu lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuMode {
    pub id: ModeId,
    /// Escaped, single-line menu label safe for Win32 `AppendMenuW` (`&` doubled, controls out).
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
                let cleaned = sanitize_menu_label(&mode.name);
                let label = if cleaned.is_empty() {
                    sanitize_menu_label(mode.id.as_str())
                } else {
                    cleaned
                };
                MenuMode {
                    id: mode.id.clone(),
                    label,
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

/// Abstracts reading the freshest settings and saving them back through the engine.
pub trait SettingsAccess {
    fn load_fresh(&self) -> Result<Settings>;
    fn save(&self, settings: Settings) -> Result<()>;
}

/// Loads the freshest settings, applies only `change`, and saves through `access`.
/// Returns `Ok(None)` without touching `access` while a dictation is in progress so a save
/// cannot slow down or alter the active dictation.
pub fn apply_setting_change(
    access: &impl SettingsAccess,
    change: SettingChange,
    session_in_progress: bool,
) -> Result<Option<Settings>> {
    if session_in_progress {
        return Ok(None);
    }
    let mut fresh = access.load_fresh()?;
    match change {
        SettingChange::Mode(mode_id) => {
            if fresh.find_mode(&mode_id).is_none() {
                return Err(InflectError::Io(format!(
                    "mode no longer exists: {mode_id}"
                )));
            }
            fresh.mode = mode_id;
        }
        SettingChange::Sounds(enabled) => {
            fresh.sounds = enabled;
        }
        SettingChange::AppStylesEnabled(enabled) => {
            fresh.app_styles.enabled = enabled;
        }
    }
    access.save(fresh.clone())?;
    Ok(Some(fresh))
}

fn sanitize_menu_label(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            word.chars()
                .filter(|&c| !c.is_control() && !is_direction_control(c))
                .collect::<String>()
        })
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace('&', "&&")
}

/// Unicode's explicit direction marks, embeddings, overrides and isolates (Bidi_Control).
fn is_direction_control(c: char) -> bool {
    matches!(
        c,
        '\u{61C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{AddedRule, Mode, ModeKind, ModelId, PolishBackend, RuleChange, Style};
    use std::cell::{Cell, RefCell};

    // Failure modes covered:
    // 1. Default modes are missing Casual/Clean/Professional/Prompt, are in the wrong order,
    //    or still list Raw.
    // 2. Custom modes in settings.modes are dropped, reordered, or fail to sanitize `&`,
    //    line breaks, control chars, or bidi direction controls before reaching Win32 menus.
    // 3. An unlisted mode (such as Raw set via CLI) marks a wrong mode instead of leaving
    //    no radio mark selected.
    // 4. Saving one field from the menu overwrites an unrelated change another process (CLI)
    //    wrote to settings.json in between.
    // 5. A setting change requested while a dictation is in progress still reads disk or calls
    //    save() instead of returning Ok(None) untouched.
    // 6. Choosing a custom mode that the CLI deleted while the menu was open saves a dangling
    //    mode id instead of failing cleanly.
    // 7. A failed fresh read falls back to stale state and clobbers settings.json on disk.

    struct FakeAccess {
        disk: RefCell<Settings>,
        load_fails: bool,
        save_fails: bool,
        loads: Cell<usize>,
        saves: Cell<usize>,
    }

    impl FakeAccess {
        fn new(settings: Settings) -> Self {
            Self {
                disk: RefCell::new(settings),
                load_fails: false,
                save_fails: false,
                loads: Cell::new(0),
                saves: Cell::new(0),
            }
        }
    }

    impl SettingsAccess for FakeAccess {
        fn load_fresh(&self) -> Result<Settings> {
            self.loads.set(self.loads.get() + 1);
            if self.load_fails {
                return Err(InflectError::Io("settings.json unreadable".to_owned()));
            }
            Ok(self.disk.borrow().clone())
        }

        fn save(&self, settings: Settings) -> Result<()> {
            self.saves.set(self.saves.get() + 1);
            if self.save_fails {
                return Err(InflectError::Io("settings.json locked".to_owned()));
            }
            *self.disk.borrow_mut() = settings;
            Ok(())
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
        settings.modes.push(Mode {
            id: ModeId::new("qa-notes"),
            name: "Q&A\tNotes\r\n\u{202e}draft\u{0}".to_owned(),
            kind: ModeKind::Custom {
                instructions: "Write crisp Q&A notes.".to_owned(),
            },
            polish: PolishBackend::Rules,
        });
        settings.modes.push(Mode {
            id: ModeId::new("blank-name"),
            name: " \t\u{0} ".to_owned(),
            kind: ModeKind::Custom {
                instructions: "Keep it brief.".to_owned(),
            },
            polish: PolishBackend::Rules,
        });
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
    fn saving_one_setting_preserves_changes_written_by_another_process() {
        let mut cli_edited = Settings {
            speech_model: Some(ModelId::new("parakeet-v3")),
            smart_formatting: true,
            live_words: true,
            mode: ModeId::prompt(),
            ..Settings::default()
        };
        cli_edited.app_styles.changed.push(RuleChange {
            id: "mail".to_owned(),
            style: Style::Casual,
            enabled: true,
        });
        cli_edited.app_styles.added.push(AddedRule {
            id: "app:notes".to_owned(),
            name: "Notes".to_owned(),
            style: Style::Casual,
            enabled: true,
            apps: vec!["notepad.exe".to_owned()],
        });

        let access = FakeAccess::new(cli_edited.clone());

        // Flip "Write for the app" off: only app_styles.enabled changes; rules and CLI edits stay.
        let saved = apply_setting_change(&access, SettingChange::AppStylesEnabled(false), false)
            .unwrap()
            .expect("saved");
        assert!(!saved.app_styles.enabled);
        assert_eq!(saved.app_styles.changed, cli_edited.app_styles.changed);
        assert_eq!(saved.app_styles.added, cli_edited.app_styles.added);
        assert_eq!(saved.speech_model, cli_edited.speech_model);
        assert!(saved.smart_formatting);
        assert!(saved.live_words);
        assert_eq!(saved.mode, ModeId::prompt());
        assert!(saved.sounds);

        // Another CLI edit happens right before flipping sounds off.
        access.disk.borrow_mut().mode = ModeId::casual();
        let saved = apply_setting_change(&access, SettingChange::Sounds(false), false)
            .unwrap()
            .expect("saved");
        assert!(!saved.sounds);
        assert_eq!(saved.mode, ModeId::casual());
        assert!(!saved.app_styles.enabled);

        // Choosing a mode changes only mode and preserves sounds=false and app_styles.enabled=false.
        let saved =
            apply_setting_change(&access, SettingChange::Mode(ModeId::professional()), false)
                .unwrap()
                .expect("saved");
        assert_eq!(saved.mode, ModeId::professional());
        assert!(!saved.sounds);
        assert!(!saved.app_styles.enabled);
        assert_eq!(saved.speech_model, cli_edited.speech_model);
    }

    #[test]
    fn setting_change_is_skipped_during_a_dictation_and_errors_never_clobber() {
        let access = FakeAccess::new(Settings::default());

        // Dictation in progress: neither load nor save is called.
        assert_eq!(
            apply_setting_change(&access, SettingChange::Mode(ModeId::prompt()), true).unwrap(),
            None
        );
        assert_eq!(access.loads.get(), 0);
        assert_eq!(access.saves.get(), 0);

        // Deleted custom mode fails without saving.
        let err = apply_setting_change(
            &access,
            SettingChange::Mode(ModeId::new("deleted-by-cli")),
            false,
        )
        .unwrap_err();
        assert!(err.to_string().contains("deleted-by-cli"));
        assert_eq!(access.saves.get(), 0);

        // Unreadable settings.json fails without saving (never overwrites with stale state).
        let unreadable = FakeAccess {
            load_fails: true,
            ..FakeAccess::new(Settings::default())
        };
        assert!(apply_setting_change(&unreadable, SettingChange::Sounds(false), false).is_err());
        assert_eq!(unreadable.saves.get(), 0);

        // Save error propagates cleanly.
        let locked = FakeAccess {
            save_fails: true,
            ..FakeAccess::new(Settings::default())
        };
        assert!(apply_setting_change(&locked, SettingChange::Sounds(false), false).is_err());
    }
}
