//! The window around a page: the sidebar, the notice and the sheet.

use super::canvas::Type;
use super::history;
use super::host::Notice;
use super::icons::Icon;
use super::kit::{self, Kind, button, icon, notice, paragraph, sheet_buttons, sized, text, words};
use super::model::{Confirm, Model, Msg, Page, Sheet};
use super::node::{Act, Content, Len, Node, Pad, Paper, Role, Says};
use super::{models, modes, services, settings, vocabulary};
use inflect_core::copy::CANCEL;
use inflect_core::tokens::{colors, layout, space};

/// The part of a sheet that scrolls when the window is too low for it.
pub const SHEET_SCROLL: &str = "sheet";

/// What the pages need to know about the time and the language of the system.
pub trait Clock {
    /// The day a dictation was made, counted in the person's own time zone.
    fn day(&self, epoch_ms: u64) -> i64;
    fn today(&self) -> i64;
    fn time(&self, epoch_ms: u64) -> String;
    fn date(&self, epoch_ms: u64) -> String;
}

/// The whole window.
pub fn view(model: &Model, clock: &dyn Clock) -> Node {
    let page = match model.page {
        Page::History => history::view(model, clock),
        Page::Modes => modes::view(model),
        Page::Vocabulary => vocabulary::view(model),
        Page::Models => models::view(model),
        Page::Settings => settings::view(model),
    };
    let line = Node::space(Len::Px(space::HAIRLINE), Len::Fill).paper(Paper::Divider);
    let window = Node::row(vec![sidebar(model), line, page])
        .fill()
        .height(Len::Fill);
    let mut layers = vec![window];
    if let Some(sheet) = &model.sheet {
        let sheet = match sheet {
            Sheet::Fix(fix) => history::fix_sheet(model, fix),
            Sheet::Word(word) => vocabulary::sheet(model, word),
            Sheet::Mode(mode) => modes::sheet(model, mode),
            Sheet::Try(tried) => modes::try_sheet(model, tried),
            Sheet::Service(service) => services::sheet(model, service),
            Sheet::Confirm(confirm) => confirm_sheet(model, confirm),
            Sheet::License(role, license) => models::license_sheet(model, *role, license),
        };
        let scrim = Node::space(Len::Fill, Len::Fill).paper(Paper::Scrim);
        layers.extend([scrim, sheet]);
    }
    Node::over(layers).fill().height(Len::Fill)
}

/// The question before something is taken away.
fn confirm_sheet(model: &Model, confirm: &Confirm) -> Node {
    let mut inside = vec![
        paragraph(&confirm.about, Type::Label, colors::SECONDARY)
            .fill()
            .says(Says::new(Role::Words, &confirm.about)),
    ];
    inside.extend(problem(model));
    inside.push(sheet_buttons(
        None,
        vec![
            button("cancel", Kind::Other, None, CANCEL, Msg::CloseSheet),
            button(
                "confirm",
                Kind::Main,
                None,
                confirm.action,
                Msg::Edit(confirm.edit.clone()),
            )
            .enabled(can_save(model)),
        ],
    ));
    kit::sheet(&confirm.title, SHEET_SCROLL, inside)
}

/// Whether the open sheet may ask for its edit now.
pub fn can_save(model: &Model) -> bool {
    model.host.editable && !model.saving
}

/// Why what the open sheet asked for did not work.
pub fn problem(model: &Model) -> Option<Node> {
    let problem = model.problem.as_ref()?;
    Some(
        paragraph(problem, Type::Help, colors::DANGER)
            .fill()
            .says(Says::new(Role::Words, problem).at_once()),
    )
}

/// What keeps dictation from working, and what did not work just now.
pub fn notices(model: &Model) -> Vec<Node> {
    let mut all = Vec::new();
    if let Some(Notice { words, action }) = &model.host.notice {
        let action = action.as_ref().map(|(label, command)| {
            button(
                "notice",
                Kind::Other,
                None,
                label,
                Msg::Ask(command.clone()),
            )
        });
        all.push(notice(words, action.into_iter().collect()));
    }
    if let Some(Notice { words, .. }) = &model.failure {
        let close = button("failure", Kind::Quiet, None, "Close", Msg::CloseNotice);
        all.push(notice(words, vec![close]));
    }
    all
}

fn sidebar(model: &Model) -> Node {
    let brand = Node::row(vec![
        sized(Content::Icon(Icon::Logo, colors::TEXT), space::MENU),
        words("Onset", Type::Brand, colors::TEXT),
    ])
    .gap(space::INSET)
    .pad(space::GAP, 0.0)
    .min_height(layout::FIELD);
    let rows = Page::ALL
        .iter()
        .map(|&page| {
            let chosen = page == model.page;
            let (role, ink) = if chosen {
                (Type::LabelChosen, colors::TEXT)
            } else {
                (Type::Label, colors::SECONDARY)
            };
            Node::row(vec![icon(page.icon(), ink), words(page.name(), role, ink)])
                .id(format!("page.{}", page.name()))
                .paper(Paper::Nav { chosen })
                .gap(space::GAP)
                .pad(space::GAP, 0.0)
                .fill()
                .min_height(layout::NAV_ROW)
                .act(Act::Do(Msg::Go(page)))
                .says(Says::new(Role::Tab, page.name()).on(chosen))
        })
        .collect();
    let host = &model.host;
    let mut state = vec![
        Node::row(vec![
            sized(Content::Icon(Icon::Dot, host.tone.ink()), layout::DOT),
            text(&host.status, Type::Control, colors::TEXT, Some(2)).fill(),
        ])
        .fill()
        .gap(space::SMALL)
        .says(Says::new(Role::Words, &host.status)),
    ];
    if let Some(hint) = &host.hint {
        state.push(
            text(hint, Type::Help, colors::MUTED, Some(2)).says(Says::new(Role::Words, hint)),
        );
    }
    Node::column(vec![
        brand,
        Node::column(rows).fill().gap(space::OPTICAL).pads(Pad {
            top: space::SECTION,
            ..Pad::default()
        }),
        Node::space(Len::Fill, Len::Fill),
        Node::column(state)
            .fill()
            .gap(space::OPTICAL)
            .pad(space::GAP, 0.0),
    ])
    .paper(Paper::Rail)
    .width(Len::Px(layout::RAIL - space::HAIRLINE))
    .height(Len::Fill)
    .pads(Pad {
        left: space::GAP,
        top: space::SECTION,
        right: space::GAP,
        bottom: space::ROW,
    })
}
