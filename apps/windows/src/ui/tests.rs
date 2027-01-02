//! The pages, from the model to the places on the window. No screen, no font and no Windows.

use super::canvas::{Canvas, Color, Measure, Picture, Rect, Type};
use super::edit::{Edit, Secret};
use super::host::{HostState, Notice, Tone, WindowCommand};
use super::icons::Icon;
use super::model::{
    Effect, HEARD_FIELD, HISTORY_STEP, MEANT_FIELD, Model, Msg, PAGE_SCROLL, Page, SEARCH_FIELD,
    SettingsTab,
};
use super::modes::{INSTRUCTIONS_FIELD, ModeMsg, NAME_FIELD, TRY_FIELD, Tried};
use super::node::{Act, Content, Item, Layout, Len, Node, Paper, lay_out};
use super::paint::{Still, paint};
use super::services::{KEY_FIELD, MODEL_FIELD, ServiceMsg, URL_FIELD, Verdict};
use super::vocabulary::{HEARD_AS_FIELD, SPELLING_FIELD, WORD_SEARCH_FIELD, WordMsg};
use super::{Clock, settings, view};
use crate::model_setup::{ModelRole, ModelState, ModelStates, Problem, SpeakerDownload};
use crate::settings_menu::{MenuLists, MenuSettings, SettingChange};
use crate::tray_model::{TrayCommand, TrayStatusContext};
use crate::update_model::UpdateState;
use inflect_core::copy::{COPIED, HISTORY_FIX_NOT_FOUND, HISTORY_HIDDEN, HISTORY_RAW};
use inflect_core::tokens::layout;
use inflect_core::{
    Activation, AppContext, AppStyles, EngineStatus, HistoryEntry, HistoryId, HistoryStatus,
    InstalledModel, Mode, ModeId, ModeKind, ModelId, ModelKind, ModelSpec, PolishBackend,
    ProviderConfig, ProviderId, ProviderKind, RecordingTrigger, SettingPlatform, SettingValue,
    Settings, Style, StyleRule, Timings, VocabEntry, VocabId, VocabSource, find_provider_preset,
    setting_descriptors,
};
use std::collections::HashMap;

// Failure modes covered:
// 1. A part that takes what is left takes too much or too little, or a page that is too high
//    scrolls past its end.
// 2. A press goes to a part that is hidden under the title, under a sheet, or that is disabled.
// 3. Tab leaves an open sheet, or stops at a disabled part.
// 4. A setting for Windows is missing from the pages, or one that is added needs work here.
// 5. A setting can be changed during a dictation, or a copy takes the clipboard from it.
// 6. The words kept from a password field are drawn, read out or offered before they are asked
//    for, or a copy of them stays in Windows' clipboard history.
// 7. An answer to an older search replaces the newer one's.
// 8. "Fix a word" teaches a word the dictation does not have, or closes when it did not work.
// 9. The sidebar says Ready while dictation cannot work, or a notice offers nothing to do.
// 10. An edit goes out twice, or its sheet closes though it was not saved, or closes for an edit
//     that was made on the page.
// 11. Something is deleted without a question, or a Cancel there loses what was typed before.
// 12. A mode, a word or a service can be saved with a part missing, or with an empty line.
// 13. An answer to an older try or test shows under newer words.
// 14. A model's row offers what cannot be done, or its download changes what the row is about.
// 15. A press on a row's own button also presses the row, or the row hides its buttons from the
//     keyboard.
// 16. A key is drawn or read out.
// 17. In a small window, with large text or with long words, a part sticks out of what it is in,
//     or a button's words are cut.
// 18. On a screen between two whole scales, words are drawn in a width that cuts them.
// 19. Words from a password field are still open after a look at another page.

/// Every letter is this wide.
struct Letters(f32);

impl Measure for Letters {
    fn words(&mut self, words: &str, role: Type, width: f32, lines: Option<u32>) -> (f32, f32) {
        let whole = words.chars().count() as f32 * self.0;
        let needed = (whole / width).ceil().max(1.0);
        let shown = lines.map_or(needed, |most| needed.min(most as f32));
        (whole.min(width), shown * role.line())
    }
}

const DAY: u64 = 24 * 60 * 60 * 1000;
pub(super) const NOW: u64 = 1000 * DAY;

pub(super) struct Utc;

impl Clock for Utc {
    fn day(&self, epoch_ms: u64) -> i64 {
        (epoch_ms / DAY) as i64
    }

    fn today(&self) -> i64 {
        self.day(NOW)
    }

    fn time(&self, epoch_ms: u64) -> String {
        format!("at {}", epoch_ms % DAY)
    }

    fn date(&self, epoch_ms: u64) -> String {
        format!("day {}", self.day(epoch_ms))
    }
}

pub(super) fn ready() -> TrayStatusContext {
    TrayStatusContext {
        engine_available: true,
        starting: false,
        paused: false,
        hotkey_armed: true,
        engine_status: Some(EngineStatus::Ready),
        paste_at_cursor: true,
        active_confirmation: None,
        startup_error: None,
        hotkey_error: None,
        last_error: None,
        bar_error: None,
        session_in_progress: false,
        installing: false,
        menu_settings: MenuSettings::default(),
        models: ModelStates {
            speech: ModelState::Installed,
            ..ModelStates::default()
        },
        mic_blocked: false,
        mic_switch: None,
    }
}

pub(super) fn host(ctx: &TrayStatusContext) -> HostState {
    HostState::new(
        ctx,
        "Right Ctrl",
        &Settings::default(),
        false,
        UpdateState::Idle,
    )
}

pub(super) fn entry(at: u64, words: &str) -> HistoryEntry {
    HistoryEntry {
        id: HistoryId::new(format!("id-{at}")),
        created_at: at,
        raw_text: format!("um {words}"),
        final_text: words.to_owned(),
        mode: ModeId::clean(),
        model: ModelId::new("sample"),
        app: Some(AppContext {
            bundle_id: Some("notepad.exe".to_owned()),
            app_name: "Notepad".to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        }),
        audio_ms: 1000,
        timings: Timings::default(),
        status: HistoryStatus::Delivered,
        sensitive: false,
        blocked_by: None,
        style: None,
        rewrite: None,
        made: None,
    }
}

pub(super) fn with_history(entries: Vec<HistoryEntry>) -> Model {
    let mut model = Model::new(host(&ready()));
    model.update(Msg::History {
        search: String::new(),
        entries: Some(entries),
    });
    model
}

