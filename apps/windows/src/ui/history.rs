//! History: the dictations by day, and the sheet of "Fix a word".

use super::canvas::Type;
use super::frame::{Clock, SHEET_SCROLL, notices, problem};
use super::icons::Icon;
use super::kit::{
    self, Kind, button, empty_page, field, group, icon, labelled, more_button, page, paragraph,
    picture, row_button, sheet_buttons, text, words,
};
use super::model::{
    Fix, HEARD_FIELD, MEANT_FIELD, Model, Msg, PAGE_SCROLL, Past, SEARCH_FIELD, SettingsTab,
};
use super::node::{Act, Align, Field, Len, MenuLine, Node, Pad, Paper, Role, Says};
use crate::presenter::destination_name;
use crate::recent::kept_from_password_field;
use inflect_core::copy::{
    CANCEL, COPIED, COPY, DAY_TODAY, DAY_YESTERDAY, DELETE, HISTORY_EMPTY_COPY,
    HISTORY_EMPTY_PASTE, HISTORY_FIX, HISTORY_FIX_ABOUT, HISTORY_FIX_HEARD, HISTORY_FIX_MEANT,
    HISTORY_HIDDEN, HISTORY_NO_MATCH, HISTORY_OFF, HISTORY_OLDER, HISTORY_RAW, HISTORY_SEARCH,
    HISTORY_UNREADABLE, MORE, PAGE_HISTORY, REMEMBER, SEARCH, history_status_label, rewrite_label,
};
use inflect_core::tokens::{colors, layout, space};
use inflect_core::{Activation, HistoryEntry};

/// How many lines of a dictation show before it is opened.
const CLOSED_LINES: u32 = 2;

pub fn view(model: &Model, clock: &dyn Clock) -> Node {
    let mut body = notices(model);
    let has_field = !model.entries.is_empty() || !model.search.is_empty();
    match empty(model) {
        Some(empty) => body.push(empty),
        None => body.extend(days(model, clock)),
    }
    if model.older {
        body.push(
            Node::over(vec![button(
                "older",
                Kind::Quiet,
                None,
                HISTORY_OLDER,
                Msg::Older,
            )])
            .fill(),
        );
    }
    let search = has_field.then(|| {
        let search = Field::new(SEARCH_FIELD, HISTORY_SEARCH, &model.search).placeholder(SEARCH);
        field(Some(Icon::Search), search).width(Len::UpTo(layout::SEARCH))
    });
    page(PAGE_HISTORY, search, PAGE_SCROLL, body)
}

fn empty(model: &Model) -> Option<Node> {
    if !model.entries.is_empty() {
        return None;
    }
    let settings = &model.host.settings;
    Some(match model.past {
        Past::Loading => Node::space(Len::Fill, Len::Fit),
        Past::Unreadable => empty_page(
            Icon::History,
            HISTORY_UNREADABLE,
            "Another program may be using the file. Your dictations are not lost.",
            None,
        ),
        Past::Read if !model.search.trim().is_empty() => empty_page(
            Icon::Search,
            HISTORY_NO_MATCH,
            "Try another word, or a part of one.",
            None,
        ),
        Past::Read if !settings.history.enabled => empty_page(
            Icon::History,
            HISTORY_OFF,
            "Onset does not save what you say. You can turn it on in Settings.",
            Some(button(
                "history-settings",
                Kind::Main,
                None,
                "Open Privacy settings",
                Msg::Tab(SettingsTab::Privacy),
            )),
        ),
        Past::Read => {
            let what = if settings.paste.paste_at_cursor {
                HISTORY_EMPTY_PASTE
            } else {
                HISTORY_EMPTY_COPY
            };
            let how = match &model.host.hint {
                Some(hint) => match settings.activation {
                    Activation::Hold | Activation::HoldAndDoubleTap => {
                        format!("{hint}, then let go.")
                    }
                    Activation::Toggle => format!("{hint}, then press it again."),
                },
                None => model.host.status.clone(),
            };
            empty_page(Icon::History, what, &how, None)
        }
    })
}

