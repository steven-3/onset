//! The parts of `design/DESIGN.md`. A page is made of these and nothing else.

use super::canvas::{Ink, Picture, Type};
use super::icons::Icon;
use super::model::Msg;
use super::node::{
    Act, Align, Content, Field, FieldKind, Len, MenuLine, Node, Pad, Paper, Role, Says,
};
use inflect_core::tokens::{colors, layout, space, type_size};

pub fn words(words: impl Into<String>, role: Type, ink: Ink) -> Node {
    text(words, role, ink, Some(1))
}

/// Words on as many lines as they need.
pub fn paragraph(words: impl Into<String>, role: Type, ink: Ink) -> Node {
    text(words, role, ink, None)
}

pub fn text(words: impl Into<String>, role: Type, ink: Ink, lines: Option<u32>) -> Node {
    Node::new(super::node::Axis::Down).content(Content::Words {
        words: words.into(),
        role,
        ink,
        lines,
    })
}

pub fn icon(icon: Icon, ink: Ink) -> Node {
    sized(Content::Icon(icon, ink), layout::ICON)
}

pub fn picture(picture: Picture, side: f32) -> Node {
    sized(Content::Picture(picture), side)
}

/// Something square.
pub fn sized(content: Content, side: f32) -> Node {
    Node::space(Len::Px(side), Len::Px(side)).content(content)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The one main button of a view.
    Main,
    Other,
    Quiet,
    /// Quiet, for something that cannot be undone.
    Danger,
}

/// A button with a word, and a symbol before it when there is one.
pub fn button(
    id: impl Into<String>,
    kind: Kind,
    symbol: Option<Icon>,
    label: &str,
    msg: Msg,
) -> Node {
    let (paper, ink) = match kind {
        Kind::Main => (Paper::Main, colors::ON_ACTION),
        Kind::Other => (Paper::Other, colors::TEXT),
        Kind::Quiet => (Paper::Quiet, colors::SECONDARY),
        Kind::Danger => (Paper::Quiet, colors::DANGER),
    };
    let mut inside: Vec<Node> = symbol.map(|it| icon(it, ink)).into_iter().collect();
    inside.push(words(label, Type::Control, ink));
    pressable(id, paper, inside)
        .act(Act::Do(msg))
        .says(Says::new(Role::Button, label))
}

/// The box of a button, a menu button or a part of a segmented control.
fn pressable(id: impl Into<String>, paper: Paper, inside: Vec<Node>) -> Node {
    Node::row(inside)
        .id(id)
        .paper(paper)
        .gap(space::TIGHT)
        .pad(space::GAP, 0.0)
        .min_height(layout::CONTROL)
}

/// The box of a quiet button that is only a symbol.
fn symbol_button(id: impl Into<String>, symbol: Icon) -> Node {
    let side = Len::Px(layout::CONTROL);
    Node::over(vec![icon(symbol, colors::SECONDARY)])
        .id(id)
        .width(side)
        .height(side)
        .paper(Paper::Quiet)
}

/// A quiet button that opens a menu. `name` is read out.
pub fn more_button(id: impl Into<String>, name: &str, menu: Vec<MenuLine>) -> Node {
    symbol_button(id, Icon::More)
        .act(Act::Menu(menu))
        .says(Says::new(Role::MenuButton, name))
}

/// A symbol that shows while the pointer is at its row. `name` is read out.
pub fn row_button(id: impl Into<String>, symbol: Icon, name: &str, msg: Msg) -> Node {
    symbol_button(id, symbol)
        .act(Act::Do(msg))
        .says(Says::new(Role::Button, name))
        .shy()
}

/// Words that go somewhere.
pub fn link(id: impl Into<String>, label: &str, msg: Msg) -> Node {
    words(label, Type::Control, colors::LINK)
        .id(id)
        .act(Act::Do(msg))
        .says(Says::new(Role::Button, label))
}

/// One word beside a name.
pub fn badge(word: &str) -> Node {
    Node::row(vec![words(word, Type::Control, colors::SECONDARY)])
        .paper(Paper::Badge)
        .pad(space::SMALL, 0.0)
        // As high as the name, so that a row with one is as high as a row without.
        .min_height(type_size::LINE_LABEL)
        .says(Says::new(Role::Words, word))
}

/// How much of something is here. `None` while nobody knows.
pub fn progress(name: &str, percent: Option<u8>) -> Node {
    let mut says = Says::new(Role::Progress, name);
    if let Some(percent) = percent {
        says = says.value(percent.to_string());
    }
    Node::space(Len::Fill, Len::Px(layout::PROGRESS))
        .paper(Paper::Progress(percent))
        .says(says)
}

/// A name over one line about it. A name alone takes as much, so that the rows of a card match.
const NAMED_ROW: f32 =
    2.0 * space::CARD + type_size::LINE_LABEL + space::OPTICAL + type_size::LINE_CONTROL;