fn shown_at(model: &Model, height: f32, scrolled: f32) -> Layout {
    let offsets = HashMap::from([(PAGE_SCROLL.to_owned(), scrolled)]);
    lay_out(
        view(model, &Utc),
        1040.0,
        height,
        &offsets,
        &mut Letters(7.0),
    )
}

pub(super) fn shown(model: &Model) -> Layout {
    shown_at(model, 5000.0, 0.0)
}

/// Every word that is drawn or read out.
fn all_words(page: &Layout) -> String {
    let mut all = String::new();
    for item in &page.items {
        if let Content::Words { words, .. } = &item.content {
            all.push_str(words);
            all.push('\n');
        }
        if let Some(says) = &item.says {
            all.push_str(&format!("{}\n{}\n{}\n", says.name, says.help, says.value));
        }
    }
    all
}

fn press(model: &mut Model, id: &str) -> Vec<Effect> {
    let page = shown(model);
    let item = page.item(id).unwrap_or_else(|| panic!("no {id}"));
    let rect = item.rect;
    let hit = page
        .hit(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
        .unwrap_or_else(|| panic!("{id} cannot be pressed"));
    assert_eq!(hit.id, id);
    match hit.act.clone() {
        Some(Act::Do(msg)) => model.update(msg),
        other => panic!("{id} does {other:?}"),
    }
}

fn control<'a>(page: &'a Layout, id: &str) -> Vec<&'a Item> {
    let part = format!("{id}.");
    page.items
        .iter()
        .filter(|item| item.act.is_some() && (item.id == id || item.id.starts_with(&part)))
        .collect()
}

#[test]
fn what_is_left_goes_to_the_part_that_fills() {
    let row = Node::row(vec![
        Node::space(Len::Px(30.0), Len::Px(10.0)).id("first"),
        Node::space(Len::Fill, Len::Px(20.0)).id("middle"),
        Node::space(Len::Px(50.0), Len::Px(10.0)).id("last"),
    ])
    .gap(5.0)
    .pad(10.0, 0.0)
    .fill();
    let page = lay_out(row, 200.0, 40.0, &HashMap::new(), &mut Letters(7.0));
    let rect = |id| page.item(id).unwrap().rect;
    assert_eq!(rect("first"), Rect::new(10.0, 15.0, 30.0, 10.0));
    assert_eq!(rect("middle"), Rect::new(45.0, 10.0, 90.0, 20.0));
    assert_eq!(rect("last"), Rect::new(140.0, 15.0, 50.0, 10.0));
}

#[test]
fn a_page_scrolls_to_its_end_and_no_further() {
    let entries = (0..40).map(|at| entry(NOW - at, "one two three")).collect();
    let model = with_history(entries);
    let page = shown_at(&model, 600.0, 1.0e9);
    let area = &page.scrolls[0];
    assert!(area.content > area.rect.h);
    assert_eq!(area.offset, area.content - area.rect.h);

    let short = shown_at(&with_history(vec![entry(NOW, "one")]), 600.0, 500.0);
    assert_eq!(short.scrolls[0].offset, 0.0);
}

#[test]
fn a_row_scrolled_under_the_title_cannot_be_pressed_there() {
    let entries = (0..40).map(|at| entry(NOW - at, "one two three")).collect();
    let model = with_history(entries);
    let page = shown_at(&model, 600.0, 400.0);
    let top = page.scrolls[0].rect.y;
    let hidden = page
        .items
        .iter()
        .find(|item| item.act.is_some() && item.clip.y == top && item.rect.bottom() < top - 4.0)
        .expect("a row above the part that scrolls");
    let (x, y) = (hidden.rect.x + 300.0, hidden.rect.bottom() - 2.0);
    assert!(page.hit(x, y).is_none_or(|hit| hit.id != hidden.id));
}

#[test]
fn a_sheet_keeps_the_pointer_and_the_keyboard() {
    let mut model = with_history(vec![entry(NOW, "Ask Dana about it")]);
    let id = model.entries[0].id.clone();
    assert_eq!(model.update(Msg::Fix(id)), [Effect::Focus(HEARD_FIELD)]);
    let page = shown_at(&model, 700.0, 0.0);
    let nav = page.item("page.Settings").unwrap().rect;
    assert!(page.hit(nav.x + 5.0, nav.y + 5.0).is_none());
    // The wheel turns over the page behind it, and then over the sheet.
    let behind = page.scrolls.iter().find(|it| it.id == PAGE_SCROLL).unwrap();
    let (x, y) = (behind.rect.x + 5.0, behind.rect.y + 5.0);
    assert_eq!(page.scroll_at(x, y), None);
    let sheet = page.items.iter().find(|it| it.modal).unwrap().rect;
    let over = page.scroll_at(sheet.x + 5.0, sheet.y + 5.0).unwrap();
    assert_ne!(over.id, PAGE_SCROLL);

    // Remember is disabled until both words are there.
    let mut order = Vec::new();
    let mut at: Option<String> = None;
    for _ in 0..4 {
        at = page
            .next_focus(at.as_deref(), false)
            .map(|it| it.id.clone());
        order.push(at.clone().unwrap());
    }
    assert_eq!(order, [HEARD_FIELD, MEANT_FIELD, "cancel", HEARD_FIELD]);
    assert_eq!(
        page.next_focus(Some(HEARD_FIELD), true).unwrap().id,
        "cancel"
    );
}

#[test]
fn every_setting_for_windows_has_a_control_with_its_id() {
    let mut model = Model::new(host(&ready()));
    let mut found = Vec::new();
    for tab in [SettingsTab::General, SettingsTab::Privacy] {
        model.update(Msg::Tab(tab));
        let page = shown(&model);
        for desc in setting_descriptors() {
            if !control(&page, desc.id).is_empty() {
                found.push(desc.id);
            }
        }
    }
    let wanted: Vec<_> = setting_descriptors()
        .iter()
        .filter(|desc| desc.platforms.contains(&SettingPlatform::Windows))
        .map(|desc| desc.id)
        .filter(|id| !settings::ON_OTHER_PAGES.contains(id))
        .collect();
    found.sort_unstable();
    let mut sorted = wanted.clone();
    sorted.sort_unstable();
    assert_eq!(found, sorted);
}

