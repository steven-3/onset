//! The tray menu's modes, what each setting in the window can be set to, and how a choice changes
//! the running engine's settings. An edit `inflect config` makes to the file while the app runs is
//! neither shown nor applied, and the next change here replaces it, as on the Mac.

use crate::recent::{escape_mnemonics, one_line, one_line_preview};
use crate::tray_model::windows_hotkey_label;
use inflect_core::copy::FIX_SLIPS_OFF;
use inflect_core::{
    HotkeyBinding, InflectError, Mode, ModeId, Result, SettingDescriptor, SettingKind,
    SettingListSource, SettingValue, Settings, WarmPolicy, language_menu, set_setting,
};
use inflect_engine::Engine;
use std::ops::RangeInclusive;
use std::sync::{Mutex, MutexGuard, PoisonError};

pub const MODE_SUBMENU_LABEL: &str = "Mode";

const MODE_ID: &str = "mode";
/// Windows keeps this one in the registry, where setup and Startup apps change it too. The window
/// shows and changes the registry's value, not the one in the settings file.
pub const LAUNCH_AT_LOGIN_ID: &str = "launch_at_login";

/// Upper bound on mode items assigned Win32 menu command IDs (4 built-in + up to 60 custom).
pub const MAX_MENU_MODES: usize = 64;

/// The most microphones or models one menu lists. A chosen one past it is still listed. Onset's
/// own lists, the languages and the modes, are shown whole.
pub const MAX_LIST_CHOICES: usize = 64;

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

/// The keys offered to paste the last dictation. Neither types a character on a keyboard with
/// AltGr, and no app gets a key pressed with Win.
const PASTE_LAST_SHORTCUTS: &[(&str, &str)] =
    &[("Option+Command+V", ""), ("Control+Shift+Command+V", "")];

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
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MenuLists {
    pub microphones: Option<ListRead>,
    pub speech_models: Option<ListRead>,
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

/// What `desc` can be set to, `value` among them. A switch has no list.
pub(crate) fn setting_choices(
    desc: &SettingDescriptor,
    value: &SettingValue,
    settings: &Settings,
    lists: &MenuLists,
) -> Choices {
    match (&desc.kind, value) {
        (SettingKind::Shortcut, SettingValue::Shortcut(binding)) => {
            let offered = if desc.id == "hotkey" {
                SHORTCUTS
            } else {
                PASTE_LAST_SHORTCUTS
            };
            shortcut_choices(offered, binding)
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
                automatic_label,
            },
            SettingValue::Number(now),
        ) => Choices {
            note: None,
            list: automatic_label
                .map(|label| {
                    let automatic = SettingValue::Number(Some(WarmPolicy::AUTOMATIC));
                    (label.to_owned(), automatic)
                })
                .into_iter()
                .chain(
                    number_steps(
                        unit,
                        *min..=*max,
                        now.filter(|now| *now != WarmPolicy::AUTOMATIC),
                    )
                    .into_iter()
                    .map(|step| (number_label(step, unit), SettingValue::Number(Some(step)))),
                )
                .chain(nullable.then(|| {
                    let none = none_label.unwrap_or(DEFAULT_CHOICE).to_owned();
                    (none, SettingValue::Number(None))
                }))
                .collect(),
        },
        (SettingKind::PlatformList { source, nullable }, SettingValue::ListItem(now)) => {
            list_choices(*source, *nullable, now.as_deref(), settings, lists)
        }
        // `get_setting` gives each kind its own type of value.
        _ => Choices::default(),
    }
}

/// The choices of one setting, each with its text and the value it sets, under an optional note.
#[derive(Default)]
pub(crate) struct Choices {
    pub note: Option<&'static str>,
    pub list: Vec<(String, SettingValue)>,
}