/// A row that says what something is and what can be done with it.
pub fn named_row(mut name: Vec<Node>, about: Node, controls: Vec<Node>) -> Node {
    // A long name is cut before the badge beside it is.
    if let Some(name) = name.first_mut() {
        name.width = Len::FitLast;
    }
    let name = Node::row(name).wraps().fill().gap(space::SMALL);
    let said = Node::column(vec![name, about.fill()])
        .fill()
        .gap(space::OPTICAL);
    let mut inside = vec![said];
    if !controls.is_empty() {
        inside.push(Node::row(controls).gap(space::SMALL));
    }
    Node::row(inside)
        .wraps()
        .fill()
        .gap(space::ROW)
        .pad(space::ROW, space::CARD)
        .min_height(NAMED_ROW)
}

/// A button that shows what is chosen and opens the menu to choose from.
pub fn menu_button(id: &str, chosen: &str, name: &str, help: &str, menu: Vec<MenuLine>) -> Node {
    let ink = colors::TEXT;
    pressable(
        id,
        Paper::Other,
        vec![
            words(chosen, Type::Control, ink),
            icon(Icon::UpDown, colors::MUTED),
        ],
    )
    .act(Act::Menu(menu))
    .says(Says::new(Role::MenuButton, name).help(help).value(chosen))
}

pub fn switch(id: &str, on: bool, name: &str, help: &str, msg: Msg) -> Node {
    Node::space(
        Len::Px(layout::TOGGLE_WIDTH),
        Len::Px(layout::TOGGLE_HEIGHT),
    )
    .id(id)
    .paper(Paper::Switch { on })
    .act(Act::Do(msg))
    .says(Says::new(Role::Switch, name).help(help).on(on))
}

/// Two to four short choices side by side. The part at `chosen` is marked.
pub fn segments(id: &str, name: &str, parts: Vec<(&str, Msg)>, chosen: Option<usize>) -> Node {
    let parts = parts
        .into_iter()
        .enumerate()
        .map(|(at, (label, msg))| {
            let chosen = chosen == Some(at);
            let ink = if chosen {
                colors::TEXT
            } else {
                colors::SECONDARY
            };
            let inside = vec![words(label, Type::Control, ink)];
            pressable(format!("{id}.{at}"), Paper::Segment { chosen }, inside)
                .min_height(0.0)
                .height(Len::Fill)
                .act(Act::Do(msg))
                .says(
                    Says::new(Role::Choice, label)
                        .help(name.to_owned())
                        .on(chosen),
                )
        })
        .collect();
    Node::row(parts)
        .id(id)
        .paper(Paper::Track)
        .pad(space::BAR, space::BAR)
        .min_height(layout::CONTROL)
}

/// A text field. `symbol` stands before the words. `Msg::Typed` says what was typed.
pub fn field(symbol: Option<Icon>, field: Field) -> Node {
    let id = field.id;
    if field.kind == FieldKind::Area {
        let text = Node::space(Len::Fill, Len::Fit)
            .id(id)
            .content(Content::Field(field))
            .min_height(layout::TEXT_AREA - 2.0 * space::SMALL);
        return Node::column(vec![text])
            .id(id)
            .paper(Paper::Field)
            .pad(space::GAP, space::SMALL)
            .fill();
    }
    let mut inside: Vec<Node> = symbol
        .map(|it| icon(it, colors::MUTED))
        .into_iter()
        .collect();
    inside.push(
        Node::space(Len::Fill, Len::Fit)
            .id(id)
            .content(Content::Field(field)),
    );
    Node::row(inside)
        .id(id)
        .paper(Paper::Field)
        .gap(space::SMALL)
        .pad(space::GAP, 0.0)
        .min_height(layout::FIELD)
        .fill()
}

/// A text field with its name above it.
pub fn labelled(shown: Field) -> Node {
    Node::column(vec![
        words(shown.name, Type::Control, colors::SECONDARY),
        field(None, shown),
    ])
    .fill()
    .gap(space::TIGHT)
}

/// Rows of one kind, with a line between them.
pub fn card(rows: Vec<Node>) -> Node {
    let mut inside = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        if !inside.is_empty() {
            let line = Node::space(Len::Fill, Len::Px(space::HAIRLINE));
            inside.push(line.paper(Paper::Divider));
        }
        inside.push(row.fill());
    }
    Node::column(inside).fill().paper(Paper::Card)
}

/// A card with its name above it.
pub fn group(name: &str, rows: Vec<Node>) -> Node {
    let name = words(name, Type::Control, colors::SECONDARY).says(Says::new(Role::Heading, name));
    under(name, rows)
}

/// A card with its name above it, and a line that explains it.
pub fn explained_group(name: &str, about: &str, rows: Vec<Node>) -> Node {
    let name = Node::column(vec![
        words(name, Type::Control, colors::SECONDARY).says(Says::new(Role::Heading, name)),
        paragraph(about, Type::Help, colors::MUTED).says(Says::new(Role::Words, about)),
    ])
    .fill()
    .gap(space::OPTICAL);
    under(name, rows)
}