#[test]
fn a_setting_that_is_added_shows_up_with_its_own_words() {
    let model = Model::new(host(&ready()));
    let mut added = setting_descriptors()
        .iter()
        .find(|desc| desc.id == "smart_formatting")
        .unwrap()
        .clone();
    added.label = "Made for this test";
    let groups = Node::column(settings::groups(&model, &[added])).fill();
    let page = lay_out(groups, 800.0, 600.0, &HashMap::new(), &mut Letters(7.0));
    assert!(all_words(&page).contains("Made for this test"));
    assert_eq!(control(&page, "smart_formatting").len(), 1);
}

#[test]
fn a_switch_asks_for_the_other_value_and_rests_during_a_dictation() {
    let mut model = Model::new(host(&ready()));
    model.update(Msg::Go(Page::Settings));
    let on = model.host.settings.app_styles.enabled;
    let asked = press(&mut model, "app_styles.enabled");
    assert_eq!(
        asked,
        [Effect::Ask(WindowCommand::Set(SettingChange {
            id: "app_styles.enabled",
            value: SettingValue::Bool(!on)
        }))]
    );

    model.update(Msg::Host(Box::new(host(&dictating()))));
    let page = shown(&model);
    for desc in setting_descriptors() {
        for item in control(&page, desc.id) {
            // Windows keeps this one, so a dictation has no part in it.
            assert_eq!(item.enabled, desc.id == "launch_at_login", "{}", desc.id);
        }
    }
}

