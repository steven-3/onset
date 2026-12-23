//! Modes: how Onset writes, the style of each kind of app, the sheet that edits a mode and the one
//! that tries it on a sentence.

use super::canvas::Type;
use super::edit::Edit;
use super::frame::{SHEET_SCROLL, can_save, notices, problem};
use super::icons::Icon;
use super::kit::{
    self, Kind, button, card, group, icon, labelled, link, menu_button, named_row, page, paragraph,
    row_button, setting_row, sheet_buttons,
};
use super::model::{Confirm, Effect, Model, Msg, PAGE_SCROLL, Page, Sheet};
use super::node::{Act, Field, FieldKind, Len, MenuLine, Node, Paper, Role, Says};
use super::settings;
use crate::settings_menu::SettingChange;
use inflect_core::copy::{
    CANCEL, DELETE, DONE, EDIT, LANGUAGE_MODEL_NEEDED, MODE_BUILT_IN_MODEL, MODE_CREATE,
    MODE_DELETE, MODE_DELETE_ABOUT, MODE_EDIT, MODE_INSTRUCTIONS, MODE_NAME, MODE_NEW,
    MODE_REWRITE_WITH, MODE_TRY, MODE_TRY_FIELD, MODE_TRY_RULES_ONLY, MODE_TRY_SAMPLE, MODE_TRYING,
    MODE_WORD_RULES, PAGE_MODES, SAVE, SERVICE_CONNECT_ONE, STYLE_ADD_APP, STYLE_ADD_APP_ABOUT,
    STYLE_CHOOSE_APP, STYLE_NO_APPS, STYLE_SELECTED_MODE, delete_question,
    language_model_keeps_text, mode_sends_text, mode_summary, mode_try_sends_text, mode_try_title,
    style_examples_on_windows, style_remove_app, style_rule_name,
};
use inflect_core::tokens::{colors, layout, space};
use inflect_core::{
    Mode, ModeId, ModeKind, ModelKind, PolishBackend, ProviderId, Style, StyleRule,
    setting_descriptor,
};

pub const NAME_FIELD: &str = "mode-name";
pub const INSTRUCTIONS_FIELD: &str = "mode-instructions";
pub const TRY_FIELD: &str = "try-words";

/// The setting that turns the styles of the apps on and off.
const APP_STYLES_ID: &str = "app_styles.enabled";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModeMsg {
    New,
    Edit(ModeId),
    Delete(ModeId),
    RewriteWith(PolishBackend),
    Save,
    OpenTry(ModeId),
    Try,
    /// What became of the try with this number.
    Tried(u64, Result<Tried, String>),
}

/// A sentence as a mode wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tried {
    pub words: String,
    /// The mode asks a model, and word rules wrote this.
    pub rules_only: bool,
}

/// The sheet of one mode. A built-in one has no name and no instructions to edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeSheet {
    /// One without an id is new.
    mode: Mode,
}

impl ModeSheet {
    fn is_new(&self) -> bool {
        self.mode.id.as_str().is_empty()
    }

    fn instructions(&self) -> Option<&str> {
        match &self.mode.kind {
            ModeKind::Custom { instructions } => Some(instructions),
            _ => None,
        }
    }

    pub fn typed(&mut self, field: &str, words: String) {
        match (field, &mut self.mode.kind) {
            (NAME_FIELD, _) => self.mode.name = words,
            (_, ModeKind::Custom { instructions }) => *instructions = words,
            _ => {}
        }
    }

    fn is_complete(&self) -> bool {
        let is_empty = |words: &str| words.trim().is_empty();
        self.instructions()
            .is_none_or(|instructions| !is_empty(instructions) && !is_empty(&self.mode.name))
    }
}

/// The sheet that tries a mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrySheet {
    mode: ModeId,
    words: String,
    /// The try whose answer is awaited.
    number: Option<u64>,
    done: Option<Tried>,
}

impl TrySheet {
    pub fn typed(&mut self, words: String) {
        self.words = words;
        self.number = None;
        self.done = None;
    }
}

impl Model {
    fn mode(&self, id: &ModeId) -> Option<&Mode> {
        self.host.settings.modes.iter().find(|mode| &mode.id == id)
    }

    /// The name of the service that `polish` sends words to.
    fn service_name(&self, polish: &PolishBackend) -> Option<String> {
        let PolishBackend::Llm(id) = polish else {
            return None;
        };
        if *id == ProviderId::local() {
            return None;
        }
        let known = self.host.settings.providers.iter().find(|it| it.id == *id);
        Some(known.map_or_else(|| id.as_str().to_owned(), |it| it.name.clone()))
    }

