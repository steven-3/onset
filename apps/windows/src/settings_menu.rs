//! The tray menu's Mode submenu and its Settings submenu, which is drawn from the engine's list of
//! settings (`setting_descriptors`): a setting added there shows up here by itself. They show and
//! change the running engine's settings. An edit `inflect config` makes to the file while the app
//! runs is neither shown nor applied, and the next change here replaces it, as on the Mac.

use crate::model_setup::{ModelRole, ModelStates};
use crate::recent::{escape_mnemonics, one_line, one_line_preview};
use crate::tray_model::{
    TrayCommand, TrayMenuItem, TrayRadioItem, model_items, model_progress, windows_hotkey_label,
};
use inflect_core::{
    HotkeyBinding, InflectError, Mode, ModeId, Result, SettingDescriptor, SettingKind,
    SettingListSource, SettingPlatform, SettingValue, Settings, get_setting, set_setting,
    setting_descriptors,
};
use inflect_engine::Engine;
use std::ops::RangeInclusive;

pub const MODE_SUBMENU_LABEL: &str = "Mode";
pub const SETTINGS_SUBMENU_LABEL: &str = "Settings";

/// The mode has its own submenu, so Settings does not list it again.
pub const MODE_ID: &str = "mode";
/// Windows keeps this one in the registry, where setup and Startup apps change it too. The menu
/// shows and changes the registry's value, not the one in the settings file.
pub const LAUNCH_AT_LOGIN_ID: &str = "launch_at_login";

/// Upper bound on mode items assigned Win32 menu command IDs (4 built-in + up to 60 custom).
pub const MAX_MENU_MODES: usize = 64;

/// The most microphones or models one submenu lists. A chosen one past it is still listed.
pub const MAX_LIST_CHOICES: usize = 64;

/// Upper bound on the choices of the whole Settings submenu, which each take a menu command ID.
pub const MAX_SETTING_CHANGES: usize = 1000;

/// The most characters a microphone's or a model's name shows. Windows puts the port first and
/// the device after it, so the limit a dictation's words have would hide which device it is.
const LIST_NAME_MAX_CHARS: usize = 80;

const DEFAULT_CHOICE: &str = "Default";
const LOADING_LIST: &str = "Loading…";
const UNREADABLE_LIST: &str = "Could not read the list";

/// The steps a number offers, by its unit. The value now set is always offered too.
const DAY_STEPS: &[u32] = &[1, 7, 30, 90];
const SECOND_STEPS: &[u32] = &[60, 300, 600, 1800];

/// The keys offered to hold while talking, each with what it does otherwise. All are on most
/// laptops, and none opens the Start menu. Onset keeps the last three from the app in front, and
/// lets a lone Ctrl or Alt through.
///
/// Left out: Right Shift (Windows offers Filter Keys after 8 seconds of it), Left Ctrl (every
/// Ctrl+C would start a dictation) and Ctrl + Shift + Space (switches the keyboard layout).
const SHORTCUTS: &[(&str, &str)] = &[
    ("Right Control", ""),
    ("Right Option", " (types @ or € on some keyboards)"),
    ("Control+Space", " (some code editors use it)"),
    ("F8", " (with Fn on some laptops)"),
    ("F9", " (with Fn on some laptops)"),
];

/// One mode as the Mode submenu lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuMode {
    pub id: ModeId,
    /// The name as a menu item takes it: one line, cut, `&` doubled.
    pub label: String,
}

/// The modes the tray menu shows and which one is selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuSettings {
    pub mode: ModeId,
    /// The selected mode's name in one line, for the bar.
    pub mode_name: String,
    pub modes: Vec<MenuMode>,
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
            .map(|mode| MenuMode {
                id: mode.id.clone(),
                label: escape_mnemonics(&shown_name(mode)),
            })
            .collect();
        // The menu does not list Raw, and the engine falls back to Clean.
        let selected = settings
            .find_mode(&settings.mode)
            .unwrap_or_else(Mode::clean);
        Self {
            mode: settings.mode.clone(),
            mode_name: shown_name(&selected),
            modes,
        }
    }

    pub fn mode_id_at(&self, slot: usize) -> Option<&ModeId> {
        self.modes.get(slot).map(|mode| &mode.id)
    }

    pub fn selected_mode_slot(&self) -> Option<usize> {
        self.modes.iter().position(|mode| mode.id == self.mode)
    }
}

fn shown_name(mode: &Mode) -> String {
    match one_line_preview(&mode.name) {
        name if name.is_empty() => one_line_preview(mode.id.as_str()),
        name => name,
    }
}

/// One microphone or model the system has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListChoice {
    /// What the setting saves.
    pub id: String,
    pub name: String,
}