fn dictating() -> TrayStatusContext {
    TrayStatusContext {
        engine_status: Some(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        session_in_progress: true,
        ..ready()
    }
}

#[test]
fn dictations_are_under_the_day_they_were_made() {
    let model = with_history(vec![
        entry(NOW + 5, "now"),
        entry(NOW - 5, "last night"),
        entry(NOW - 9, "the evening"),
        entry(NOW - 3 * DAY, "before"),
    ]);
    let words = all_words(&shown(&model));
    let at = |what: &str| words.find(what).unwrap_or_else(|| panic!("no {what}"));
    assert!(at("Today") < at("now"));
    assert!(at("now") < at("Yesterday") && at("Yesterday") < at("last night"));
    assert!(at("the evening") < at("day 997") && at("day 997") < at("before"));
    assert_eq!(
        words.matches("Yesterday\n").count(),
        2,
        "drawn and read out"
    );
}

#[test]
fn words_from_a_password_field_wait_until_they_are_asked_for() {
    let mut secret = entry(NOW, "hunter two");
    secret.sensitive = true;
    let id = secret.id.clone();
    let mut model = with_history(vec![secret]);
    let words = all_words(&shown(&model));
    assert!(words.contains(HISTORY_HIDDEN));
    assert!(!words.contains("hunter"), "{words}");

    press(&mut model, &format!("entry.{}", id.as_str()));
    model.update(Msg::Raw);
    let page = shown(&model);
    let read_out = page.items.iter().filter_map(|item| item.says.as_ref());
    for says in read_out {
        assert!(!format!("{says:?}").contains("hunter"), "{says:?}");
    }
    let effects = press(&mut model, &format!("copy.{}", id.as_str()));
    let [Effect::Copy { words, secret, .. }] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert_eq!((words.as_str(), *secret), ("hunter two", true));
}

#[test]
fn a_copy_says_so_for_a_moment_and_waits_for_a_dictation() {
    let mut model = with_history(vec![entry(NOW, "Water the plants")]);
    let id = model.entries[0].id.clone();
    let copy = Msg::Copy(id.clone());
    assert!(matches!(
        model.update(copy.clone()).as_slice(),
        [Effect::Copy { secret: false, .. }]
    ));
    let after = model.update(Msg::Copied(id));
    assert!(all_words(&shown(&model)).contains(COPIED));
    let [Effect::After(_, msg)] = after.as_slice() else {
        panic!("{after:?}");
    };
    model.update(msg.clone());
    assert!(!all_words(&shown(&model)).contains(COPIED));

    model.update(Msg::Host(Box::new(host(&dictating()))));
    assert_eq!(model.update(copy), []);
}

#[test]
fn only_the_answer_to_the_last_search_counts() {
    let mut model = with_history(vec![entry(NOW, "first")]);
    let asked = model.update(Msg::Typed(SEARCH_FIELD, "tea".to_owned()));
    assert!(asked.contains(&Effect::LoadHistory {
        search: "tea".to_owned(),
        limit: HISTORY_STEP + 1
    }));
    let answer = |search: &str, words: &str| Msg::History {
        search: search.to_owned(),
        entries: Some(vec![entry(NOW, words)]),
    };
    model.update(answer("tea", "tea at four"));
    model.update(answer("te", "tents"));
    assert_eq!(model.entries[0].final_text, "tea at four");
}

#[test]
fn older_dictations_are_offered_only_when_there_are_some() {
    let many = |count: u32| {
        (0..u64::from(count))
            .map(|at| entry(NOW - at, "one"))
            .collect()
    };
    assert!(!with_history(many(HISTORY_STEP)).older);

    let mut model = with_history(many(HISTORY_STEP + 1));
    assert_eq!(model.entries.len(), HISTORY_STEP as usize);
    let effects = press(&mut model, "older");
    assert_eq!(
        effects,
        [Effect::LoadHistory {
            search: String::new(),
            limit: 2 * HISTORY_STEP + 1
        }]
    );
}

#[test]
fn a_correction_replaces_one_word_and_stays_open_until_it_worked() {
    let mut model = with_history(vec![entry(NOW, "Ask Dana, then tell Dana")]);
    let id = model.entries[0].id.clone();
    model.update(Msg::Fix(id.clone()));
    model.update(Msg::Typed(HEARD_FIELD, "Donna".to_owned()));
    model.update(Msg::Typed(MEANT_FIELD, "Dayna".to_owned()));
    assert_eq!(model.update(Msg::Remember), []);
    assert!(all_words(&shown(&model)).contains(HISTORY_FIX_NOT_FOUND));

    model.update(Msg::Typed(HEARD_FIELD, " Dana ".to_owned()));
    let effects = press(&mut model, "remember");
    assert_eq!(
        effects,
        [Effect::Learn {
            id,
            edited: "Ask Dayna, then tell Dana".to_owned()
        }]
    );
    model.update(Msg::Learned(Err("The disk is full.".to_owned())));
    assert!(all_words(&shown(&model)).contains("The disk is full."));
    press(&mut model, "remember");
    model.update(Msg::Learned(Ok(())));
    assert!(model.sheet.is_none());
}

// Failure mode: a person whose shortcut is pressed twice is told to let go of it.
#[test]
fn an_empty_history_says_how_this_shortcut_ends_a_dictation() {
    for (activation, how) in [
        (Activation::Hold, "Hold Right Ctrl to dictate, then let go."),
        (
            Activation::HoldAndDoubleTap,
            "Hold Right Ctrl to dictate, then let go.",
        ),
        (
            Activation::Toggle,
            "Press Right Ctrl to dictate, then press it again.",
        ),
    ] {
        let settings = Settings {
            activation,
            ..Settings::default()
        };
        let mut model = with_history(Vec::new());
        model.host = HostState::new(&ready(), "Right Ctrl", &settings, false, UpdateState::Idle);
        assert!(all_words(&shown(&model)).contains(how));
    }
}

#[test]
fn the_sidebar_and_the_notice_say_what_keeps_dictation_from_working() {
    assert_eq!(host(&ready()).tone, Tone::Ready);
    assert_eq!(host(&ready()).notice, None);
    assert_eq!(host(&dictating()).tone, Tone::Listening);

    let missing = host(&TrayStatusContext {
        engine_status: Some(EngineStatus::NoModel),
        models: ModelStates {
            speech: ModelState::Missing(None),
            ..ModelStates::default()
        },
        ..ready()
    });
    assert_eq!(missing.tone, Tone::Trouble);
    let mut model = Model::new(missing);
    assert_eq!(
        press(&mut model, "notice"),
        [Effect::Ask(WindowCommand::Download(ModelRole::Speech))]
    );

    let paused = host(&TrayStatusContext {
        paused: true,
        hotkey_armed: false,
        ..ready()
    });
    assert_eq!((paused.tone, paused.hint), (Tone::Quiet, None));
    assert_eq!(
        paused.notice.and_then(|it| it.action).map(|it| it.1),
        Some(WindowCommand::Run(TrayCommand::Resume))
    );

    let broken = host(&TrayStatusContext {
        startup_error: Some("The data folder cannot be written.".to_owned()),
        ..ready()
    });
    assert_eq!(broken.tone, Tone::Trouble);
    assert_eq!(
        broken.notice,
        Some(Notice::new("The data folder cannot be written."))
    );
}

fn word(term: &str, heard: &[&str]) -> VocabEntry {
    VocabEntry {
        id: VocabId::new(format!("id-{term}")),
        term: term.to_owned(),
        heard_as: heard.iter().map(|it| (*it).to_owned()).collect(),
        source: VocabSource::Learned,
        enabled: true,
        hits: 3,
        in_names: Vec::new(),
    }
}

fn ollama() -> ProviderConfig {
    find_provider_preset("ollama")
        .unwrap()
        .to_config(None, None)
}

/// Words, a mode of the person's own, a service, an app with a style, and the two models.
fn furnished() -> Model {
    let mut ready = host(&ready());
    ready.settings.modes.push(Mode {
        id: ModeId::new("mine"),
        name: "Mine".to_owned(),
        kind: ModeKind::Custom {
            instructions: "Keep it brief.".to_owned(),
        },
        polish: PolishBackend::Llm(ProviderId::new("ollama")),
    });
    ready.settings.providers.push(ollama());
    let mut rules = ready.settings.app_styles.rules();
    rules.push(StyleRule {
        id: "app-notepad.exe".to_owned(),
        name: "Notepad".to_owned(),
        style: Style::Casual,
        enabled: true,
        apps: vec!["notepad.exe".to_owned()],
        sites: Vec::new(),
        built_in: false,
    });
    ready.settings.app_styles = AppStyles::with_rules(true, &rules);
    let mut model = Model::new(ready);
    model.update(Msg::Words(Some(vec![
        word("NoteSector", &["note sector", "note secret"]),
        word("Dayna", &["Dana"]),
    ])));
    let here = model.catalog.iter().filter(|it| it.recommended);
    let here = Some(here.map(installed).collect());
    model.update(Msg::Lists(MenuLists::default(), here));
    model
}

fn on(page: Page) -> Model {
    let mut model = furnished();
    model.update(Msg::Go(page));
    model
}

fn typed(model: &mut Model, field: &'static str, words: &str) {
    model.update(Msg::Typed(field, words.to_owned()));
}

fn can_press(model: &Model, id: &str) -> bool {
    let page = shown(model);
    let item = page.item(id).unwrap_or_else(|| panic!("no {id}"));
    item.enabled
}

#[test]
fn a_mode_is_chosen_by_its_row_and_not_by_the_buttons_in_it() {
    let mut model = on(Page::Modes);
    let chosen = press(&mut model, "mode.casual");
    assert_eq!(
        chosen,
        [Effect::Ask(WindowCommand::Set(SettingChange::mode(
            ModeId::new("casual")
        )))]
    );
    press(&mut model, "edit-mode.casual");
    assert!(model.sheet.is_some());

    // The row lights up with its button, and Tab reaches a button that is not shown.
    let model = on(Page::Modes);
    let page = shown(&model);
    let button = page.item("try.casual").unwrap();
    assert!(button.shy);
    let (x, y) = (button.rect.x + 2.0, button.rect.y + 2.0);
    let lit: Vec<&str> = page.under(x, y).map(|item| item.id.as_str()).collect();
    assert_eq!(lit, ["mode.casual", "try.casual"]);
    let next = page.next_focus(Some("mode.casual"), false).unwrap();
    assert_eq!(next.id, "try.casual");
}

#[test]
fn a_new_mode_needs_a_name_and_instructions_and_closes_once_it_is_saved() {
    let mut model = on(Page::Modes);
    press(&mut model, "new-mode");
    assert!(!can_press(&model, "save"));
    typed(&mut model, NAME_FIELD, " Notes ");
    typed(&mut model, INSTRUCTIONS_FIELD, "  ");
    assert!(!can_press(&model, "save"));
    typed(&mut model, INSTRUCTIONS_FIELD, "List the owners.");
    let effects = press(&mut model, "save");
    let [Effect::Edit(Edit::SaveMode(mode))] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert_eq!((mode.id.as_str(), mode.name.as_str()), ("", "Notes"));
    assert!(!can_press(&model, "save"), "it is on its way");

    model.update(Msg::Edited(Err("The disk is full.".to_owned())));
    assert!(all_words(&shown(&model)).contains("The disk is full."));
    press(&mut model, "save");
    let after = model.update(Msg::Edited(Ok(())));
    assert!(model.sheet.is_none());
    assert!(after.contains(&Effect::Ask(WindowCommand::Refresh)));
}

#[test]
fn deleting_asks_first_and_cancel_goes_back_to_what_was_typed() {
    let mut model = on(Page::Modes);
    press(&mut model, "edit-mode.mine");
    typed(&mut model, NAME_FIELD, "Ours");
    assert_eq!(press(&mut model, "delete"), []);
    assert!(all_words(&shown(&model)).contains("Delete Mine?"));
    press(&mut model, "cancel");
    assert!(can_press(&model, "save"));
    let page = shown(&model);
    let field = |item: &&Item| matches!(&item.content, Content::Field(it) if it.value == "Ours");
    assert!(page.items.iter().any(|item| field(&item)));

    press(&mut model, "delete");
    assert_eq!(
        press(&mut model, "confirm"),
        [Effect::Edit(Edit::DeleteMode(ModeId::new("mine")))]
    );
    // A built-in mode has nothing to delete or to name.
    let mut model = on(Page::Modes);
    press(&mut model, "edit-mode.prompt");
    let page = shown(&model);
    assert!(page.item("delete").is_none() && page.item(NAME_FIELD).is_none());
}

#[test]
fn a_try_shows_only_the_answer_to_the_words_that_are_there() {
    let mut model = on(Page::Modes);
    press(&mut model, "try.mine");
    assert!(all_words(&shown(&model)).contains("sends the sample text to Ollama"));
    let tried = |words: &str| Tried {
        words: words.to_owned(),
        rules_only: false,
    };
    let answer = |number, words| Msg::Mode(ModeMsg::Tried(number, Ok(tried(words))));
    let effects = press(&mut model, "try");
    let [Effect::Try { number: first, .. }] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert!(!can_press(&model, "try"));
    typed(&mut model, TRY_FIELD, "Another sentence");
    model.update(answer(*first, "An older answer"));
    assert!(!all_words(&shown(&model)).contains("An older answer"));
    let effects = press(&mut model, "try");
    let [Effect::Try { number, words, .. }] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert_eq!(words, "Another sentence");
    model.update(answer(*number, "The answer"));
    assert!(all_words(&shown(&model)).contains("The answer"));
}

#[test]
fn an_app_gets_a_style_and_loses_it_again() {
    let mut model = on(Page::Modes);
    let app = |id: &str, name: &str| AppContext {
        bundle_id: Some(id.to_owned()),
        app_name: name.to_owned(),
        window_title: None,
        is_secure_field: false,
        secret: None,
        page: None,
    };
    model.update(Msg::Apps(vec![
        app("NOTEPAD.exe", "Notepad"),
        app("paint.exe", "Paint"),
    ]));
    let page = shown(&model);
    let lines = |id: &str| match &page.item(id).unwrap().act {
        Some(Act::Menu(lines)) => lines.clone(),
        other => panic!("{other:?}"),
    };
    let apps: Vec<_> = lines("add-app")
        .into_iter()
        .map(|line| line.label)
        .collect();
    assert_eq!(apps, ["Paint"], "one that has a style is not offered");
    let styles = lines("style.app-notepad.exe");
    let chosen: Vec<_> = styles.iter().filter(|it| it.chosen).collect();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].label, "Casual");
    let effects = press(&mut model, "remove-app.app-notepad.exe");
    let removed = Edit::RemoveApp("app-notepad.exe".to_owned());
    assert_eq!(effects, [Effect::Edit(removed)]);

    // An edit from the page has no part in a sheet that is opened meanwhile.
    press(&mut model, "new-mode");
    model.update(Msg::Edited(Ok(())));
    assert!(model.sheet.is_some());

    model.host.settings.app_styles.enabled = false;
    model.update(Msg::CloseSheet);
    assert!(shown(&model).item("add-app").is_none());
}

