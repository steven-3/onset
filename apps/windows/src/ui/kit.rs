//! The parts of `design/DESIGN.md`. A page is made of these and nothing else.

use super::canvas::{Ink, Picture, Type};
use super::icons::Icon;
use super::model::Msg;
use super::node::{Act, Align, Content, Field, Len, MenuLine, Node, Pad, Paper, Role, Says};
use inflect_core::tokens::{colors, layout, space};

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

/// A quiet button that is only a symbol and opens a menu. `name` is read out.
pub fn more_button(id: impl Into<String>, name: &str, menu: Vec<MenuLine>) -> Node {
    let side = Len::Px(layout::CONTROL);
    Node::over(vec![icon(Icon::More, colors::SECONDARY)])
        .id(id)
        .width(side)
        .height(side)
        .paper(Paper::Quiet)
        .act(Act::Menu(menu))
        .says(Says::new(Role::MenuButton, name))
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
    Node::column(vec![
        words(name, Type::Control, colors::SECONDARY).says(Says::new(Role::Heading, name)),
        card(rows),
    ])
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
    let mut inside = vec![
        icon(Icon::Alert, colors::WARNING),
        paragraph(words, Type::Label, colors::TEXT)
            .fill()
            .says(Says::new(Role::Words, words)),
    ];
    inside.extend(controls);
    card(vec![
        Node::row(inside)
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

/// A page: its title, one control beside it, and what scrolls under them.
pub fn page(title: &str, control: Option<Node>, scroll: &str, body: Vec<Node>) -> Node {
    let mut head = vec![
        words(title, Type::PageTitle, colors::TEXT)
            .fill()
            .says(Says::new(Role::Title, title)),
    ];
    head.extend(control);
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
            Node::row(head).gap(space::ROW).min_height(layout::FIELD),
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
    let mut all = vec![words(title, Type::Brand, colors::TEXT).says(Says::new(Role::Title, title))];
    all.extend(inside);
    Node::column(all)
        .id(scroll)
        .modal()
        .scrolls()
        .paper(Paper::Sheet)
        .gap(space::ROW)
        .pad(space::SECTION, space::SECTION)
        .width(Len::Px(layout::CORRECTION))
}