/// What reading one of the system's lists gave. `None` when it could not be read.
pub type ListRead = Option<Vec<ListChoice>>;

/// The lists some settings choose from. `None` when no read has finished yet.
#[derive(Debug, Clone, Default)]
pub struct MenuLists {
    pub microphones: Option<ListRead>,
    pub speech_models: Option<ListRead>,
}

/// What the Settings submenu is drawn from.
pub struct SettingsState<'a> {
    pub settings: &'a Settings,
    /// Whether a click may change the engine's settings. `false` during a dictation.
    pub editable: bool,
    /// What the registry says about starting at sign-in.
    pub start_at_sign_in: bool,
    pub lists: &'a MenuLists,
}

/// One setting and the value a click gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingChange {
    pub id: &'static str,
    pub value: SettingValue,
}

impl SettingChange {
    pub fn mode(id: ModeId) -> Self {
        Self {
            id: MODE_ID,
            value: SettingValue::ListItem(Some(id.0)),
        }
    }
}

/// The Settings submenu as it opens, and what each of its choices changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsSubmenu {
    pub item: TrayMenuItem,
    changes: Vec<SettingChange>,
}

impl SettingsSubmenu {
    pub fn new(state: &SettingsState<'_>) -> Self {
        Self::from_descriptors(&setting_descriptors(), state)
    }

    fn from_descriptors(descriptors: &[SettingDescriptor], state: &SettingsState<'_>) -> Self {
        let mut items = Vec::new();
        let mut changes = Vec::new();
        let mut group = None;
        for desc in descriptors {
            if desc.id == MODE_ID || !desc.platforms.contains(&SettingPlatform::Windows) {
                continue;
            }
            let Ok(value) = get_setting(state.settings, desc.id) else {
                continue;
            };
            if group.is_some_and(|last| last != desc.group) {
                items.push(TrayMenuItem::Separator);
            }
            group = Some(desc.group);
            items.push(setting_item(desc, value, state, &mut changes));
        }
        Self {
            item: TrayMenuItem::Submenu {
                label: SETTINGS_SUBMENU_LABEL.to_owned(),
                // Open to look at during a dictation too: its items are then disabled.
                enabled: true,
                items,
            },
            changes,
        }
    }

    /// Adds the rewriting model at the end: how far its download is, or the item that gets it.
    pub fn add_rewriting_model(&mut self, models: &ModelStates, enabled: bool) {
        let progress = model_progress(ModelRole::Rewrite, models.rewrite).map(TrayMenuItem::Note);
        let more = model_items(ModelRole::Rewrite, models, enabled);
        if let TrayMenuItem::Submenu { items, .. } = &mut self.item
            && !more.is_empty()
        {
            items.push(TrayMenuItem::Separator);
            items.extend(progress);
            items.extend(more);
        }
    }

    /// What choosing the item with [`TrayCommand::ChangeSetting`] of `slot` changes.
    pub fn change_at(&self, slot: usize) -> Option<&SettingChange> {
        self.changes.get(slot)
    }
}

fn setting_item(
    desc: &SettingDescriptor,
    value: SettingValue,
    state: &SettingsState<'_>,
    changes: &mut Vec<SettingChange>,
) -> TrayMenuItem {
    let mut label = escape_mnemonics(desc.label);
    let mut command = |value: SettingValue| {
        changes.push(SettingChange { id: desc.id, value });
        TrayCommand::ChangeSetting(changes.len() - 1)
    };
    let choices = match (&desc.kind, &value) {
        (SettingKind::Switch, _) => {
            let (checked, enabled) = if desc.id == LAUNCH_AT_LOGIN_ID {
                // The registry, not the engine, so it also works during a dictation.
                (state.start_at_sign_in, true)
            } else {
                (value == SettingValue::Bool(true), state.editable)
            };
            return TrayMenuItem::Check {
                command: command(SettingValue::Bool(!checked)),
                label,
                checked,
                enabled,
            };
        }
        (SettingKind::Shortcut, SettingValue::Shortcut(binding)) => {
            label = format!(
                "{label}\t{}",
                escape_mnemonics(&windows_hotkey_label(binding))
            );
            shortcut_choices(binding)
        }
        (SettingKind::Choice { choices }, _) => Choices {
            note: None,
            list: choices
                .iter()
                .map(|choice| {
                    (
                        choice.label.to_owned(),
                        SettingValue::Choice(choice.id.to_owned()),
                    )
                })
                .collect(),
        },
        (
            SettingKind::Number {
                min,
                max,
                unit,
                nullable,
                none_label,
            },
            SettingValue::Number(now),
        ) => Choices {
            note: None,
            list: number_steps(unit, *min..=*max, *now)
                .into_iter()
                .map(|step| (number_label(step, unit), SettingValue::Number(Some(step))))
                .chain(nullable.then(|| {
                    let none = none_label.unwrap_or(DEFAULT_CHOICE).to_owned();
                    (none, SettingValue::Number(None))
                }))
                .collect(),
        },
        (SettingKind::PlatformList { source, nullable }, SettingValue::ListItem(now)) => {
            list_choices(*source, *nullable, now.as_deref(), state)
        }
        // `get_setting` gives each kind its own type of value.
        _ => Choices::default(),
    };
    let items = choices
        .note
        .into_iter()
        .map(|note| TrayMenuItem::Note(note.to_owned()))
        .chain(choices.list.into_iter().map(|(text, choice)| {
            TrayMenuItem::Radio(TrayRadioItem {
                selected: choice == value,
                command: command(choice),
                text: escape_mnemonics(&text),
                enabled: state.editable,
            })
        }))
        .collect();
    TrayMenuItem::Submenu {
        label,
        enabled: state.editable,
        items,
    }
}