#[test]
fn a_word_keeps_its_id_and_each_line_is_one_way_it_is_heard() {
    let mut model = on(Page::Vocabulary);
    press(&mut model, "word.id-NoteSector");
    typed(
        &mut model,
        HEARD_AS_FIELD,
        "note sector\n\n  note secter \nnote sector",
    );
    let effects = press(&mut model, "save");
    let [Effect::Edit(Edit::SaveWord(saved))] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert_eq!(saved.heard_as, ["note sector", "note secter"]);
    assert_eq!((saved.id.as_str(), saved.hits), ("id-NoteSector", 3));

    let mut model = on(Page::Vocabulary);
    let asked = model.update(Msg::Word(WordMsg::Add));
    assert_eq!(asked, [Effect::Focus(SPELLING_FIELD)]);
    typed(&mut model, HEARD_AS_FIELD, "on set");
    assert!(!can_press(&model, "save"), "it has no spelling");

    let mut model = on(Page::Vocabulary);
    press(&mut model, "delete-word.id-Dayna");
    assert!(all_words(&shown(&model)).contains("stop replacing “Dana” with Dayna"));
}

#[test]
fn a_word_is_found_by_its_spelling_or_by_how_it_is_heard() {
    let mut model = on(Page::Vocabulary);
    for (search, found) in [("SECTOR", "NoteSector"), ("dana", "Dayna")] {
        typed(&mut model, WORD_SEARCH_FIELD, search);
        let page = shown(&model);
        let rows: Vec<&str> = page
            .items
            .iter()
            .filter(|item| item.id.starts_with("word."))
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(rows, [format!("word.id-{found}")]);
    }
}

/// `spec`, downloaded.
fn installed(spec: &ModelSpec) -> InstalledModel {
    InstalledModel {
        spec: spec.clone(),
        path: format!("{}.gguf", spec.id).into(),
        size_bytes: spec.size_bytes,
        sha256: None,
        installed_at: 0,
    }
}

/// The places of the speech models in the catalog that are not the recommended one, by id.
fn other_speech_model(model: &Model) -> (ModelRole, String) {
    let at = model
        .catalog
        .iter()
        .position(|it| it.kind == ModelKind::Speech && !it.recommended)
        .unwrap();
    (
        ModelRole::Other(at as u8),
        model.catalog[at].id.as_str().to_owned(),
    )
}

