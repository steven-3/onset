//! Vocabulary: the words Onset spells the way the person does, and the sheet that edits one.

use super::canvas::Type;
use super::edit::Edit;
use super::frame::{SHEET_SCROLL, can_save, notices, problem};
use super::icons::Icon;
use super::kit::{
    self, Kind, badge, button, card, empty_page, field, labelled, named_row, page, paragraph,
    row_button, sheet_buttons, words,
};
use super::model::{Confirm, Effect, Model, Msg, PAGE_SCROLL, Past, Sheet};
use super::node::{Act, Field, FieldKind, Len, MenuLine, Node, Paper, Role, Says};
use inflect_core::copy::{
    CANCEL, DELETE, EDIT, PAGE_VOCABULARY, SAVE, WORD_ADD, WORD_DELETE, WORD_EDIT, WORD_FIND,
    WORD_FIRST, WORD_FIRST_ABOUT, WORD_HEARD_AS, WORD_HEARD_AS_ABOUT, WORD_LEARNED,
    WORD_NONE_FOUND, WORD_SPELLING, WORD_UNREADABLE, delete_question, word_delete_about,
    word_heard_as,
};
use inflect_core::tokens::{colors, layout, space};
use inflect_core::{VocabEntry, VocabId, VocabSource};

pub const WORD_SEARCH_FIELD: &str = "find-word";
pub const SPELLING_FIELD: &str = "spelling";
pub const HEARD_AS_FIELD: &str = "heard-as";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordMsg {
    Add,
    Edit(VocabId),
    Delete(VocabId),
    Save,
}

/// The sheet of one word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordSheet {
    /// The word as it is saved. One without an id is new.
    entry: VocabEntry,
    spelling: String,
    /// One on each line.
    heard: String,
}

impl WordSheet {
    fn new(entry: VocabEntry) -> Self {
        Self {
            spelling: entry.term.clone(),
            heard: entry.heard_as.join("\n"),
            entry,
        }
    }

    fn is_new(&self) -> bool {
        self.entry.id.as_str().is_empty()
    }

    pub fn typed(&mut self, field: &str, words: String) {
        match field {
            SPELLING_FIELD => self.spelling = words,
            _ => self.heard = words,
        }
    }

    /// The word as it is written now. `None` without a spelling.
    fn written(&self) -> Option<VocabEntry> {
        let term = self.spelling.trim();
        if term.is_empty() {
            return None;
        }
        let mut heard_as: Vec<String> = Vec::new();
        for line in self.heard.lines().map(str::trim) {
            if !line.is_empty() && !heard_as.iter().any(|known| known == line) {
                heard_as.push(line.to_owned());
            }
        }
        Some(VocabEntry {
            term: term.to_owned(),
            heard_as,
            ..self.entry.clone()
        })
    }
}

impl Model {
    fn word(&self, id: &VocabId) -> Option<&VocabEntry> {
        self.words.iter().find(|word| &word.id == id)
    }

    pub(super) fn on_word(&mut self, msg: WordMsg) -> Vec<Effect> {
        match msg {
            WordMsg::Add => {
                self.open_sheet(Sheet::Word(WordSheet::new(VocabEntry {
                    id: VocabId::new(""),
                    term: String::new(),
                    heard_as: Vec::new(),
                    source: VocabSource::Manual,
                    enabled: true,
                    hits: 0,
                })));
                vec![Effect::Focus(SPELLING_FIELD)]
            }
            WordMsg::Edit(id) => {
                let Some(entry) = self.word(&id).cloned() else {
                    return Vec::new();
                };
                self.open_sheet(Sheet::Word(WordSheet::new(entry)));
                vec![Effect::Focus(SPELLING_FIELD)]
            }
            WordMsg::Delete(id) => {
                let Some(word) = self.word(&id) else {
                    return Vec::new();
                };
                let confirm = Confirm {
                    title: delete_question(&word.term),
                    about: word_delete_about(&word.term, &word.heard_as),
                    action: WORD_DELETE,
                    edit: Edit::DeleteWord(id),
                    back: self.sheet.take().map(Box::new),
                };
                self.open_sheet(Sheet::Confirm(Box::new(confirm)));
                Vec::new()
            }
            WordMsg::Save => match &self.sheet {
                Some(Sheet::Word(sheet)) => match sheet.written() {
                    Some(word) => self.save(Edit::SaveWord(word)),
                    None => Vec::new(),
                },
                _ => Vec::new(),
            },
        }
    }
}

