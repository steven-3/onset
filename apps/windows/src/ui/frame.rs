//! The window around a page: the sidebar, the notice and the sheet.

use super::canvas::Type;
use super::history;
use super::host::Notice;
use super::icons::Icon;
use super::kit::{Kind, button, icon, notice, sized, text, words};
use super::model::{Model, Msg, Page};
use super::node::{Act, Content, Len, Node, Pad, Paper, Role, Says};
use super::settings;
use inflect_core::tokens::{colors, layout, space};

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
        Page::Settings => settings::view(model),
    };
    let line = Node::space(Len::Px(space::HAIRLINE), Len::Fill).paper(Paper::Divider);
    let window = Node::row(vec![sidebar(model), line, page])
        .fill()
        .height(Len::Fill);
    let mut layers = vec![window];
    if let Some(sheet) = history::sheet(model) {
        let scrim = Node::space(Len::Fill, Len::Fill).paper(Paper::Scrim);
        layers.extend([scrim, sheet]);
    }
    Node::over(layers).fill().height(Len::Fill)
}

/// What keeps dictation from working, and what did not work just now.
pub fn notices(model: &Model) -> Vec<Node> {
    let mut all = Vec::new();
    if let Some(Notice { words, action }) = &model.host.notice {
        let action = action
            .as_ref()
            .map(|(label, command)| button("notice", Kind::Other, None, label, Msg::Run(*command)));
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