#[test]
fn a_model_is_downloaded_followed_cancelled_and_used() {
    let mut model = on(Page::Models);
    let (role, id) = other_speech_model(&model);
    let download = format!("download.{id}");
    assert_eq!(
        press(&mut model, &download),
        [Effect::Ask(WindowCommand::Download(role))]
    );
    let told = |model: &mut Model, state| {
        let mut host = model.host.clone();
        host.models.others = vec![(3, ModelState::Queued)];
        let ModelRole::Other(at) = role else {
            unreachable!()
        };
        host.models.others.push((at, state));
        model.update(Msg::Host(Box::new(host)))
    };
    told(&mut model, ModelState::Downloading(Some(38)));
    let page = shown(&model);
    assert!(all_words(&page).contains("38%"));
    let bar = |item: &&Item| item.paper == Paper::Progress(Some(38));
    assert_eq!(page.items.iter().filter(bar).count(), 1);
    assert_eq!(
        press(&mut model, &format!("cancel.{id}")),
        [Effect::Ask(WindowCommand::CancelDownload(role))]
    );
    told(&mut model, ModelState::Missing(Some(Problem::Damaged)));
    assert!(all_words(&shown(&model)).contains("Download failed"));

    told(&mut model, ModelState::Checking);
    assert_eq!(
        told(&mut model, ModelState::Installed),
        [Effect::LoadLists],
        "it is one more to choose from"
    );
    model.update(Msg::Lists(
        MenuLists::default(),
        Some(model.catalog.iter().map(installed).collect()),
    ));
    let effects = press(&mut model, &format!("use.{id}"));
    assert_eq!(
        effects,
        [Effect::Ask(WindowCommand::Set(SettingChange {
            id: "speech_model",
            value: SettingValue::ListItem(Some(id.clone())),
        }))]
    );
    press(&mut model, &format!("delete-model.{id}"));
    assert_eq!(
        press(&mut model, "confirm"),
        [Effect::Edit(Edit::DeleteModel(
            ModelId::new(id),
            ModelKind::Speech
        ))]
    );
}

/// A mode that the user wrote waits for a model that follows its instructions.
#[test]
fn a_model_made_for_dictation_leaves_the_users_own_mode_waiting() {
    let mut model = on(Page::Modes);
    let mode = model.host.settings.modes.last_mut().unwrap();
    assert!(matches!(mode.kind, ModeKind::Custom { .. }));
    mode.polish = PolishBackend::Llm(ProviderId::local());
    let mark = format!("needs-model.{}", mode.id);
    let of = |model: &Model, name: &str| {
        let spec = model.catalog.iter().find(|it| it.name.contains(name));
        installed(spec.unwrap())
    };
    let says = |model: &mut Model, page, here: Vec<InstalledModel>| {
        model.update(Msg::Lists(MenuLists::default(), Some(here)));
        model.update(Msg::Go(page));
        let page = shown(model);
        (page.item(&mark).is_some(), all_words(&page))
    };
    let edits = of(&model, "OpenWhispr");
    let follows = of(&model, "Qwen3.5 4B");

    let (waits, alone) = says(&mut model, Page::Modes, vec![edits.clone()]);
    assert!(waits);
    let (waits, none) = says(&mut model, Page::Modes, vec![]);
    assert!(waits);
    assert_ne!(alone, none);
    let both = vec![edits.clone(), follows.clone()];
    assert!(!says(&mut model, Page::Modes, both.clone()).0);

    let in_use =
        |words: &str, it: &InstalledModel| words.contains(&format!("{}, In use", it.spec.name));
    let (_, words) = says(&mut model, Page::Models, vec![edits.clone()]);
    assert!(in_use(&words, &edits));
    assert!(words.contains("Modes you write yourself need another model"));
    let (_, words) = says(&mut model, Page::Models, both);
    assert!(in_use(&words, &follows) && !in_use(&words, &edits));
}

#[test]
fn a_license_that_asks_something_is_shown_before_the_download() {
    let mut model = on(Page::Models);
    let at = model
        .catalog
        .iter()
        .position(|it| it.license == "AGPL-3.0")
        .unwrap();
    let role = ModelRole::Other(at as u8);
    let download = format!("download.{}", model.catalog[at].id);
    assert_eq!(press(&mut model, &download), []);
    assert!(all_words(&shown(&model)).contains("AGPL-3.0"));
    press(&mut model, "cancel");
    assert_eq!(model.sheet, None);
    press(&mut model, &download);
    assert_eq!(
        press(&mut model, "license"),
        [Effect::Browse("https://www.gnu.org/licenses/agpl-3.0.html")]
    );
    assert_eq!(
        press(&mut model, "get-licensed"),
        [Effect::Ask(WindowCommand::Download(role))]
    );
    assert_eq!(model.sheet, None);
}

#[test]
fn without_a_speech_model_the_recommended_one_is_the_main_button() {
    let mut model = on(Page::Models);
    model.host = host(&TrayStatusContext {
        engine_status: Some(EngineStatus::NoModel),
        models: ModelStates {
            speech: ModelState::Missing(None),
            rewrite: ModelState::Missing(None),
            ..ModelStates::default()
        },
        ..ready()
    });
    model.update(Msg::Lists(MenuLists::default(), Some(Vec::new())));
    let page = shown(&model);
    let main: Vec<&Item> = page
        .items
        .iter()
        .filter(|item| item.paper == Paper::Main)
        .collect();
    assert_eq!(main.len(), 1);
    assert_eq!(
        main[0].act,
        Some(Act::Do(Msg::Ask(WindowCommand::Download(
            ModelRole::Speech
        ))))
    );
    assert!(page.item("notice").is_none(), "the row says it");
    assert!(all_words(&page).contains("cannot dictate yet"));
}

#[test]
fn a_service_needs_its_key_and_the_key_is_shown_to_nobody() {
    let mut model = on(Page::Models);
    let open = |id: &str| Msg::Service(ServiceMsg::Open(id.to_owned()));
    assert_eq!(model.update(open("openai")), [Effect::Focus(KEY_FIELD)]);
    assert_eq!(press(&mut model, "save"), []);
    assert!(all_words(&shown(&model)).contains("Enter an API key"));
    typed(&mut model, KEY_FIELD, " sample-key ");
    assert!(!all_words(&shown(&model)).contains("sample-key"));
    typed(&mut model, MODEL_FIELD, "");
    press(&mut model, "save");
    assert!(all_words(&shown(&model)).contains("Enter a model name"));
    typed(&mut model, MODEL_FIELD, "small");
    let effects = press(&mut model, "save");
    let [Effect::Edit(Edit::SaveService { config, key })] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert_eq!(key, &Secret("sample-key".to_owned()));
    assert!(!format!("{effects:?}{:?}", model.sheet).contains("sample-key"));
    let ProviderKind::OpenAiCompatible { model, key, .. } = &config.kind else {
        panic!("{config:?}");
    };
    assert_eq!(model, "small");
    assert_eq!(key.as_ref().unwrap().as_str(), "provider.openai");
}