    pub(super) fn on_mode(&mut self, msg: ModeMsg) -> Vec<Effect> {
        match msg {
            ModeMsg::New => {
                self.open_sheet(Sheet::Mode(ModeSheet {
                    mode: Mode {
                        id: ModeId::new(""),
                        name: String::new(),
                        kind: ModeKind::Custom {
                            instructions: String::new(),
                        },
                        polish: PolishBackend::Llm(ProviderId::local()),
                    },
                }));
                return vec![Effect::Focus(NAME_FIELD)];
            }
            ModeMsg::Edit(id) => {
                if let Some(mode) = self.mode(&id).cloned() {
                    let sheet = ModeSheet { mode };
                    let is_custom = sheet.instructions().is_some();
                    self.open_sheet(Sheet::Mode(sheet));
                    if is_custom {
                        return vec![Effect::Focus(NAME_FIELD)];
                    }
                }
            }
            ModeMsg::Delete(id) => {
                if let Some(mode) = self.mode(&id) {
                    let confirm = Confirm {
                        title: delete_question(&mode.name),
                        about: MODE_DELETE_ABOUT.to_owned(),
                        action: MODE_DELETE,
                        edit: Edit::DeleteMode(id),
                        back: self.sheet.take().map(Box::new),
                    };
                    self.open_sheet(Sheet::Confirm(Box::new(confirm)));
                }
            }
            ModeMsg::RewriteWith(polish) => {
                if let Some(Sheet::Mode(sheet)) = &mut self.sheet {
                    sheet.mode.polish = polish;
                }
            }
            ModeMsg::Save => {
                if let Some(Sheet::Mode(sheet)) = &self.sheet
                    && sheet.is_complete()
                {
                    let mut mode = sheet.mode.clone();
                    mode.name = mode.name.trim().to_owned();
                    return self.save(Edit::SaveMode(mode));
                }
            }
            ModeMsg::OpenTry(mode) => {
                self.open_sheet(Sheet::Try(TrySheet {
                    mode,
                    words: MODE_TRY_SAMPLE.to_owned(),
                    number: None,
                    done: None,
                }));
                return vec![Effect::Focus(TRY_FIELD)];
            }
            ModeMsg::Try => {
                let number = self.next_number();
                if let Some(Sheet::Try(sheet)) = &mut self.sheet
                    && !sheet.words.trim().is_empty()
                {
                    sheet.number = Some(number);
                    sheet.done = None;
                    self.problem = None;
                    return vec![Effect::Try {
                        mode: sheet.mode.clone(),
                        words: sheet.words.trim().to_owned(),
                        number,
                    }];
                }
            }
            ModeMsg::Tried(number, answer) => {
                if let Some(Sheet::Try(sheet)) = &mut self.sheet
                    && sheet.number == Some(number)
                {
                    sheet.number = None;
                    match answer {
                        Ok(tried) => sheet.done = Some(tried),
                        Err(why) => self.problem = Some(why),
                    }
                }
            }
        }
        Vec::new()
    }
}

pub fn view(model: &Model) -> Node {
    let new = button(
        "new-mode",
        Kind::Main,
        Some(Icon::Plus),
        MODE_NEW,
        Msg::Mode(ModeMsg::New),
    )
    .enabled(model.host.editable);
    let mut body = notices(model);
    let modes = &model.host.settings.modes;
    body.push(card(modes.iter().map(|mode| row(model, mode)).collect()));
    body.extend(app_styles(model));
    page(PAGE_MODES, [new], PAGE_SCROLL, body)
}

fn needs_model(model: &Model, polish: &PolishBackend) -> bool {
    *polish == PolishBackend::Llm(ProviderId::local()) && !model.has_model(ModelKind::Llm)
}

fn row(model: &Model, mode: &Mode) -> Node {
    let id = mode.id.as_str();
    let chosen = mode.id == model.host.settings.mode;
    let summary = mode_summary(&mode.kind);
    let name = if chosen {
        Type::LabelChosen
    } else {
        Type::Label
    };
    let mut about = vec![kit::text(summary, Type::Help, colors::MUTED, Some(2)).fill()];
    if needs_model(model, &mode.polish) {
        let models = Msg::Go(Page::Models);
        about.push(link(
            format!("needs-model.{id}"),
            LANGUAGE_MODEL_NEEDED,
            models,
        ));
    }
    let open_try = Msg::Mode(ModeMsg::OpenTry(mode.id.clone()));
    let edit = Msg::Mode(ModeMsg::Edit(mode.id.clone()));
    let mut menu = vec![line("Try", open_try.clone()), line(EDIT, edit.clone())];
    if matches!(mode.kind, ModeKind::Custom { .. }) {
        menu.push(line(DELETE, Msg::Mode(ModeMsg::Delete(mode.id.clone()))));
    }
    let mark = if chosen {
        icon(Icon::Check, colors::TEXT)
    } else {
        Node::space(Len::Px(layout::ICON), Len::Px(layout::ICON))
    };
    let controls = vec![
        row_button(
            format!("try.{id}"),
            Icon::Play,
            &mode_try_title(&mode.name),
            open_try,
        ),
        row_button(
            format!("edit-mode.{id}"),
            Icon::Pencil,
            &format!("{EDIT} {}", mode.name),
            edit,
        ),
        mark,
    ];
    named_row(
        vec![kit::text(&mode.name, name, colors::TEXT, Some(1))],
        Node::column(about).gap(space::UNIT),
        controls,
    )
    .id(format!("mode.{id}"))
    .paper(Paper::Row)
    .act(Act::Do(Msg::set(SettingChange::mode(mode.id.clone()))))
    .context(menu)
    .says(Says::new(Role::Choice, &mode.name).help(summary).on(chosen))
    .enabled(model.host.editable)
}

