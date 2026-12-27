use crate::table::Module;
use crate::text_vocab::{strings, vocabulary_for};
use crate::texts::{self, Random};

use inflect_core::{ModeKind, VocabEntry};
use open_text::format::{asks, ensure_end_punctuation, format_for};
use open_text::smart::Formatting;
use open_text::vocab::VocabMatcher;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Said {
    text: String,
    mode: String,
    formatting: String,
    entries: Vec<VocabEntry>,
}

fn mode(name: &str) -> ModeKind {
    match name {
        "raw" => ModeKind::Raw,
        "clean" => ModeKind::Clean,
        "professional" => ModeKind::Professional,
        "casual" => ModeKind::Casual,
        "prompt" => ModeKind::Prompt,
        _ => ModeKind::Custom {
            instructions: String::new(),
        },
    }
}

fn formatting(name: &str) -> Formatting {
    match name {
        "foreign" => Formatting::Foreign,
        "plain" => Formatting::Plain,
        _ => Formatting::Smart,
    }
}

/// Words that are commands, those that make them things, and marks and spaces that meet.
const PIECES: &[&str] = &[
    "new",
    "next",
    "line",
    "paragraph",
    "question",
    "exclamation",
    "mark",
    "point",
    "full",
    "stop",
    "period",
    "comma",
    "semicolon",
    "colon",
    "the",
    "a",
    "add",
    "without",
    "is",
    "in",
    "cancer",
    "break",
    "after",
    "time",
    "im",
    "Im",
    "IM",
    "dont",
    "DONT",
    "Theyre",
    "i",
    "i’m",
    "I",
    "ive",
    "-i",
    "`",
    "`i`",
    "\"",
    "“",
    "”",
    "3",
    ".",
    "14",
    ",",
    "000",
    ":",
    "30",
    "5",
    "%",
    "$",
    "€",
    "(",
    ")",
    "[",
    "'s",
    "'t",
    "’",
    ".env",
    "../lib",
    "...",
    "!",
    "?",
    ";",
    "a,b",
    "a!b",
    "https://a.b/c,d",
    "x_y",
    "etc.",
    "p.m.",
    "(e.g.",
    "Mr.",
    "2.",
    "1. Milk",
    "what the fuck",
    "(What the hell",
    "shut the fuck",
    "up",
    "Oh, my god",
    "what",
    "How",
    "many",
    "are",
    "does",
    "Marcus",
    "you",
    "\n",
    "\n\n",
    "  ",
    "\t",
    "\u{a0}",
    "🙂",
    "ß",
    "ǆ",
    "é",
    "iPhone",
    "eBay",
    "main.rs",
    "-",
    "…",
];

pub fn made(n: usize, random: &mut Random) -> Vec<String> {
    (0..n)
        .map(|_| {
            let mut text = String::new();
            for _ in 0..1 + random.below(14) {
                text.push_str(random.pick(PIECES));
                if !random.one_in(6) {
                    text.push(' ');
                }
            }
            text
        })
        .collect()
}

/// The texts of the tests that format a dictation.
pub fn tests() -> Vec<String> {
    [
        include_str!("../../../../crates/inflect-text/tests/casual_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/clean_and_format_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/pipeline_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/spoken_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/spoken_figures_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/prompts_and_accept_tests.rs"),
    ]
    .into_iter()
    .flat_map(strings)
    .collect()
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut all = tests();
    all.extend(texts::fixtures());
    let mut all = texts::with_changed_copies(all, 20_000, &mut random);
    all.extend(module.literals().iter().cloned());
    all.extend(made(60_000, &mut random));
    for (name, modes) in [
        ("clean", &["clean", "prompt", "raw"][..]),
        ("professional", &["professional", "custom"][..]),
        ("casual", &["casual"][..]),
    ] {
        let said: Vec<Said> = all
            .iter()
            .map(|text| Said {
                text: text.clone(),
                mode: if random.one_in(10) {
                    (*random.pick(modes)).to_owned()
                } else {
                    modes[0].to_owned()
                },
                formatting: (*random.mostly(&["smart", "plain"], &["foreign"])).to_owned(),
                entries: if name == "casual" && random.one_in(4) {
                    vocabulary_for(text, &mut random)
                } else {
                    Vec::new()
                },
            })
            .collect();
        module.case(name, said, |said| {
            format_for(
                &said.text,
                &mode(&said.mode),
                formatting(&said.formatting),
                &VocabMatcher::compile(&said.entries),
            )
            .unwrap()
        });
    }
    module.case("asks", all.iter().cloned(), |text| asks(text));
    module.case("ensure_end_punctuation", all, |text| {
        ensure_end_punctuation(text, Formatting::Smart)
    });
}
