//! Settings, drawn from the engine's list of settings (`setting_descriptors`): one that is added
//! there shows up here by itself, with its own words and the control its type takes.

use super::frame::notices;
use super::host::WindowCommand;
use super::kit::{Kind, button, group, menu_button, page, segments, setting_row, switch};
use super::model::{Model, Msg, PAGE_SCROLL, SettingsTab};
use super::node::{MenuLine, Node};
use crate::settings_menu::{LAUNCH_AT_LOGIN_ID, SettingChange, setting_choices};
use crate::tray_model::windows_hotkey_label;
use crate::update_model::update_line;
use inflect_core::copy::PAGE_SETTINGS;
use inflect_core::{
    BuildInfo, SettingDescriptor, SettingGroup, SettingKind, SettingPlatform, SettingValue,
    get_setting, setting_descriptors,
};

/// The most letters a choice may have to stand beside the others. Longer ones go into a menu.
const SHORT_CHOICE: usize = 16;

/// Settings that a page of their own changes: a row of Modes and a row of Models.
pub(super) const ON_OTHER_PAGES: [&str; 2] = ["mode", "speech_model"];

const SOURCE_PAGE: &str = "https://github.com/steven-3/onset";
const ISSUES_PAGE: &str = "https://github.com/steven-3/onset/issues";

pub fn view(model: &Model) -> Node {
    let tabs = segments(
        "settings",
        PAGE_SETTINGS,
        SettingsTab::ALL
            .iter()
            .map(|&tab| (tab.name(), Msg::Tab(tab)))
            .collect(),
        SettingsTab::ALL.iter().position(|&tab| tab == model.tab),
    );
    let mut body = notices(model);
    if model.tab == SettingsTab::About {
        body.push(about());
    } else {
        body.extend(groups(model, &setting_descriptors()));
    }
    page(PAGE_SETTINGS, Some(tabs), PAGE_SCROLL, body)
}

/// Where a group of settings is. A new group has to be given a place here to compile.
const fn tab_of(group: SettingGroup) -> SettingsTab {
    match group {
        SettingGroup::Dictation
        | SettingGroup::AppStyles
        | SettingGroup::TextInsertion
        | SettingGroup::StartupAndSound
        | SettingGroup::Updates => SettingsTab::General,
        // Not offered on Windows yet.
        SettingGroup::Helper | SettingGroup::Agenda | SettingGroup::Talk => SettingsTab::General,
        SettingGroup::History | SettingGroup::Memory => SettingsTab::Privacy,
    }
}

/// The groups of the tab that is shown, in the order of the list.
pub(super) fn groups(model: &Model, descriptors: &[SettingDescriptor]) -> Vec<Node> {
    let mut groups: Vec<(SettingGroup, Vec<Node>)> = Vec::new();
    for desc in descriptors {
        if tab_of(desc.group) != model.tab
            || !desc.platforms.contains(&SettingPlatform::Windows)
            || ON_OTHER_PAGES.contains(&desc.id)
        {
            continue;
        }
        let Some(row) = setting(model, desc) else {
            continue;
        };
        match groups.last_mut() {
            Some((group, rows)) if *group == desc.group => rows.push(row),
            _ => {
                let mut rows = Vec::new();
                if desc.group == SettingGroup::Updates {
                    rows.push(version(model));
                }
                rows.push(row);
                groups.push((desc.group, rows));
            }
        }
    }
    groups
        .into_iter()
        .map(|(name, rows)| group(name.label(), rows))
        .collect()
}

/// The row of one setting.
pub fn setting(model: &Model, desc: &SettingDescriptor) -> Option<Node> {
    let value = get_setting(&model.host.settings, desc.id).ok()?;
    let help = desc.help_on(SettingPlatform::Windows);
    Some(setting_row(
        desc.label,
        (!desc.label_is_enough()).then_some(help),
        Some(control(model, desc, value, help)),
    ))
}

fn control(model: &Model, desc: &SettingDescriptor, value: SettingValue, help: &str) -> Node {
    let host = &model.host;
    let set = |value| Msg::set(SettingChange { id: desc.id, value });
    if desc.kind == SettingKind::Switch {
        // Windows keeps this one, not the engine, so it can be changed during a dictation too.
        let windows_has_it = desc.id == LAUNCH_AT_LOGIN_ID;
        let on = if windows_has_it {
            host.start_at_sign_in
        } else {
            value == SettingValue::Bool(true)
        };
        return switch(desc.id, on, desc.label, help, set(SettingValue::Bool(!on)))
            .enabled(host.editable || windows_has_it);
    }
    let choices = setting_choices(desc, &value, &host.settings, &model.lists);
    let chosen = choices.list.iter().position(|(_, choice)| *choice == value);
    let short = matches!(desc.kind, SettingKind::Choice { .. })
        && (2..=4).contains(&choices.list.len())
        && choices
            .list
            .iter()
            .all(|(label, _)| label.chars().count() <= SHORT_CHOICE);
    if short {
        let parts = choices
            .list
            .iter()
            .map(|(label, choice)| (label.as_str(), set(choice.clone())))
            .collect();
        return segments(desc.id, desc.label, parts, chosen).enabled(host.editable);
    }
    let shown = match &value {
        SettingValue::Shortcut(binding) => windows_hotkey_label(binding),
        _ => chosen.map_or_else(String::new, |at| choices.list[at].0.clone()),
    };
    let note = choices.note.map(|note| MenuLine {
        label: note.to_owned(),
        chosen: false,
        msg: None,
    });
    let lines = choices
        .list
        .into_iter()
        .enumerate()
        .map(|(at, (label, choice))| MenuLine {
            label,
            chosen: chosen == Some(at),
            msg: Some(set(choice)),
        });
    let menu = note.into_iter().chain(lines).collect();
    menu_button(desc.id, &shown, desc.label, help, menu).enabled(host.editable)
}

/// The version that runs, what the updater says, and what can be done about it.
fn version(model: &Model) -> Node {
    let (line, action) = update_line(&model.host.update);
    let action = action.map(|(command, label)| {
        button(
            "update",
            Kind::Other,
            None,
            label,
            Msg::Ask(WindowCommand::Run(command)),
        )
        .enabled(!model.host.dictating)
    });
    let label = format!("Version {}", BuildInfo::current().version);
    setting_row(&label, line.as_deref(), action)
}

fn about() -> Node {
    let build = BuildInfo::current();
    let kind = if build.is_dev() {
        "Development".to_owned()
    } else {
        format!("{}, build {}", build.channel, build.build)
    };
    let open = |id: &str, label, msg| Some(button(id, Kind::Other, None, label, msg));
    let log = Msg::Ask(WindowCommand::OpenLogFolder);
    group(
        "Onset",
        vec![
            setting_row(&format!("Version {}", build.version), Some(&kind), None),
            setting_row(
                "Source code",
                Some("Onset is free and open source, under the MIT license."),
                open("source", "View on GitHub", Msg::Browse(SOURCE_PAGE)),
            ),
            setting_row(
                "Report an issue",
                None,
                open("issues", "Open issues", Msg::Browse(ISSUES_PAGE)),
            ),
            setting_row("Log folder", None, open("log", "Open", log)),
        ],
    )
}