pub fn view(model: &Model) -> Node {
    let add = || {
        button(
            "add-word",
            Kind::Main,
            Some(Icon::Plus),
            WORD_ADD,
            Msg::Word(WordMsg::Add),
        )
        .enabled(model.host.editable)
    };
    let mut body = notices(model);
    let mut controls = Vec::new();
    if model.words.is_empty() {
        body.push(match model.words_read {
            Past::Loading => Node::space(Len::Fill, Len::Fit),
            Past::Unreadable => empty_page(
                Icon::Vocabulary,
                WORD_UNREADABLE,
                "Another program may be using the file. Your words are not lost.",
                None,
            ),
            Past::Read => empty_page(Icon::Vocabulary, WORD_FIRST, WORD_FIRST_ABOUT, Some(add())),
        });
    } else {
        let find = Field::new(WORD_SEARCH_FIELD, WORD_FIND, &model.word_search);
        controls.push(
            field(Some(Icon::Search), find.placeholder(WORD_FIND)).width(Len::UpTo(layout::SEARCH)),
        );
        controls.push(add());
        let rows: Vec<Node> = model
            .words
            .iter()
            .filter(|word| is_found(word, &model.word_search))
            .map(|word| row(model, word))
            .collect();
        body.push(if rows.is_empty() {
            empty_page(
                Icon::Search,
                WORD_NONE_FOUND,
                "Try another word, or a part of one.",
                None,
            )
        } else {
            card(rows)
        });
    }
    page(PAGE_VOCABULARY, controls, PAGE_SCROLL, body)
}

fn is_found(word: &VocabEntry, search: &str) -> bool {
    let search = search.trim().to_lowercase();
    let has = |words: &String| words.to_lowercase().contains(&search);
    has(&word.term) || word.heard_as.iter().any(has)
}

fn row(model: &Model, word: &VocabEntry) -> Node {
    let id = word.id.as_str();
    let edit = Msg::Word(WordMsg::Edit(word.id.clone()));
    let delete = Msg::Word(WordMsg::Delete(word.id.clone()));
    let heard = if word.heard_as.is_empty() {
        String::new()
    } else {
        word_heard_as(&word.heard_as)
    };
    let mut name = vec![words(&word.term, Type::Label, colors::TEXT)];
    if word.source == VocabSource::Learned {
        name.push(badge(WORD_LEARNED));
    }
    let about = if heard.is_empty() {
        Node::space(Len::Fill, Len::Fit)
    } else {
        kit::text(&heard, Type::Help, colors::MUTED, Some(2))
    };
    let menu = [(EDIT, &edit), (DELETE, &delete)].map(|(label, msg)| MenuLine {
        label: label.to_owned(),
        chosen: false,
        msg: Some(msg.clone()),
    });
    let buttons = vec![
        row_button(
            format!("edit-word.{id}"),
            Icon::Pencil,
            &format!("{EDIT} {}", word.term),
            edit.clone(),
        ),
        row_button(
            format!("delete-word.{id}"),
            Icon::Trash,
            &format!("{DELETE} {}", word.term),
            delete.clone(),
        ),
    ];
    named_row(name, about, buttons)
        .id(format!("word.{id}"))
        .paper(Paper::Row)
        .min_height(layout::SETTING_ROW_HELP)
        .act(Act::Do(edit))
        .context(menu.into())
        .says(Says::new(Role::Button, &word.term).help(heard))
        .enabled(model.host.editable)
}

pub fn sheet(model: &Model, sheet: &WordSheet) -> Node {
    let title = if sheet.is_new() { WORD_ADD } else { WORD_EDIT };
    let heard = Field::new(HEARD_AS_FIELD, WORD_HEARD_AS, &sheet.heard).kind(FieldKind::Area);
    let mut inside = vec![
        labelled(Field::new(SPELLING_FIELD, WORD_SPELLING, &sheet.spelling)),
        Node::column(vec![
            labelled(heard),
            problem(model).unwrap_or_else(|| {
                paragraph(WORD_HEARD_AS_ABOUT, Type::Help, colors::MUTED)
                    .fill()
                    .says(Says::new(Role::Words, WORD_HEARD_AS_ABOUT))
            }),
        ])
        .fill()
        .gap(space::SMALL),
    ];
    let delete = (!sheet.is_new()).then(|| {
        let delete = Msg::Word(WordMsg::Delete(sheet.entry.id.clone()));
        button("delete", Kind::Danger, None, WORD_DELETE, delete).enabled(can_save(model))
    });
    inside.push(sheet_buttons(
        delete,
        vec![
            button("cancel", Kind::Other, None, CANCEL, Msg::CloseSheet),
            button("save", Kind::Main, None, SAVE, Msg::Word(WordMsg::Save))
                .enabled(sheet.written().is_some() && can_save(model)),
        ],
    ));
    kit::sheet(title, SHEET_SCROLL, inside)
}