/// The keys that are `offered`, and the one set now if it is another.
fn shortcut_choices(offered: &[(&str, &str)], now: &HotkeyBinding) -> Choices {
    // As the engine writes it, so that the same keys in another order are the same shortcut.
    let same = |binding: &HotkeyBinding| binding.to_string() == now.to_string();
    let mut list: Vec<(String, HotkeyBinding)> = offered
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
    settings: &Settings,
    lists: &MenuLists,
) -> Choices {
    let (modes, languages, services);
    let read = match source {
        SettingListSource::Microphones => lists.microphones.as_ref(),
        SettingListSource::SpeechModels => lists.speech_models.as_ref(),
        SettingListSource::Languages => {
            // Every language of any model. The engine speaks English to a model that does not
            // know the chosen one.
            languages = Some(
                language_menu(now, None, &[])
                    .choices
                    .into_iter()
                    .map(|(id, name)| ListChoice {
                        id: id.to_owned(),
                        name: name.to_owned(),
                    })
                    .collect(),
            );
            Some(&languages)
        }
        SettingListSource::Modes => {
            modes = Some(
                settings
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
        SettingListSource::Services => {
            services = Some(
                settings
                    .providers
                    .iter()
                    .filter(|service| settings.is_a_service(&service.id))
                    .map(|service| ListChoice {
                        id: service.id.0.clone(),
                        name: service.name.clone(),
                    })
                    .collect(),
            );
            Some(&services)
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
    let most = match source {
        SettingListSource::Microphones | SettingListSource::SpeechModels => MAX_LIST_CHOICES,
        SettingListSource::Languages | SettingListSource::Modes | SettingListSource::Services => {
            usize::MAX
        }
    };
    let mut list = Vec::new();
    if nullable {
        let none = match source {
            SettingListSource::Services => FIX_SLIPS_OFF,
            _ => DEFAULT_CHOICE,
        };
        list.push((none.to_owned(), SettingValue::ListItem(None)));
    }
    for (at, choice) in found.iter().enumerate() {
        if at >= most && chosen != Some(at) {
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
            SettingListSource::Services => format!("{} (not connected)", one_line_preview(now)),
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

/// Held from reading the running settings until they are written back. The tray's thread and the
/// window's both change them, and the later one must not write back what the other has replaced.
pub(crate) fn changing_settings() -> MutexGuard<'static, ()> {
    static CHANGING: Mutex<()> = Mutex::new(());
    CHANGING.lock().unwrap_or_else(PoisonError::into_inner)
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
    let _changing = changing_settings();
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
    use inflect_core::{
        DataPaths, Mode, ModeKind, ModelId, PolishBackend, get_setting, setting_descriptors,
    };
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
    // 9. A choice changes another setting or another value than its label says, or the mark sits
    //    on another choice than the one set.
    // 10. A chosen microphone that was unplugged, a deleted model, or a number between the steps
    //     leaves no choice marked, so the window says nothing about what is set.
    // 11. A list that has not been read yet or cannot be read looks like a PC with no microphone.
    // 12. A device name with a line break or a hundred characters breaks the menu.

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
        assert_eq!(menu.mode, ModeId::new("qa-notes"));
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
        assert!(!menu.modes.iter().any(|mode| mode.id == menu.mode));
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
    fn a_custom_mode_can_be_chosen_and_nothing_else_changes() {
        let mut before = Settings::default();
        before.modes.push(custom_mode("mine", "Mine"));
        let expected = Settings {
            mode: ModeId::new("mine"),
            ..before.clone()
        };
        let engine = FakeEngine::new(before);
        let change = SettingChange::mode(ModeId::new("mine"));
        let returned = apply_setting_change(&engine, &change, false).unwrap();
        assert_eq!(returned.as_ref(), Some(&expected));
        assert_eq!(engine.settings.into_inner(), expected);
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

    /// What the setting `id` can be set to, and what is chosen.
    fn choices(settings: &Settings, lists: &MenuLists, id: &str) -> Choices {
        let desc = inflect_core::setting_descriptor(id).unwrap();
        let value = get_setting(settings, id).unwrap();
        setting_choices(&desc, &value, settings, lists)
    }

    /// Each choice as its label, whether it is marked, and the value choosing it sets.
    fn values(
        settings: &Settings,
        lists: &MenuLists,
        id: &str,
    ) -> Vec<(String, bool, SettingValue)> {
        let now = get_setting(settings, id).unwrap();
        choices(settings, lists, id)
            .list
            .into_iter()
            .map(|(label, value)| (label, value == now, value))
            .collect()
    }

    fn marked(values: &[(String, bool, SettingValue)]) -> Vec<&str> {
        values
            .iter()
            .filter(|(_, selected, _)| *selected)
            .map(|(label, _, _)| label.as_str())
            .collect()
    }

    #[test]
    fn every_choice_makes_the_change_its_label_names_and_the_mark_follows() {
        let lists = read_lists(&[("usb", "USB mic")], &[("nano", "Nano")]);
        let settings = Settings::default();
        let choice = |id: &str| SettingValue::Choice(id.to_owned());
        let item = |id: Option<&str>| SettingValue::ListItem(id.map(str::to_owned));
        let number = SettingValue::Number;
        for (id, expected) in [
            (
                "activation",
                vec![
                    ("Hold to dictate", choice("hold")),
                    ("Toggle", choice("toggle")),
                    ("Hold and double-tap", choice("hold_and_double_tap")),
                ],
            ),
            (
                "mic_device",
                vec![("Default", item(None)), ("USB mic", item(Some("usb")))],
            ),
            (
                "speech_model",
                vec![("Default", item(None)), ("Nano", item(Some("nano")))],
            ),
            (
                "paste.paste_at_cursor",
                vec![
                    ("Paste at cursor", choice("true")),
                    ("Clipboard only", choice("false")),
                ],
            ),
            (
                "updates.channel",
                vec![("Stable", choice("stable")), ("Nightly", choice("nightly"))],
            ),
            (
                "history.retention_days",
                vec![
                    ("1 day", number(Some(1))),
                    ("7 days", number(Some(7))),
                    ("30 days", number(Some(30))),
                    ("90 days", number(Some(90))),
                    ("Forever", number(None)),
                ],
            ),
            (
                "warm.unload_after_idle_secs",
                vec![
                    ("Automatic", number(Some(WarmPolicy::AUTOMATIC))),
                    ("1 minute", number(Some(60))),
                    ("5 minutes", number(Some(300))),
                    ("10 minutes", number(Some(600))),
                    ("30 minutes", number(Some(1800))),
                    ("Keep loaded", number(None)),
                ],
            ),
        ] {
            let offered: Vec<(String, SettingValue)> = values(&settings, &lists, id)
                .into_iter()
                .map(|(label, _, value)| (label, value))
                .collect();
            let expected: Vec<(String, SettingValue)> = expected
                .into_iter()
                .map(|(label, value)| (label.to_owned(), value))
                .collect();
            assert_eq!(offered, expected, "{id}");
        }

        // Each choice, made in turn, is the one marked next, and no other setting moves.
        for desc in setting_descriptors() {
            for (_, _, value) in values(&settings, &lists, desc.id) {
                let change = SettingChange { id: desc.id, value };
                let engine = FakeEngine::new(settings.clone());
                let changed = apply_setting_change(&engine, &change, false)
                    .unwrap()
                    .unwrap();
                for other in setting_descriptors() {
                    let expected = if other.id == desc.id {
                        change.value.clone()
                    } else {
                        get_setting(&settings, other.id).unwrap()
                    };
                    assert_eq!(get_setting(&changed, other.id).unwrap(), expected);
                }
                let marks = values(&changed, &lists, desc.id)
                    .iter()
                    .filter(|(_, selected, _)| *selected)
                    .count();
                assert_eq!(marks, 1, "{change:?}");
            }
        }
    }

    // Failure modes: the shortcut that works now has no mark or two, a choice sets another key than
    // it names, one cannot be saved, or one types a character or opens the Start menu unsaid.
    #[test]
    fn the_shortcuts_mark_the_one_that_is_set_and_offer_keys_that_are_safe_to_hold() {
        let menu_for = |hotkey: &str| {
            let settings = Settings {
                hotkey: HotkeyBinding::parse(hotkey).unwrap(),
                ..Settings::default()
            };
            values(&settings, &read_lists(&[], &[]), "hotkey")
        };
        let offered = menu_for("Right Control");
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
            let after = menu_for(&binding.to_string());
            assert_eq!(marked(&after), [label.as_str()], "after choosing {name}");
            assert_eq!(after.len(), offered.len());
        }

        // One set with `inflect config`.
        let values = menu_for("Ctrl+Shift+J");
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
        let microphones = values(&settings, &lists, "mic_device");
        assert_eq!(marked(&microphones), ["Chosen microphone (not connected)"]);
        assert_eq!(
            microphones.last().unwrap().2,
            SettingValue::ListItem(settings.mic_device.clone()),
            "choosing it again keeps it"
        );
        assert_eq!(
            marked(&values(&settings, &lists, "speech_model")),
            ["deleted-model (not installed)"]
        );
        let days = values(&settings, &lists, "history.retention_days");
        assert_eq!(marked(&days), ["14 days"]);
        assert_eq!(days[2].0, "14 days", "in its place between the steps");
        assert_eq!(
            marked(&values(&settings, &lists, "warm.unload_after_idle_secs")),
            ["45 seconds"]
        );

        // The engine also finds a microphone by its name.
        settings.mic_device = Some("usb MIC".to_owned());
        assert_eq!(
            marked(&values(&settings, &lists, "mic_device")),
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
            let lists = MenuLists {
                microphones,
                speech_models: None,
            };
            assert_eq!(choices(&settings, &lists, "mic_device").note, Some(note));
            // Nothing says it is gone: the list is not known.
            assert_eq!(
                marked(&values(&settings, &lists, "mic_device")),
                ["Chosen microphone"]
            );
            assert_eq!(
                marked(&values(&settings, &lists, "speech_model")),
                ["Default"]
            );
        }
        let read = choices(&settings, &read_lists(&[], &[]), "mic_device");
        assert_eq!(read.note, None);
    }

    #[test]
    fn a_long_or_odd_device_name_fits_a_menu_item() {
        let long = "n".repeat(200);
        let mut found = vec![("a", "Mic & line\r\n\tin"), ("b", " \u{0} "), ("c", &long)];
        let ids: Vec<String> = (0..200).map(|n| format!("mic-{n}")).collect();
        found.extend(ids.iter().map(|id| (id.as_str(), id.as_str())));
        let settings = Settings {
            mic_device: Some("mic-199".to_owned()),
            ..Settings::default()
        };
        let lists = read_lists(&found, &found);
        let shown = values(&settings, &lists, "mic_device");
        assert_eq!(shown[1].0, "Mic & line in");
        assert_eq!(shown[2].0, "b", "a blank name shows the id");
        assert_eq!(shown[3].0.chars().count(), LIST_NAME_MAX_CHARS);
        assert!(shown[3].0.ends_with('…'));
        assert_eq!(shown.len(), 1 + MAX_LIST_CHOICES + 1);
        assert_eq!(marked(&shown), ["mic-199"]);
    }
    // Failure mode: the menu stops in the middle of the alphabet.
    #[test]
    fn every_language_can_be_chosen() {
        let shown = values(
            &Settings::default(),
            &MenuLists::default(),
            "spoken_language",
        );
        let all = language_menu(None, None, &[]).choices;
        assert!(all.len() > MAX_LIST_CHOICES);
        for (id, _) in all {
            let value = SettingValue::ListItem(Some(id.to_owned()));
            assert!(shown.iter().any(|(_, _, it)| *it == value), "no {id}");
        }
    }
}