fn line(label: &str, msg: Msg) -> MenuLine {
    MenuLine {
        label: label.to_owned(),
        chosen: false,
        msg: Some(msg),
    }
}

/// The switch of the setting, and under it a style for each kind of app while it is on.
fn app_styles(model: &Model) -> Option<Node> {
    let desc = setting_descriptor(APP_STYLES_ID)?;
    let mut rows = vec![settings::setting(model, &desc)?];
    let styles = &model.host.settings.app_styles;
    if styles.enabled {
        let (built_in, added): (Vec<_>, Vec<_>) =
            styles.rules().into_iter().partition(|rule| rule.built_in);
        // The person's own go before the others, as when Onset looks for one.
        rows.extend(added.iter().map(|rule| style_row(model, rule)));
        rows.extend(built_in.iter().map(|rule| style_row(model, rule)));
        rows.push(add_app(model, &added));
    }
    Some(group(desc.group.label(), rows))
}

fn style_row(model: &Model, rule: &StyleRule) -> Node {
    let set = |style| {
        Msg::Edit(Edit::SetStyle {
            rule: rule.id.clone(),
            style,
        })
    };
    let now = rule.enabled.then_some(rule.style);
    let name = |style: Option<Style>| style.map_or(STYLE_SELECTED_MODE, Style::name);
    let menu = Style::ALL
        .into_iter()
        .map(Some)
        .chain([None])
        .map(|style| MenuLine {
            label: name(style).to_owned(),
            chosen: style == now,
            msg: Some(set(style)),
        })
        .collect();
    let mut controls = vec![menu_button(
        &format!("style.{}", rule.id),
        name(now),
        &style_rule_name(&rule.name),
        "",
        menu,
    )];
    if !rule.built_in {
        controls.insert(
            0,
            row_button(
                format!("remove-app.{}", rule.id),
                Icon::Trash,
                &style_remove_app(&rule.name),
                Msg::Edit(Edit::RemoveApp(rule.id.clone())),
            ),
        );
    }
    let examples = style_examples_on_windows(&rule.id).filter(|_| rule.built_in);
    let control = Node::row(controls).gap(space::SMALL);
    setting_row(&rule.name, examples, Some(control))
        .id(format!("rule.{}", rule.id))
        .paper(Paper::Row)
        .enabled(model.host.editable)
}

fn add_app(model: &Model, added: &[StyleRule]) -> Node {
    let has_style = |id: &str| {
        let mut apps = added.iter().flat_map(|rule| &rule.apps);
        apps.any(|app| app.eq_ignore_ascii_case(id))
    };
    let mut menu: Vec<MenuLine> = model
        .apps
        .iter()
        .filter_map(|app| {
            let id = app.bundle_id.clone().filter(|id| !has_style(id))?;
            let name = app.app_name.clone();
            Some(line(
                &app.app_name,
                Msg::Edit(Edit::AddApp { app: id, name }),
            ))
        })
        .collect();
    if menu.is_empty() {
        menu.push(MenuLine {
            label: STYLE_NO_APPS.to_owned(),
            chosen: false,
            msg: None,
        });
    }
    let choose = menu_button("add-app", STYLE_CHOOSE_APP, STYLE_ADD_APP, "", menu);
    setting_row(STYLE_ADD_APP, Some(STYLE_ADD_APP_ABOUT), Some(choose)).enabled(model.host.editable)
}