#[test]
fn a_connected_service_is_tested_changed_and_disconnected() {
    let mut model = on(Page::Models);
    assert!(all_words(&shown(&model)).contains("Rewrites Mine."));
    press(&mut model, "service.ollama");
    assert!(!can_press(&model, "save"), "nothing is changed");
    let effects = press(&mut model, "test");
    let [Effect::Test { number, .. }] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    let verdict = |detail: &str| Verdict {
        works: false,
        name: "Unreachable",
        detail: detail.to_owned(),
    };
    let tested = |number, detail| Msg::Service(ServiceMsg::Tested(number, verdict(detail)));
    model.update(tested(*number, "Nothing answers."));
    assert!(all_words(&shown(&model)).contains("Nothing answers."));

    typed(&mut model, URL_FIELD, "localhost");
    assert!(!all_words(&shown(&model)).contains("Nothing answers."));
    assert!(!can_press(&model, "test"), "it would test what is saved");
    model.update(Msg::Service(ServiceMsg::Save));
    assert!(all_words(&shown(&model)).contains("valid base URL"));

    // The answer comes while Onset asks whether to disconnect.
    model.update(Msg::CloseSheet);
    press(&mut model, "service.ollama");
    let effects = press(&mut model, "test");
    let [Effect::Test { number, .. }] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    press(&mut model, "disconnect");
    model.update(tested(*number, "Too slow."));
    press(&mut model, "cancel");
    assert!(all_words(&shown(&model)).contains("Too slow."));

    press(&mut model, "disconnect");
    assert_eq!(
        press(&mut model, "confirm"),
        [Effect::Edit(Edit::Disconnect(ProviderId::new("ollama")))]
    );
}

#[test]
fn nothing_of_the_engine_s_changes_during_a_dictation() {
    for page in [Page::Modes, Page::Vocabulary, Page::Models] {
        let mut model = on(page);
        let settings = model.host.settings.clone();
        model.host = HostState {
            settings,
            ..host(&dictating())
        };
        let shown = shown(&model);
        for item in shown.items.iter().filter(|item| item.act.is_some()) {
            let goes_somewhere = item.id.starts_with("page.") || item.id.contains("-field");
            assert_eq!(item.enabled, goes_somewhere, "{}", item.id);
        }
    }
}

/// Shows every page and most sheets, one after the other.
fn every_page(mut model: Model, mut look: impl FnMut(&Model)) {
    model.update(Msg::History {
        search: String::new(),
        entries: Some(vec![entry(NOW, "one"), entry(NOW - DAY, "two")]),
    });
    look(&model);
    model.update(Msg::Fix(model.entries[0].id.clone()));
    look(&model);
    model.update(Msg::CloseSheet);
    for tab in SettingsTab::ALL {
        model.update(Msg::Tab(tab));
        look(&model);
    }
    for (page, sheets) in [
        (
            Page::Modes,
            &["new-mode", "edit-mode.mine", "edit-mode.prompt", "try.mine"][..],
        ),
        (
            Page::Vocabulary,
            &["add-word", "word.id-Dayna", "delete-word.id-Dayna"],
        ),
        (Page::Models, &["service.ollama"]),
    ] {
        model.update(Msg::Go(page));
        look(&model);
        for id in sheets {
            press(&mut model, id);
            look(&model);
            model.update(Msg::CloseSheet);
        }
    }
}

#[test]
fn every_part_that_does_something_has_an_id_and_a_name() {
    every_page(furnished(), |model| {
        let page = shown(model);
        let mut ids = Vec::new();
        for item in page.items.iter().filter(|item| item.act.is_some()) {
            assert!(!item.id.is_empty(), "{:?}", item.paper);
            assert!(
                item.says.as_ref().is_some_and(|says| !says.name.is_empty()),
                "{} has no name",
                item.id
            );
            ids.push(&item.id);
        }
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "two parts have one id");
        let main = page.reachable().filter(|item| item.paper == Paper::Main);
        assert!(main.count() <= 1, "more than one main button");
    });
}

#[test]
fn nothing_sticks_out_and_no_button_is_cut_in_the_smallest_window() {
    // The letters of Segoe UI at 100% and at 150%.
    for letter in [6.5, 9.75] {
        let long = "word".repeat(40);
        let mut model = furnished();
        let settings = &mut model.host.settings;
        settings.modes.last_mut().unwrap().name = long.clone();
        model.words[0].term = long;
        every_page(model, |model| {
            let (width, height) = (layout::WINDOW_MIN_WIDTH, layout::WINDOW_MIN_HEIGHT);
            let page = lay_out(
                view(model, &Utc),
                width,
                height,
                &HashMap::new(),
                &mut Letters(letter),
            );
            for (at, item) in page.items.iter().enumerate() {
                let inside = &page.items[at + 1..item.end];
                if item.paper == Paper::Card || item.act.is_some() || item.modal {
                    for part in inside {
                        assert!(
                            part.rect.x >= item.rect.x - 0.1
                                && part.rect.right() <= item.rect.right() + 0.1,
                            "{:?} {:?} sticks out of {:?} {:?}",
                            part.content,
                            part.rect,
                            item.id,
                            item.rect
                        );
                    }
                }
                let is_button = matches!(
                    item.paper,
                    Paper::Main | Paper::Other | Paper::Quiet | Paper::Segment { .. }
                );
                if !is_button {
                    continue;
                }
                for part in inside {
                    if let Content::Words { words, .. } = &part.content {
                        let needs = words.chars().count() as f32 * letter;
                        assert!(part.rect.w >= needs, "{words:?} is cut in {:?}", item.id);
                    }
                }
            }
        });
    }
}

