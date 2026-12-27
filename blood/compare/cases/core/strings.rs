//! What Rust's `str` does with a set of characters or a closure.

use crate::table::Module;
use serde::{Deserialize, Serialize};

const SETS: &[&str] = &[
    ".",
    ",.;:!?",
    " ,",
    "\"”'’)]",
    "“‘(—",
    "aeiou",
    "é李ß.",
    "\n ",
];

#[derive(Serialize, Deserialize)]
struct Cut {
    text: String,
    set: String,
}

#[derive(Serialize)]
struct Lent {
    start: String,
    end: String,
    both: String,
    has: bool,
    starts: bool,
    ends: bool,
    after: Option<String>,
    before: Option<String>,
    find: Option<usize>,
    rfind: Option<usize>,
}

fn lent(cut: &Cut) -> Lent {
    let set: Vec<char> = cut.set.chars().collect();
    let (text, set) = (cut.text.as_str(), &set[..]);
    let owned = |part: &str| part.to_owned();
    Lent {
        start: owned(text.trim_start_matches(set)),
        end: owned(text.trim_end_matches(set)),
        both: owned(text.trim_matches(set)),
        has: text.contains(set),
        starts: text.starts_with(set),
        ends: text.ends_with(set),
        after: text.strip_prefix(&cut.set).map(owned),
        before: text.strip_suffix(&cut.set).map(owned),
        find: text.find(char::is_uppercase),
        rfind: text.rfind(char::is_uppercase),
    }
}

#[derive(Serialize)]
struct Shape {
    bare: String,
    first: String,
    starts_upper: bool,
    starts_lower: bool,
    inner_upper: bool,
    any: bool,
    all: bool,
}

#[derive(Serialize, Deserialize)]
struct Line {
    lines: Vec<String>,
    word: String,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut texts = module.texts();
    // Short ones with much around them.
    for _ in 0..40_000 {
        let part = |random: &mut crate::texts::Random| -> String {
            (0..random.below(4))
                .map(|_| {
                    let set: Vec<char> = random.pick(SETS).chars().collect();
                    *random.pick(&set)
                })
                .collect()
        };
        let word = random.pick(&["Né", "a b", "x", "", "iPhone", "李\u{3000}", "\u{a0}\u{b}q\u{1c}"]);
        texts.push(format!("{}{word}{}", part(&mut random), part(&mut random)));
    }
    let cuts = texts.iter().map(|text| Cut {
        text: text.clone(),
        set: (*random.pick(SETS)).to_owned(),
    });
    module.case("lent", cuts.collect::<Vec<_>>(), lent);
    module.case("shape", texts.iter().cloned(), |text| Shape {
        bare: text.trim_matches(|c: char| !c.is_alphanumeric()).to_owned(),
        first: text.split_whitespace().next().unwrap_or_default().to_owned(),
        starts_upper: text.starts_with(char::is_uppercase),
        starts_lower: text.starts_with(char::is_lowercase),
        inner_upper: text.chars().skip(1).any(char::is_uppercase),
        any: text.contains(char::is_numeric),
        all: text.chars().all(char::is_alphanumeric),
    });
    module.case("straight", texts.iter().cloned(), |text| text.replace('’', "'"));
    module.case("words", texts.iter().cloned(), |text| {
        text.split_whitespace().map(str::to_owned).collect::<Vec<_>>()
    });
    module.case("whole_lines", texts, |text| {
        text.split_inclusive('\n').map(str::to_owned).collect::<Vec<_>>()
    });
    let mut random = module.random();
    let words = ["a", "ab", "abc", "b", "ba", "bab", "c", "cc", "z", "é", "éa"];
    let lists = (0..60_000).map(|_| Line {
        lines: words.iter().filter(|_| random.one_in(2)).map(|&w| w.to_owned()).collect(),
        word: random.pick(&["", "a", "ab", "abc", "abcd", "b", "ba", "bab", "c", "cc", "ccc", "é", "z", "zz", "a\nab", "\n"]).to_string(),
    });
    module.case("has_line", lists.collect::<Vec<_>>(), |list| {
        !list.word.is_empty() && list.lines.contains(&list.word)
    });
}