/// The choices of one submenu, each with its text and the value it sets, under an optional note.
#[derive(Default)]
struct Choices {
    note: Option<&'static str>,
    list: Vec<(String, SettingValue)>,
}

/// `SHORTCUTS`, and the one set now if it is another.
fn shortcut_choices(now: &HotkeyBinding) -> Choices {
    // As the engine writes it, so that the same keys in another order are the same shortcut.
    let same = |binding: &HotkeyBinding| binding.to_string() == now.to_string();
    let mut list: Vec<(String, HotkeyBinding)> = SHORTCUTS
        .iter()
        .filter_map(|(keys, note)| {
            let binding = HotkeyBinding::parse(keys).ok()?;
            let label = format!("{}{note}", windows_hotkey_label(&binding));
            // The mark goes to the choice whose value is the one that is set.
            let binding = if same(&binding) { now.clone() } else { binding };
            Some((label, binding))
        })
        .collect();
    if !list.iter().any(|(_, binding)| binding == now) {
        list.push((windows_hotkey_label(now), now.clone()));
    }
    Choices {
        note: None,
        list: list
            .into_iter()
            .map(|(label, binding)| (label, SettingValue::Shortcut(binding)))
            .collect(),
    }
}

/// The steps offered for a number in `unit`, with the value set now in its place among them.
fn number_steps(unit: &str, range: RangeInclusive<u32>, now: Option<u32>) -> Vec<u32> {
    let steps = match unit {
        "days" => DAY_STEPS,
        "seconds" => SECOND_STEPS,
        _ => &[*range.start(), *range.end()],
    };
    let mut steps: Vec<u32> = steps
        .iter()
        .copied()
        .filter(|step| range.contains(step))
        .chain(now)
        .collect();
    steps.sort_unstable();
    steps.dedup();
    steps
}

/// `300` in `seconds` is "5 minutes", and `1` in `days` is "1 day".
fn number_label(number: u32, unit: &str) -> String {
    let (number, unit) = match unit {
        "seconds" if number >= 60 && number.is_multiple_of(60) => (number / 60, "minutes"),
        _ => (number, unit),
    };
    let unit = if number == 1 {
        unit.strip_suffix('s').unwrap_or(unit)
    } else {
        unit
    };
    format!("{number} {unit}")
}