fn days(model: &Model, clock: &dyn Clock) -> Vec<Node> {
    let mut days: Vec<(i64, u64, Vec<Node>)> = Vec::new();
    for entry in &model.entries {
        let day = clock.day(entry.created_at);
        let row = row(model, entry, clock);
        match days.last_mut() {
            Some((last, _, rows)) if *last == day => rows.push(row),
            _ => days.push((day, entry.created_at, vec![row])),
        }
    }
    let today = clock.today();
    days.into_iter()
        .map(|(day, at, rows)| {
            let name = match today - day {
                0 => DAY_TODAY.to_owned(),
                1 => DAY_YESTERDAY.to_owned(),
                _ => clock.date(at),
            };
            group(&name, rows)
        })
        .collect()
}

fn row(model: &Model, entry: &HistoryEntry, clock: &dyn Clock) -> Node {
    let id = entry.id.as_str();
    let open = model.is_open(entry);
    let hidden = kept_from_password_field(entry);
    let time = clock.time(entry.created_at);
    let (origin, late) = origin(model, entry);

    // Words from a password field show only in the row that was opened for them.
    let shown = if hidden && !open {
        words(HISTORY_HIDDEN, Type::Words, colors::SECONDARY)
    } else {
        text(
            &entry.final_text,
            Type::Words,
            colors::TEXT,
            (!open).then_some(CLOSED_LINES),
        )
    };
    let read_out = if hidden {
        HISTORY_HIDDEN
    } else {
        &entry.final_text
    };
    let ink = if late { colors::WARNING } else { colors::MUTED };
    let head = Node::row(vec![
        app_icon(model, entry),
        Node::column(vec![shown, words(&origin, Type::Help, ink)])
            .fill()
            .gap(space::UNIT),
        at_the_right(model, entry, &time, open),
    ])
    .id(format!("entry.{id}"))
    .align(Align::Start)
    .gap(space::GAP)
    .pads(Pad {
        left: space::ROW,
        top: space::GAP + space::OPTICAL,
        right: space::ROW,
        bottom: space::GAP + space::OPTICAL,
    })
    .fill()
    .act(Act::Do(Msg::Toggle(entry.id.clone())))
    .says(
        Says::new(Role::Button, read_out)
            .help(format!("{origin}, {time}"))
            .on(open),
    );
    let menu = menu(model, entry);
    if !open {
        return head.paper(Paper::Row).context(menu);
    }

    let (symbol, label) = copy_words(model, entry);
    let mut buttons = vec![
        button(
            format!("copy.{id}"),
            Kind::Main,
            Some(symbol),
            label,
            Msg::Copy(entry.id.clone()),
        )
        .enabled(!model.host.dictating),
        button(
            format!("fix.{id}"),
            Kind::Other,
            Some(Icon::Pencil),
            HISTORY_FIX,
            Msg::Fix(entry.id.clone()),
        ),
    ];
    if !entry.raw_text.is_empty() {
        buttons.push(
            button(
                format!("raw.{id}"),
                Kind::Other,
                Some(Icon::Lines),
                HISTORY_RAW,
                Msg::Raw,
            )
            .says(Says::new(Role::Button, HISTORY_RAW).on(model.raw)),
        );
    }
    let buttons = Node::row(buttons).wraps().fill().gap(space::SMALL);
    let more = more_button(format!("more.{id}"), MORE, menu.clone());

    let mut under = vec![Node::row(vec![buttons, more]).fill().gap(space::SMALL)];
    if model.raw {
        let mut said = vec![
            paragraph(&entry.raw_text, Type::Words, colors::SECONDARY).says(Says::new(
                Role::Words,
                if hidden {
                    HISTORY_HIDDEN
                } else {
                    &entry.raw_text
                },
            )),
        ];
        if let Some(rewrite) = &entry.rewrite {
            let how = rewrite_label(rewrite);
            said.push(
                paragraph(&how, Type::Help, colors::MUTED).says(Says::new(Role::Words, &how)),
            );
        }
        under.push(Node::column(said).fill().gap(space::UNIT));
    }
    let under = Node::column(under).fill().gap(space::GAP).pads(Pad {
        left: space::ROW + layout::APP_ICON + space::GAP,
        top: 0.0,
        right: space::ROW,
        bottom: space::GAP + space::OPTICAL,
    });
    Node::column(vec![head, under]).context(menu)
}