pub fn sheet(model: &Model, sheet: &ModeSheet) -> Node {
    let mode = &sheet.mode;
    let mut inside = Vec::new();
    let title = match sheet.instructions() {
        Some(instructions) => {
            inside.push(labelled(Field::new(NAME_FIELD, MODE_NAME, &mode.name)));
            let field = Field::new(INSTRUCTIONS_FIELD, MODE_INSTRUCTIONS, instructions);
            inside.push(labelled(field.kind(FieldKind::Area)));
            if sheet.is_new() { MODE_NEW } else { MODE_EDIT }
        }
        None => {
            let summary = mode_summary(&mode.kind);
            inside.push(
                paragraph(summary, Type::Label, colors::SECONDARY)
                    .fill()
                    .says(Says::new(Role::Words, summary)),
            );
            &mode.name
        }
    };
    inside.push(card(vec![rewrite_with(model, &mode.polish)]));
    inside.extend(problem(model));
    let delete = (sheet.instructions().is_some() && !sheet.is_new()).then(|| {
        let delete = Msg::Mode(ModeMsg::Delete(mode.id.clone()));
        button("delete", Kind::Danger, None, MODE_DELETE, delete).enabled(can_save(model))
    });
    let save = if sheet.is_new() { MODE_CREATE } else { SAVE };
    inside.push(sheet_buttons(
        delete,
        vec![
            button("cancel", Kind::Other, None, CANCEL, Msg::CloseSheet),
            button("save", Kind::Main, None, save, Msg::Mode(ModeMsg::Save))
                .enabled(sheet.is_complete() && can_save(model)),
        ],
    ));
    kit::sheet(title, SHEET_SCROLL, inside)
}

/// What writes the words of a mode, and where they go for it.
fn rewrite_with(model: &Model, polish: &PolishBackend) -> Node {
    let service = model.service_name(polish);
    let local = PolishBackend::Llm(ProviderId::local());
    let now = match (&service, polish) {
        (Some(name), _) => name,
        (None, PolishBackend::Rules) => MODE_WORD_RULES,
        (None, PolishBackend::Llm(_)) => MODE_BUILT_IN_MODEL,
    };
    let note = if needs_model(model, polish) {
        LANGUAGE_MODEL_NEEDED.to_owned()
    } else {
        service
            .as_deref()
            .map_or_else(language_model_keeps_text, mode_sends_text)
    };
    let services = model
        .host
        .settings
        .providers
        .iter()
        .filter(|it| it.id != ProviderId::local())
        .map(|it| (it.name.clone(), PolishBackend::Llm(it.id.clone())));
    let mut menu: Vec<MenuLine> = [
        (MODE_WORD_RULES.to_owned(), PolishBackend::Rules),
        (MODE_BUILT_IN_MODEL.to_owned(), local),
    ]
    .into_iter()
    .chain(services)
    .map(|(label, choice)| MenuLine {
        label,
        chosen: choice == *polish,
        msg: Some(Msg::Mode(ModeMsg::RewriteWith(choice))),
    })
    .collect();
    menu.push(line(
        &format!("{SERVICE_CONNECT_ONE}…"),
        Msg::Go(Page::Models),
    ));
    let control = menu_button("rewrite-with", now, MODE_REWRITE_WITH, &note, menu);
    setting_row(MODE_REWRITE_WITH, Some(&note), Some(control))
}

pub fn try_sheet(model: &Model, sheet: &TrySheet) -> Node {
    let mode = model.mode(&sheet.mode);
    let name = mode.map_or(sheet.mode.as_str(), |mode| &mode.name);
    let mut inside = Vec::new();
    if let Some(service) = mode.and_then(|mode| model.service_name(&mode.polish)) {
        let note = mode_try_sends_text(&service);
        inside.push(
            paragraph(&note, Type::Help, colors::MUTED)
                .fill()
                .says(Says::new(Role::Words, &note)),
        );
    }
    let field = Field::new(TRY_FIELD, MODE_TRY_FIELD, &sheet.words);
    inside.push(labelled(field));
    if let Some(done) = &sheet.done {
        inside.push(card(vec![
            Node::row(vec![
                paragraph(&done.words, Type::Words, colors::TEXT)
                    .fill()
                    .says(Says::new(Role::Words, &done.words)),
            ])
            .pad(space::ROW, space::CARD),
        ]));
        if done.rules_only {
            inside.push(
                paragraph(MODE_TRY_RULES_ONLY, Type::Help, colors::MUTED)
                    .fill()
                    .says(Says::new(Role::Words, MODE_TRY_RULES_ONLY)),
            );
        }
    }
    inside.extend(problem(model));
    let waits = sheet.number.is_some();
    let label = if waits { MODE_TRYING } else { MODE_TRY };
    inside.push(sheet_buttons(
        None,
        vec![
            button("cancel", Kind::Other, None, DONE, Msg::CloseSheet),
            button("try", Kind::Main, None, label, Msg::Mode(ModeMsg::Try))
                .enabled(!waits && !sheet.words.trim().is_empty() && !model.host.dictating),
        ],
    ));
    kit::sheet(&mode_try_title(name), SHEET_SCROLL, inside)
}