/// The choices from one of the system's lists. What is set now is always among them, also when
/// the list does not have it or is not known.
fn list_choices(
    source: SettingListSource,
    nullable: bool,
    now: Option<&str>,
    state: &SettingsState<'_>,
) -> Choices {
    let modes;
    let read = match source {
        SettingListSource::Microphones => state.lists.microphones.as_ref(),
        SettingListSource::SpeechModels => state.lists.speech_models.as_ref(),
        SettingListSource::Modes => {
            modes = Some(
                state
                    .settings
                    .modes
                    .iter()
                    .map(|mode| ListChoice {
                        id: mode.id.0.clone(),
                        name: mode.name.clone(),
                    })
                    .collect(),
            );
            Some(&modes)
        }
    };
    let known = read.and_then(Option::as_deref);
    let note = match read {
        None => Some(LOADING_LIST),
        Some(None) => Some(UNREADABLE_LIST),
        Some(Some(_)) => None,
    };
    let found = known.unwrap_or_default();
    // As the engine finds a microphone: by its id, else by its name.
    let chosen = now.and_then(|now| {
        found
            .iter()
            .position(|choice| choice.id == now)
            .or_else(|| {
                found.iter().position(|choice| {
                    source == SettingListSource::Microphones
                        && choice.name.eq_ignore_ascii_case(now)
                })
            })
    });
    let value = |id: &str| SettingValue::ListItem(Some(id.to_owned()));
    let mut list = Vec::new();
    if nullable {
        list.push((DEFAULT_CHOICE.to_owned(), SettingValue::ListItem(None)));
    }
    for (at, choice) in found.iter().enumerate() {
        if at >= MAX_LIST_CHOICES && chosen != Some(at) {
            continue;
        }
        let name = match one_line(&choice.name, LIST_NAME_MAX_CHARS) {
            name if name.is_empty() => one_line(&choice.id, LIST_NAME_MAX_CHARS),
            name => name,
        };
        // The one set keeps the value it was set with, which may be its name.
        let id = now.filter(|_| chosen == Some(at)).unwrap_or(&choice.id);
        list.push((name, value(id)));
    }
    if let (Some(now), None) = (now, chosen) {
        let gone = known.is_some();
        let text = match source {
            // The id of a microphone is a code that says nothing to a person.
            SettingListSource::Microphones if gone => "Chosen microphone (not connected)".into(),
            SettingListSource::Microphones => "Chosen microphone".into(),
            _ if gone => format!("{} (not installed)", one_line_preview(now)),
            _ => one_line_preview(now),
        };
        list.push((text, value(now)));
    }
    Choices { note, list }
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
    change: &SettingChange,
    session_in_progress: bool,
) -> Result<Option<Settings>> {
    if session_in_progress {
        return Ok(None);
    }
    let mut settings = running.current();
    if let (MODE_ID, SettingValue::ListItem(Some(id))) = (change.id, &change.value) {
        // `set_setting` also finds built-in modes the list does not hold.
        if !settings.modes.iter().any(|mode| mode.id.as_str() == id) {
            return Err(InflectError::Io(format!("mode no longer exists: {id}")));
        }
    }
    set_setting(&mut settings, change.id, change.value.clone())?;
    running.update(settings.clone())?;
    Ok(Some(settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_setup::ModelState;
    use inflect_core::{DataPaths, Mode, ModeKind, ModelId, PolishBackend};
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
    // 9. A setting the engine lists for Windows is missing from the submenu, one it does not list
    //    (live words) shows, Mode shows twice, or a help text reaches a label.
    // 10. A choice changes another setting or another value than its label says, or the mark sits
    //     on another choice than the one set.
    // 11. A chosen microphone that was unplugged, a deleted model, or a number between the steps
    //     leaves no choice marked, so the menu says nothing about what is set.
    // 12. A list that has not been read yet or cannot be read looks like a PC with no microphone.
    // 13. During a dictation a choice stays enabled, or the marks change.
    // 14. The sign-in switch shows the settings file instead of the registry, or is disabled when
    //     the engine is not there, where it still works.
    // 15. A device name with `&`, a line break or a hundred characters breaks the menu.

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

    fn switch(id: &'static str, on: bool) -> SettingChange {
        SettingChange {
            id,
            value: SettingValue::Bool(on),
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
        assert_eq!(menu.mode_name, "Q&A Notes draft");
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
        assert_eq!(menu.mode_name, "Raw", "the bar still names it");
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

        let returned = apply_setting_change(&engine, &switch("sounds", false), false);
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
                SettingChange::mode(ModeId::new("mine")),
                Settings {
                    mode: ModeId::new("mine"),
                    ..before.clone()
                },
            ),
            (
                switch("sounds", true),
                Settings {
                    sounds: true,
                    ..before.clone()
                },
            ),
            (switch("app_styles.enabled", false), {
                let mut settings = before.clone();
                settings.app_styles.enabled = false;
                settings
            }),
        ] {
            let engine = FakeEngine::new(before.clone());
            let returned = apply_setting_change(&engine, &change, false).unwrap();
            assert_eq!(returned.as_ref(), Some(&expected));
            assert_eq!(engine.settings.into_inner(), expected);
        }
    }

    #[test]
    fn a_click_during_a_dictation_never_reaches_the_engine() {
        let engine = FakeEngine::new(Settings::default());
        for change in [
            SettingChange::mode(ModeId::prompt()),
            switch("sounds", false),
            switch("app_styles.enabled", false),
        ] {
            assert_eq!(apply_setting_change(&engine, &change, true).unwrap(), None);
        }
        assert_eq!(engine.calls.get(), 0);
    }

    #[test]
    fn a_mode_that_left_the_list_is_refused_even_when_a_built_in_has_its_id() {
        // The menu showed a custom mode with the id "raw", and it is gone when it is chosen.
        for id in [ModeId::raw(), ModeId::new("deleted")] {
            let engine = FakeEngine::new(Settings::default());
            let change = SettingChange::mode(id.clone());
            let refused = apply_setting_change(&engine, &change, false).unwrap_err();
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
        assert!(apply_setting_change(&engine, &switch("sounds", false), false).is_err());
    }

    fn read_lists(microphones: &[(&str, &str)], speech_models: &[(&str, &str)]) -> MenuLists {
        let read = |list: &[(&str, &str)]| {
            Some(Some(
                list.iter()
                    .map(|&(id, name)| ListChoice {
                        id: id.to_owned(),
                        name: name.to_owned(),
                    })
                    .collect(),
            ))
        };
        MenuLists {
            microphones: read(microphones),
            speech_models: read(speech_models),
        }
    }

    fn submenu(settings: &Settings, lists: &MenuLists) -> SettingsSubmenu {
        SettingsSubmenu::new(&SettingsState {
            settings,
            editable: true,
            start_at_sign_in: false,
            lists,
        })
    }

    fn items(submenu: &SettingsSubmenu) -> &[TrayMenuItem] {
        let TrayMenuItem::Submenu { items, .. } = &submenu.item else {
            panic!("not a submenu: {:?}", submenu.item);
        };
        items
    }

    /// The choices of the submenu titled `title`, which may show its value after a tab.
    fn choices<'a>(submenu: &'a SettingsSubmenu, title: &str) -> &'a [TrayMenuItem] {
        items(submenu)
            .iter()
            .find_map(|item| match item {
                TrayMenuItem::Submenu { label, items, .. }
                    if label.split('\t').next() == title.split('\t').next() =>
                {
                    Some(&items[..])
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no submenu {title:?}"))
    }

    /// Each choice as its label, whether it is marked, and the value choosing it sets.
    fn values(submenu: &SettingsSubmenu, title: &str) -> Vec<(String, bool, SettingValue)> {
        choices(submenu, title)
            .iter()
            .filter_map(|item| match item {
                TrayMenuItem::Radio(radio) => {
                    let TrayCommand::ChangeSetting(slot) = radio.command else {
                        panic!("{radio:?} changes no setting");
                    };
                    let change = submenu.change_at(slot).expect("the choice has a change");
                    Some((radio.text.clone(), radio.selected, change.value.clone()))
                }
                _ => None,
            })
            .collect()
    }

    fn notes(items: &[TrayMenuItem]) -> Vec<&str> {
        items
            .iter()
            .filter_map(|item| match item {
                TrayMenuItem::Note(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    fn marked(values: &[(String, bool, SettingValue)]) -> Vec<&str> {
        values
            .iter()
            .filter(|(_, selected, _)| *selected)
            .map(|(label, _, _)| label.as_str())
            .collect()
    }

    /// The label of every item, and "-" for a separator.
    fn outline(items: &[TrayMenuItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                TrayMenuItem::Separator => "-".to_owned(),
                TrayMenuItem::Note(text) => format!("({text})"),
                TrayMenuItem::Check { label, checked, .. } => {
                    format!("[{}] {label}", if *checked { "x" } else { " " })
                }
                TrayMenuItem::Submenu { label, .. } => format!("{label} >"),
                other => panic!("unexpected item {other:?}"),
            })
            .collect()
    }

    #[test]
    fn the_settings_submenu_is_the_engine_s_list_for_windows_in_its_groups() {
        let settings = Settings {
            // The default differs between the Mac this also runs on and Windows.
            hotkey: HotkeyBinding::parse("Ctrl+Shift+J").unwrap(),
            ..Settings::default()
        };
        let menu = submenu(&settings, &read_lists(&[], &[]));
        assert!(matches!(
            &menu.item,
            TrayMenuItem::Submenu { label, enabled: true, .. } if label == "Settings"
        ));
        assert_eq!(
            outline(items(&menu)),
            [
                "Hold to talk\tCtrl + Shift + J >",
                "Double-tap for hands-free >",
                "[ ] Smart formatting",
                "Microphone >",
                "Speech model >",
                "-",
                "[x] Write for the app",
                "-",
                "After dictation >",
                "[x] Restore previous clipboard",
                "-",
                "[ ] Launch at login",
                "[x] Play sounds when recording starts and stops",
                "-",
                "Release channel >",
                "[x] Check automatically",
                "-",
                "[x] Save history",
                "Keep dictations for >",
                "-",
                "Unload after >",
            ]
        );
    }

    #[test]
    fn a_setting_the_engine_adds_shows_up_and_one_not_for_windows_does_not() {
        let mut added = inflect_core::setting_descriptor("smart_formatting").unwrap();
        added.label = "Tabs & spaces";
        added.help = "Kept on this Mac.";
        let mut mac_only = added.clone();
        mac_only.label = "Dock icon";
        mac_only.platforms = &[SettingPlatform::MacOs];
        let settings = Settings::default();
        let menu = SettingsSubmenu::from_descriptors(
            &[mac_only, added],
            &SettingsState {
                settings: &settings,
                editable: true,
                start_at_sign_in: false,
                lists: &MenuLists::default(),
            },
        );
        assert_eq!(outline(items(&menu)), ["[ ] Tabs && spaces"]);
    }

    #[test]
    fn every_choice_makes_the_change_its_label_names_and_the_mark_follows() {
        let lists = read_lists(&[("usb", "USB mic")], &[("nano", "Nano")]);
        let settings = Settings::default();
        let menu = submenu(&settings, &lists);
        let choice = |id: &str| SettingValue::Choice(id.to_owned());
        let item = |id: Option<&str>| SettingValue::ListItem(id.map(str::to_owned));
        let number = SettingValue::Number;
        for (title, expected) in [
            (
                "Double-tap for hands-free",
                vec![
                    ("Hold to talk", choice("hold")),
                    ("Toggle", choice("toggle")),
                    ("Hold and double-tap", choice("hold_and_double_tap")),
                ],
            ),
            (
                "Microphone",
                vec![("Default", item(None)), ("USB mic", item(Some("usb")))],
            ),
            (
                "Speech model",
                vec![("Default", item(None)), ("Nano", item(Some("nano")))],
            ),
            (
                "After dictation",
                vec![
                    ("Paste at cursor", choice("true")),
                    ("Clipboard only", choice("false")),
                ],
            ),
            (
                "Release channel",
                vec![("Stable", choice("stable")), ("Nightly", choice("nightly"))],
            ),
            (
                "Keep dictations for",
                vec![
                    ("1 day", number(Some(1))),
                    ("7 days", number(Some(7))),
                    ("30 days", number(Some(30))),
                    ("90 days", number(Some(90))),
                    ("Forever", number(None)),
                ],
            ),
            (
                "Unload after",
                vec![
                    ("1 minute", number(Some(60))),
                    ("5 minutes", number(Some(300))),
                    ("10 minutes", number(Some(600))),
                    ("30 minutes", number(Some(1800))),
                    ("Keep loaded", number(None)),
                ],
            ),
        ] {
            let offered: Vec<(String, SettingValue)> = values(&menu, title)
                .into_iter()
                .map(|(label, _, value)| (label, value))
                .collect();
            let expected: Vec<(String, SettingValue)> = expected
                .into_iter()
                .map(|(label, value)| (label.to_owned(), value))
                .collect();
            assert_eq!(offered, expected, "{title}");
        }

        // Each choice, made in turn, is the one the next menu marks, and no other setting moves.
        for slot in 0..menu.changes.len() {
            let change = menu.change_at(slot).unwrap();
            if change.id == LAUNCH_AT_LOGIN_ID {
                continue;
            }
            let engine = FakeEngine::new(settings.clone());
            let changed = apply_setting_change(&engine, change, false)
                .unwrap()
                .unwrap();
            assert_eq!(get_setting(&changed, change.id).unwrap(), change.value);
            for desc in setting_descriptors() {
                if desc.id != change.id {
                    assert_eq!(
                        get_setting(&changed, desc.id).unwrap(),
                        get_setting(&settings, desc.id).unwrap(),
                        "{change:?} moved {}",
                        desc.id
                    );
                }
            }
            let next = submenu(&changed, &lists);
            let desc = inflect_core::setting_descriptor(change.id).unwrap();
            if desc.kind == SettingKind::Switch {
                let on = SettingValue::Bool(true) == change.value;
                assert!(
                    outline(items(&next)).contains(&format!(
                        "[{}] {}",
                        if on { "x" } else { " " },
                        desc.label
                    )),
                    "{change:?}"
                );
            } else {
                let shown = values(&next, desc.label);
                let marks: Vec<&SettingValue> = shown
                    .iter()
                    .filter(|(_, selected, _)| *selected)
                    .map(|(_, _, value)| value)
                    .collect();
                assert_eq!(marks, [&change.value], "{change:?}");
            }
        }
        assert_eq!(menu.change_at(menu.changes.len()), None);
    }

    // Failure modes: the rewriting model is offered when it is here or before the speech model is,
    // or its download cannot be followed or stopped.
    #[test]
    fn the_rewriting_model_is_the_last_item_until_it_is_here() {
        let tail = |speech, rewrite, enabled| {
            let mut menu = submenu(&Settings::default(), &read_lists(&[], &[]));
            let before = items(&menu).len();
            let models = ModelStates {
                speech,
                rewrite,
                rewrite_bytes: 1_117_320_736,
                ..ModelStates::default()
            };
            menu.add_rewriting_model(&models, enabled);
            items(&menu)[before..].to_vec()
        };
        let entry = |command, text: &str, enabled| TrayMenuItem::Entry {
            command,
            text: text.to_owned(),
            enabled,
        };
        let get = |enabled| {
            let label = "Download rewriting model (1.1 GB)…";
            entry(
                TrayCommand::DownloadModel(ModelRole::Rewrite),
                label,
                enabled,
            )
        };
        use ModelState::{Downloading, Installed, Missing, Queued};
        assert_eq!(tail(Installed, Installed, true), []);
        assert_eq!(
            tail(Installed, Missing(None), true),
            [TrayMenuItem::Separator, get(true)]
        );
        assert_eq!(tail(Installed, Missing(None), false)[1], get(false));
        // A Yes while the other model comes is not lost, and the menu says when its turn is.
        assert_eq!(tail(Downloading(None), Missing(None), true)[1], get(true));
        assert_eq!(
            tail(Downloading(None), Queued, true)[1..],
            [
                TrayMenuItem::Note("The rewriting model is next".to_owned()),
                entry(
                    TrayCommand::CancelDownload(ModelRole::Rewrite),
                    "Cancel download",
                    true
                ),
            ]
        );
        assert_eq!(
            tail(Installed, Downloading(Some(9)), true),
            [
                TrayMenuItem::Separator,
                TrayMenuItem::Note("Downloading rewriting model: 9%".to_owned()),
                entry(
                    TrayCommand::CancelDownload(ModelRole::Rewrite),
                    "Cancel download",
                    true
                ),
            ]
        );
    }

    // Failure modes: the shortcut that works now has no mark or two, a choice sets another key than
    // it names, one cannot be saved, or one types a character or opens the Start menu unsaid.
    #[test]
    fn the_shortcut_submenu_marks_the_one_that_is_set_and_offers_keys_that_are_safe_to_hold() {
        let menu_for = |hotkey: &str| {
            let settings = Settings {
                hotkey: HotkeyBinding::parse(hotkey).unwrap(),
                ..Settings::default()
            };
            let menu = submenu(&settings, &read_lists(&[], &[]));
            let title = match &items(&menu)[0] {
                TrayMenuItem::Submenu { label, .. } => label.clone(),
                other => panic!("{other:?}"),
            };
            (title.clone(), values(&menu, &title))
        };
        let (title, offered) = menu_for("Right Control");
        assert_eq!(title, "Hold to talk\tRight Ctrl");
        assert_eq!(marked(&offered), ["Right Ctrl"]);
        assert!((4..=6).contains(&offered.len()));

        for (label, _, value) in &offered {
            let SettingValue::Shortcut(binding) = value else {
                panic!("{value:?}");
            };
            assert_eq!(binding.validate(), Ok(()));
            let name = windows_hotkey_label(binding);
            assert!(label.starts_with(&name), "{label} sets {name}");
            assert!(!name.contains("Win"), "{name} opens the Start menu");
            if name == "Right Alt" {
                assert!(label.contains('@'), "{label} does not say what it types");
            }
            let (_, after) = menu_for(&binding.to_string());
            assert_eq!(marked(&after), [label.as_str()], "after choosing {name}");
            assert_eq!(after.len(), offered.len());
        }

        // One set with `inflect config`.
        let (title, values) = menu_for("Ctrl+Shift+J");
        assert_eq!(title, "Hold to talk\tCtrl + Shift + J");
        assert_eq!(marked(&values), ["Ctrl + Shift + J"]);
        assert_eq!(values.len(), offered.len() + 1);
    }

    #[test]
    fn what_is_set_is_marked_even_when_the_system_or_the_steps_do_not_have_it() {
        let mut settings = Settings {
            mic_device: Some("{0.0.1}.{gone}".to_owned()),
            speech_model: Some(ModelId::new("deleted-model")),
            ..Settings::default()
        };
        settings.history.retention_days = Some(14);
        settings.warm.unload_after_idle_secs = Some(45);
        let lists = read_lists(&[("usb", "USB mic")], &[("nano", "Nano")]);
        let menu = submenu(&settings, &lists);

        let microphones = values(&menu, "Microphone");
        assert_eq!(marked(&microphones), ["Chosen microphone (not connected)"]);
        assert_eq!(
            microphones.last().unwrap().2,
            SettingValue::ListItem(settings.mic_device.clone()),
            "choosing it again keeps it"
        );
        assert_eq!(
            marked(&values(&menu, "Speech model")),
            ["deleted-model (not installed)"]
        );
        let days = values(&menu, "Keep dictations for");
        assert_eq!(marked(&days), ["14 days"]);
        assert_eq!(days[2].0, "14 days", "in its place between the steps");
        assert_eq!(marked(&values(&menu, "Unload after")), ["45 seconds"]);

        // The engine also finds a microphone by its name.
        settings.mic_device = Some("usb MIC".to_owned());
        assert_eq!(
            marked(&values(&submenu(&settings, &lists), "Microphone")),
            ["USB mic"]
        );
    }

    #[test]
    fn a_list_not_read_yet_or_unreadable_says_so_and_keeps_the_choice() {
        let settings = Settings {
            mic_device: Some("usb".to_owned()),
            ..Settings::default()
        };
        for (microphones, note) in [(None, LOADING_LIST), (Some(None), UNREADABLE_LIST)] {
            let menu = submenu(
                &settings,
                &MenuLists {
                    microphones,
                    speech_models: None,
                },
            );
            assert_eq!(notes(choices(&menu, "Microphone")), [note]);
            // Nothing says it is gone: the list is not known.
            assert_eq!(marked(&values(&menu, "Microphone")), ["Chosen microphone"]);
            assert_eq!(marked(&values(&menu, "Speech model")), ["Default"]);
        }
        let read = submenu(&settings, &read_lists(&[], &[]));
        assert!(notes(choices(&read, "Microphone")).is_empty());
    }

    #[test]
    fn during_a_dictation_nothing_but_the_sign_in_switch_can_be_chosen() {
        fn enabled(items: &[TrayMenuItem], out: &mut Vec<String>) {
            for item in items {
                match item {
                    TrayMenuItem::Check {
                        label,
                        enabled: true,
                        ..
                    } => out.push(label.clone()),
                    TrayMenuItem::Radio(radio) if radio.enabled => out.push(radio.text.clone()),
                    TrayMenuItem::Submenu {
                        label,
                        enabled: on,
                        items,
                    } => {
                        if *on {
                            out.push(label.clone());
                        }
                        enabled(items, out);
                    }
                    _ => {}
                }
            }
        }
        let settings = Settings::default();
        let lists = read_lists(&[("usb", "USB mic")], &[]);
        let state = |editable| SettingsState {
            settings: &settings,
            editable,
            start_at_sign_in: true,
            lists: &lists,
        };
        let during = SettingsSubmenu::new(&state(false));
        let mut choosable = Vec::new();
        enabled(std::slice::from_ref(&during.item), &mut choosable);
        assert_eq!(choosable, ["Settings", "Launch at login"]);
        let after = SettingsSubmenu::new(&state(true));
        assert_eq!(
            outline(items(&during)),
            outline(items(&after)),
            "the marks stay as they were"
        );
    }

    #[test]
    fn the_sign_in_switch_shows_the_registry_not_the_settings_file() {
        let label = inflect_core::setting_descriptor(LAUNCH_AT_LOGIN_ID)
            .unwrap()
            .label;
        for (in_file, in_registry) in [(true, false), (false, true)] {
            let settings = Settings {
                launch_at_login: in_file,
                ..Settings::default()
            };
            let menu = SettingsSubmenu::new(&SettingsState {
                settings: &settings,
                editable: true,
                start_at_sign_in: in_registry,
                lists: &MenuLists::default(),
            });
            let change = items(&menu)
                .iter()
                .find_map(|item| match item {
                    TrayMenuItem::Check {
                        command: TrayCommand::ChangeSetting(slot),
                        label: text,
                        checked,
                        ..
                    } if text == label => Some((*checked, menu.change_at(*slot).unwrap().clone())),
                    _ => None,
                })
                .expect("the sign-in switch");
            assert_eq!(
                change,
                (in_registry, switch(LAUNCH_AT_LOGIN_ID, !in_registry))
            );
        }
    }

    #[test]
    fn a_long_or_odd_device_name_fits_a_menu_item_and_every_choice_has_an_id() {
        let long = "n".repeat(200);
        let mut found = vec![("a", "Mic & line\r\n\tin"), ("b", " \u{0} "), ("c", &long)];
        let ids: Vec<String> = (0..200).map(|n| format!("mic-{n}")).collect();
        found.extend(ids.iter().map(|id| (id.as_str(), id.as_str())));
        let settings = Settings {
            mic_device: Some("mic-199".to_owned()),
            ..Settings::default()
        };
        let menu = submenu(&settings, &read_lists(&found, &found));
        let shown = values(&menu, "Microphone");
        assert_eq!(shown[1].0, "Mic && line in");
        assert_eq!(shown[2].0, "b", "a blank name shows the id");
        assert_eq!(shown[3].0.chars().count(), LIST_NAME_MAX_CHARS);
        assert!(shown[3].0.ends_with('…'));
        assert_eq!(shown.len(), 1 + MAX_LIST_CHOICES + 1);
        assert_eq!(marked(&shown), ["mic-199"]);
        assert!(menu.changes.len() <= MAX_SETTING_CHANGES);
    }
}