#[test]
fn words_are_drawn_in_the_width_they_were_measured_in() {
    #[derive(Default)]
    struct Widths(f32, Vec<(String, f32)>);

    impl Measure for Widths {
        fn words(&mut self, words: &str, role: Type, width: f32, most: Option<u32>) -> (f32, f32) {
            Letters(7.3).words(words, role, width, most)
        }
    }

    impl Canvas for Widths {
        fn scale(&self) -> f32 {
            self.0
        }
        fn fill(&mut self, _: Rect, _: f32, _: Color) {}
        fn edge(&mut self, _: Rect, _: f32, _: f32, _: Color) {}
        fn write(&mut self, rect: Rect, words: &str, _: Type, _: Option<u32>, _: Color) {
            self.1.push((words.to_owned(), rect.w));
        }
        fn icon(&mut self, _: Rect, _: Icon, _: Color) {}
        fn picture(&mut self, _: Rect, _: &Picture, _: f32) {}
        fn clip(&mut self, _: Rect) {}
        fn unclip(&mut self) {}
        fn shrink(&mut self, _: Rect, _: f32) {}
        fn unshrink(&mut self) {}
        fn field(&mut self, _: Rect, _: &str, _: Option<u32>, _: Color) {}
    }

    let model = with_history(vec![entry(NOW, "one two")]);
    for scale in [1.0, 1.25, 1.5, 1.75] {
        let mut drawn = Widths(scale, Vec::new());
        let page = lay_out(
            view(&model, &Utc),
            1040.0,
            700.0,
            &HashMap::new(),
            &mut drawn,
        );
        paint(&page, false, &Still, &mut drawn);
        let (_, width) = drawn
            .1
            .iter()
            .find(|(words, _)| words == HISTORY_RAW)
            .unwrap();
        let needs = HISTORY_RAW.len() as f32 * 7.3;
        assert!(*width >= needs - 0.01, "{width} for {needs} at {scale}");
    }
}

#[test]
fn a_closed_dictation_is_copied_from_its_row_and_an_opened_secret_closes_again() {
    let mut secret = entry(NOW - 1, "hunter two");
    secret.sensitive = true;
    let id = secret.id.as_str().to_owned();
    let mut model = with_history(vec![entry(NOW, "one"), secret]);
    let page = shown(&model);
    let time = page.items.iter().find(|item| item.yields).unwrap();
    let copy = page.item(&format!("copy.{id}")).unwrap();
    assert!(copy.shy);
    assert_eq!(copy.rect.right(), time.rect.right());
    assert!(matches!(
        press(&mut model, &format!("copy.{id}")).as_slice(),
        [Effect::Copy { secret: true, .. }]
    ));
    assert!(!all_words(&shown(&model)).contains("hunter"));

    press(&mut model, &format!("entry.{id}"));
    assert!(all_words(&shown(&model)).contains("hunter"));
    press(&mut model, "page.Settings");
    press(&mut model, "page.History");
    assert!(!all_words(&shown(&model)).contains("hunter"));
}

#[test]
fn write_only_my_voice_says_what_it_needs_and_how_far_that_is() {
    let speaker = |model: &Model| {
        let mut of_catalog = model.catalog.iter();
        of_catalog
            .find(|it| it.kind == ModelKind::Speaker)
            .unwrap()
            .clone()
    };
    let mut model = on(Page::Settings);
    let page = shown(&model);
    assert!(all_words(&page).contains("108 MB"), "the size comes first");
    assert!(page.item("speaker-model").is_none());
    let set = |on| {
        [Effect::Ask(WindowCommand::Set(SettingChange {
            id: "own_voice",
            value: SettingValue::Bool(on),
        }))]
    };
    assert_eq!(press(&mut model, "own_voice"), set(true));

    model.host.settings.own_voice = true;
    model.host.speaker = SpeakerDownload::Runs(ModelState::Downloading(Some(43)));
    let words = all_words(&shown(&model));
    assert!(words.contains("43%") && words.contains("Everybody is written down"));
    assert_eq!(
        press(&mut model, "speaker-model"),
        [Effect::Ask(WindowCommand::CancelSpeaker)]
    );
    for (state, said) in [
        (SpeakerDownload::None, "Download"),
        (SpeakerDownload::Failed("no answer came".to_owned()), "Try"),
    ] {
        model.host.speaker = state.clone();
        let words = all_words(&shown(&model));
        assert!(words.contains(said));
        let failed = matches!(state, SpeakerDownload::Failed(_));
        assert_eq!(words.contains("no answer came"), failed);
        assert_eq!(
            press(&mut model, "speaker-model"),
            [Effect::Ask(WindowCommand::DownloadSpeaker)]
        );
    }

    // It came, and the window reads the folder again.
    let mut host = model.host.clone();
    model.host.speaker = SpeakerDownload::Runs(ModelState::Checking);
    host.speaker = SpeakerDownload::None;
    assert_eq!(model.update(Msg::Host(Box::new(host))), [Effect::LoadLists]);
    let mut here = model.installed.clone().unwrap();
    here.push(installed(&speaker(&model)));
    model.update(Msg::Lists(MenuLists::default(), Some(here.clone())));
    assert!(shown(&model).item("speaker-model").is_none());
    assert_eq!(press(&mut model, "own_voice"), set(false));

    // A recognizer that cannot leave anybody out.
    for it in here
        .iter_mut()
        .filter(|it| it.spec.kind == ModelKind::Speech)
    {
        it.spec.capabilities = Default::default();
    }
    model.update(Msg::Lists(MenuLists::default(), Some(here)));
    let page = shown(&model);
    assert!(all_words(&page).contains("Does not work with"));
    assert!(!page.item("own_voice").unwrap().enabled);
}

#[test]
fn fix_my_slips_offers_the_connected_services_and_is_off_at_first() {
    let mut model = on(Page::Settings);
    let page = shown(&model);
    assert!(all_words(&page).contains("only when you seem to correct yourself"));
    let Some(Act::Menu(lines)) = page.item("fix_slips").unwrap().act.clone() else {
        panic!("no menu");
    };
    let set = |id: Option<&str>| {
        Some(Msg::set(SettingChange {
            id: "fix_slips",
            value: SettingValue::ListItem(id.map(str::to_owned)),
        }))
    };
    let lines: Vec<_> = lines
        .into_iter()
        .map(|it| (it.label, it.chosen, it.msg))
        .collect();
    assert_eq!(
        lines,
        [
            ("Off".to_owned(), true, set(None)),
            ("Ollama".to_owned(), false, set(Some("ollama"))),
        ]
    );

    model.host.settings.providers.clear();
    press(&mut model, "fix_slips");
    assert_eq!(model.page, Page::Models, "where a service is connected");
}