fn under(name: Node, rows: Vec<Node>) -> Node {
    Node::column(vec![name, card(rows)])
        .fill()
        .gap(space::INSET)
}

/// Label left, one control right. `help` is a line under the label.
pub fn setting_row(label: &str, help: Option<&str>, control: Option<Node>) -> Node {
    let mut said = vec![paragraph(label, Type::Label, colors::TEXT)];
    if let Some(help) = help {
        said.push(paragraph(help, Type::Help, colors::MUTED));
    }
    let mut inside = vec![Node::column(said).fill()];
    // The control keeps some room for the label, however long the name of a microphone is.
    inside.extend(control.map(|control| control.max_width(layout::PAGE_WIDTH / 2.0)));
    Node::row(inside)
        .wraps()
        .fill()
        .gap(space::ROW)
        .pad(space::ROW, space::INSET)
        .min_height(if help.is_some() {
            layout::SETTING_ROW_HELP
        } else {
            layout::SETTING_ROW
        })
}

/// A sentence on top of a page, with what can be done about it.
pub fn notice(words: &str, controls: Vec<Node>) -> Node {
    let sentence = Node::row(vec![
        icon(Icon::Alert, colors::WARNING),
        paragraph(words, Type::Label, colors::TEXT)
            .fill()
            .says(Says::new(Role::Words, words).at_once()),
    ])
    .fill()
    .gap(space::GAP);
    let mut inside = vec![sentence];
    inside.extend(controls);
    card(vec![
        Node::row(inside)
            .wraps()
            .gap(space::GAP)
            .pad(space::ROW, space::INSET)
            .min_height(layout::SETTING_ROW),
    ])
}

/// What a page says when it has nothing to show.
pub fn empty_page(symbol: Icon, what: &str, how: &str, control: Option<Node>) -> Node {
    let mut inside = vec![
        sized(Content::Icon(symbol, colors::MUTED), space::LARGE),
        Node::column(vec![
            text(what, Type::LabelChosen, colors::TEXT, None).says(Says::new(Role::Words, what)),
            text(how, Type::Help, colors::MUTED, None).says(Says::new(Role::Words, how)),
        ])
        .align(Align::Middle)
        .gap(space::UNIT),
    ];
    inside.extend(control);
    let middle = Node::column(inside).align(Align::Middle).gap(space::ROW);
    Node::over(vec![middle])
        .fill()
        .height(Len::Px(layout::EMPTY))
}

/// A page: its title, the controls beside it, and what scrolls under them.
pub fn page(
    title: &str,
    controls: impl IntoIterator<Item = Node>,
    scroll: &str,
    body: Vec<Node>,
) -> Node {
    let title = words(title, Type::PageTitle, colors::TEXT)
        .fill()
        .says(Says::new(Role::Title, title));
    let controls: Vec<Node> = controls.into_iter().collect();
    let mut head = vec![title];
    if !controls.is_empty() {
        head.push(Node::row(controls).gap(space::GAP));
    }
    let column = |inside: Node, pad: Pad| {
        Node::column(vec![inside.fill().max_width(layout::PAGE_WIDTH)])
            .align(Align::Middle)
            .fill()
            .pads(pad)
    };
    let side = |top, bottom| Pad {
        left: layout::PAGE_MARGIN,
        top,
        right: layout::PAGE_MARGIN,
        bottom,
    };
    Node::column(vec![
        column(
            Node::row(head)
                .wraps()
                .gap(space::GAP)
                .min_height(layout::FIELD),
            side(space::SECTION, space::ROW),
        ),
        column(
            Node::column(body).gap(space::SECTION),
            side(space::SMALL, space::GROUP),
        )
        .id(scroll)
        .height(Len::Fill)
        .scrolls(),
    ])
    .fill()
    .height(Len::Fill)
    .paper(Paper::Page)
}

/// A card over the page that has to be answered or closed first.
pub fn sheet(title: &str, scroll: &str, inside: Vec<Node>) -> Node {
    let title = paragraph(title, Type::SheetTitle, colors::TEXT)
        .fill()
        .says(Says::new(Role::Title, title));
    let mut all = vec![title];
    all.extend(inside);
    Node::column(all)
        .id(scroll)
        .modal()
        .scrolls()
        .paper(Paper::Sheet)
        .gap(space::ROW)
        .pad(space::SECTION, space::SECTION)
        .width(Len::Px(layout::SHEET))
}

/// The buttons at the end of a sheet: what takes something away at the left, the rest at the right
/// with the main one last.
pub fn sheet_buttons(left: Option<Node>, right: Vec<Node>) -> Node {
    // A button without a box of its own starts at the edge the words above it start at.
    let edge = if left.is_some() { -space::GAP } else { 0.0 };
    let mut all: Vec<Node> = left.into_iter().collect();
    all.push(Node::space(Len::Fill, Len::Fit));
    all.extend(right);
    Node::row(all).fill().gap(space::SMALL).pads(Pad {
        left: edge,
        top: space::SMALL,
        ..Pad::default()
    })
}
