//! The pages, from the model to the places on the window. No screen, no font and no Windows.

use super::canvas::{Measure, Rect, Type};
use super::host::{HostState, Notice, Tone};
use super::model::{
    Effect, HEARD_FIELD, HISTORY_STEP, MEANT_FIELD, Model, Msg, PAGE_SCROLL, Page, SEARCH_FIELD,
    SettingsTab,
};
use super::node::{Act, Content, Item, Layout, Len, Node, Paper, lay_out};
use super::{Clock, settings, view};
use crate::model_setup::{ModelRole, ModelState, ModelStates};
use crate::settings_menu::{MenuSettings, SettingChange};
use crate::tray_model::{TrayCommand, TrayStatusContext};
use crate::update_model::UpdateState;
use inflect_core::copy::{COPIED, HISTORY_FIX_NOT_FOUND, HISTORY_HIDDEN};
use inflect_core::{
    AppContext, EngineStatus, HistoryEntry, HistoryId, HistoryStatus, ModeId, ModelId,
    RecordingTrigger, SettingPlatform, SettingValue, Settings, Timings, setting_descriptors,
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

/// Every letter is 7 wide.
struct Letters;

impl Measure for Letters {
    fn words(&mut self, words: &str, role: Type, width: f32, lines: Option<u32>) -> (f32, f32) {
        let whole = words.chars().count() as f32 * 7.0;
        let needed = (whole / width).ceil().max(1.0);
        let shown = lines.map_or(needed, |most| needed.min(most as f32));
        (whole.min(width), shown * role.line())
    }
}

const DAY: u64 = 24 * 60 * 60 * 1000;
pub(super) const NOW: u64 = 1000 * DAY;

struct Utc;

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

fn ready() -> TrayStatusContext {
    TrayStatusContext {
        engine_available: true,
        logs_available: true,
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

fn host(ctx: &TrayStatusContext) -> HostState {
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
        }),
        audio_ms: 1000,
        timings: Timings::default(),
        status: HistoryStatus::Delivered,
        sensitive: false,
        style: None,
        rewrite: None,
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
    lay_out(view(model, &Utc), 1040.0, height, &offsets, &mut Letters)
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
    let page = lay_out(row, 200.0, 40.0, &HashMap::new(), &mut Letters);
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
    let page = lay_out(groups, 800.0, 600.0, &HashMap::new(), &mut Letters);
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
        [Effect::Set(SettingChange {
            id: "app_styles.enabled",
            value: SettingValue::Bool(!on)
        })]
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
    model.update(Msg::Learned(Ok(())));
    assert!(model.fix.is_none());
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
        [Effect::Run(TrayCommand::DownloadModel(ModelRole::Speech))]
    );

    let paused = host(&TrayStatusContext {
        paused: true,
        hotkey_armed: false,
        ..ready()
    });
    assert_eq!((paused.tone, paused.hint), (Tone::Quiet, None));
    assert_eq!(
        paused.notice.and_then(|it| it.action).map(|it| it.1),
        Some(TrayCommand::Resume)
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

#[test]
fn every_part_that_does_something_has_an_id_and_a_name() {
    let mut model = with_history(vec![entry(NOW, "one"), entry(NOW - DAY, "two")]);
    let mut pages = vec![shown(&model)];
    model.update(Msg::Fix(model.entries[0].id.clone()));
    pages.push(shown(&model));
    model.update(Msg::CloseSheet);
    for tab in SettingsTab::ALL {
        model.update(Msg::Tab(tab));
        pages.push(shown(&model));
    }
    for page in &pages {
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
    }
}
