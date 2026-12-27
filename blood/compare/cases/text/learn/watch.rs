use crate::table::Module;
use crate::text_learn::edits;
use crate::text_vocab::other_spelling;
use crate::texts::Random;

use inflect_core::FieldText;
use open_text::learn::watch::{Look, Noticed, Watched};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::time::{Duration, Instant};

/// A paste, and what the field showed at each look after it. A `|` is the cursor.
#[derive(Serialize, Deserialize)]
struct Field {
    inserted: String,
    whole: String,
    terms: Vec<String>,
    told: bool,
    looks: Vec<Shown>,
    leaves: bool,
}

#[derive(Serialize, Deserialize)]
struct Shown {
    text: String,
    /// Milliseconds since the look before.
    after: u64,
}

fn field(text: &str) -> FieldText {
    let at = text.find('|');
    FieldText {
        cursor: at.map(|at| text[..at].encode_utf16().count()),
        text: text.replacen('|', "", 1),
        start: 0,
        at_end: true,
    }
}

/// The part of `whole` that a platform would read for `range`, with a character left out when the
/// range cuts it in two.
fn cut(whole: &FieldText, range: &Range<usize>) -> FieldText {
    let (mut text, mut at, mut start) = (String::new(), 0, None);
    for c in whole.text.chars() {
        if at >= range.start && at + c.len_utf16() <= range.end {
            start.get_or_insert(at);
            text.push(c);
        }
        at += c.len_utf16();
    }
    FieldText {
        text,
        start: start.unwrap_or_else(|| range.start.min(at)),
        at_end: range.end >= at,
        cursor: whole.cursor,
    }
}

fn say(noticed: Vec<Noticed>, how: &str) -> String {
    let words = noticed.iter().map(|n| {
        format!(
            " {}>{} {} {}",
            n.correction.heard, n.correction.replacement, n.is_spelling, n.replaces_last
        )
    });
    format!("{how}{}", words.collect::<String>())
}

fn follow(case: &Field) -> Vec<String> {
    let whole = field(&case.whole);
    let cursor = whole.cursor.unwrap_or(whole.text.encode_utf16().count());
    let Some(range) = Watched::first_range(&case.inserted, cursor) else {
        return vec!["too long".to_owned()];
    };
    let Some(mut watched) = Watched::find(&case.inserted, &cut(&whole, &range)) else {
        return vec![format!("not there {range:?}")];
    };
    watched.knows(case.terms.iter().cloned());
    if case.told {
        watched.app_tells();
    }
    let mut out = Vec::new();
    let mut now = Instant::now();
    for look in &case.looks {
        now += Duration::from_millis(look.after);
        let range = watched.range();
        let said = match watched.look(&cut(&field(&look.text), &range), now) {
            Look::There(noticed) => say(noticed, "there"),
            Look::Gone(noticed) => say(noticed, "gone"),
        };
        out.push(format!("{range:?} {said} {}", watched.is_waiting()));
    }
    let before = watched.range_before(&case.inserted);
    let end = if case.leaves {
        watched.left()
    } else {
        watched.lost(now)
    };
    out.push(format!("{before:?} {}", say(end, "end")));
    out
}

const AROUND: &[&str] = &[
    "",
    "",
    "",
    "Hi there. ",
    "One\n",
    "The day before",
    "🙂 ",
    "Please ask Dana. ",
    "x",
    "Two\n\n",
    "Many words stand before it here, and more. Many words stand before it here, and more. ",
];

fn with_cursor(text: &str, random: &mut Random) -> String {
    let at = text.floor_char_boundary(random.below(text.len() + 1));
    match random.below(4) {
        0 => text.to_owned(),
        1 => format!("{text}|"),
        _ => format!("{}|{}", &text[..at], &text[at..]),
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut fields = Vec::new();
    for edit in edits(40_000, &mut random) {
        let (before, behind) = (*random.pick(AROUND), *random.pick(AROUND));
        let glued = random.one_in(8);
        // An app that leaves out paragraph breaks.
        let show = |text: &str| {
            if glued {
                text.replace('\n', "")
            } else {
                text.to_owned()
            }
        };
        let mut inserted = edit.inserted.clone();
        let mut edited = edit.edited.clone();
        if random.one_in(6) {
            let sentence = "Ask Dana for the second key.";
            inserted = format!("{inserted}\n\n{sentence}");
            edited = format!("{edited}\n\n{sentence}");
        }
        let whole = if random.one_in(12) {
            with_cursor(&show(&format!("{before}{inserted}{behind}")), &mut random)
        } else {
            format!("{}|{}", show(&format!("{before}{inserted}")), show(behind))
        };
        let half = inserted.replace(&edit.heard, &other_spelling(&edit.meant, &mut random));
        let looks = (0..1 + random.below(4))
            .map(|n| {
                let text = match random.below(8) {
                    0 => inserted.clone(),
                    1 => half.clone(),
                    2 => String::new(),
                    3 => format!("{edited} And more"),
                    _ => edited.clone(),
                };
                let before = if random.one_in(5) {
                    *random.pick(AROUND)
                } else {
                    before
                };
                let text = show(&format!("{before}{text}{behind}"));
                Shown {
                    text: if n == 0 && random.one_in(3) {
                        text.replacen(&edit.meant, &format!("{}|", edit.meant), 1)
                    } else {
                        with_cursor(&text, &mut random)
                    },
                    after: *random.pick(&[0, 40, 90, 400, 1_000, 3_000, 5_000]),
                }
            })
            .collect();
        fields.push(Field {
            inserted,
            whole,
            terms: if random.one_in(4) {
                vec![edit.heard.clone(), "Dana".into()]
            } else {
                vec![]
            },
            told: random.one_in(2),
            looks,
            leaves: random.one_in(2),
        });
    }
    fields.push(Field {
        inserted: "word ".repeat(2_000),
        whole: "word ".repeat(2_000),
        terms: Vec::new(),
        told: false,
        looks: Vec::new(),
        leaves: false,
    });
    // Somebody writes most of it anew, and puts a name right.
    for _ in 0..2_000 {
        let said = [
            "Please", "ask", "Katelyn", "about", "the", "keys", "today", "again",
        ];
        let others = [
            "Kindly", "tell", "Kaitlyn", "of", "some", "doors", "later", "twice",
        ];
        let n = 5 + random.below(4);
        let new: Vec<&str> = (0..n)
            .map(|at| {
                if at == 2 || random.one_in(2) {
                    others[at]
                } else {
                    said[at]
                }
            })
            .collect();
        let inserted = said[..n].join(" ");
        fields.push(Field {
            whole: format!("{inserted}|"),
            inserted,
            terms: Vec::new(),
            told: false,
            looks: vec![Shown {
                text: format!("{}|", new.join(" ")),
                after: 40,
            }],
            leaves: true,
        });
    }
    module.case("follow", fields, follow);
}