fn copy_words(model: &Model, entry: &HistoryEntry) -> (Icon, &'static str) {
    if model.copied.as_ref() == Some(&entry.id) {
        (Icon::Check, COPIED)
    } else {
        (Icon::Copy, COPY)
    }
}

/// The time, on the line of the first words, which are set larger. In a closed row a copy symbol
/// takes its place under the pointer.
fn at_the_right(model: &Model, entry: &HistoryEntry, time: &str, open: bool) -> Node {
    let line = words("", Type::Words, colors::MUTED);
    let time = words(time, Type::Help, colors::MUTED);
    let layers = if open {
        vec![line, time]
    } else {
        let (symbol, label) = copy_words(model, entry);
        let id = format!("copy.{}", entry.id.as_str());
        let copy = row_button(id, symbol, label, Msg::Copy(entry.id.clone()));
        vec![line, time.yields(), copy.enabled(!model.host.dictating)]
    };
    Node::over(layers).align(Align::Right)
}

/// What the line under the words says, and whether they never reached their app.
fn origin(model: &Model, entry: &HistoryEntry) -> (String, bool) {
    if let Some(status) = history_status_label(entry.status) {
        return (status.to_owned(), true);
    }
    let mode = model
        .host
        .settings
        .find_mode(&entry.mode)
        .map_or_else(|| entry.mode.as_str().to_owned(), |mode| mode.name);
    let line = match destination_name(entry) {
        Some(app) => format!("{app} · {mode}"),
        None => mode,
    };
    (line, false)
}

fn app_icon(model: &Model, entry: &HistoryEntry) -> Node {
    let known = app_of(entry)
        .and_then(|app| model.app_icons.get(app))
        .and_then(Option::as_ref);
    match known {
        Some(known) => picture(known.clone(), layout::APP_ICON),
        None => Node::over(vec![icon(Icon::App, colors::MUTED)])
            .width(Len::Px(layout::APP_ICON))
            .height(Len::Px(layout::APP_ICON)),
    }
}

/// What the icon of the app the words went to is found by: its executable or its package.
pub fn app_of(entry: &HistoryEntry) -> Option<&str> {
    entry.app.as_ref()?.bundle_id.as_deref()
}

fn menu(model: &Model, entry: &HistoryEntry) -> Vec<MenuLine> {
    let line = |label: &str, msg| MenuLine {
        label: label.to_owned(),
        chosen: false,
        msg,
    };
    let copy = Msg::Copy(entry.id.clone());
    vec![
        line(COPY, (!model.host.dictating).then_some(copy)),
        line(DELETE, Some(Msg::Delete(entry.id.clone()))),
    ]
}

/// "Fix a word", over the page.
pub fn fix_sheet(model: &Model, fix: &Fix) -> Node {
    let about = paragraph(HISTORY_FIX_ABOUT, Type::Help, colors::MUTED)
        .fill()
        .says(Says::new(Role::Words, HISTORY_FIX_ABOUT));
    kit::sheet(
        HISTORY_FIX,
        SHEET_SCROLL,
        vec![
            labelled(Field::new(HEARD_FIELD, HISTORY_FIX_HEARD, &fix.heard)),
            labelled(Field::new(MEANT_FIELD, HISTORY_FIX_MEANT, &fix.meant)),
            problem(model).unwrap_or(about),
            sheet_buttons(
                None,
                vec![
                    button("cancel", Kind::Other, None, CANCEL, Msg::CloseSheet),
                    button("remember", Kind::Main, None, REMEMBER, Msg::Remember)
                        .enabled(fix.is_complete() && !model.saving),
                ],
            ),
        ],
    )
}
