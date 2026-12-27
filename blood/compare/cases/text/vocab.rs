use crate::table::Module;
use crate::texts::{self, Random};

use inflect_core::{ScreenText, VocabEntry, VocabId, VocabSource};
use open_text::known_names::write_names;
use open_text::nearby::Nearby;
use open_text::vocab::{VocabMatcher, vocabulary_hints};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Said {
    pub entries: Vec<VocabEntry>,
    pub text: String,
    /// Words the speaker spelled out, or words put back and the terms that are not written for them.
    pub words: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Large {
    entries: Vec<VocabEntry>,
    texts: Vec<String>,
}

#[derive(Serialize)]
struct Written {
    text: String,
    ids: Vec<String>,
}

/// The strings in a Rust file, for tests that a module's own source has not.
pub fn strings(source: &str) -> Vec<String> {
    // A string of these files has no quotation mark that is not escaped, and none is raw. The
    // mark as a character opens none.
    let mut found = Vec::new();
    let source = source.replace("'\"'", "");
    let mut rest = source.as_str();
    while let Some(start) = rest.find('"') {
        let mut end = start + 1;
        while !rest[end..].starts_with('"') {
            end += if rest[end..].starts_with('\\') { 2 } else { 1 };
            while !rest.is_char_boundary(end) {
                end += 1;
            }
        }
        if let Ok(syn::Lit::Str(text)) = syn::parse_str(&rest[start..=end]) {
            found.push(text.value());
        }
        rest = &rest[end + 1..];
    }
    found
}

#[derive(Serialize)]
struct Shown {
    text: Option<String>,
    shown: Vec<bool>,
}

/// Every string in the tests of the crate that have a vocabulary.
pub fn tests() -> Vec<String> {
    let sources = [
        include_str!("../../../../crates/inflect-text/tests/vocab_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/sound_alike_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/learn_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/noticed_corrections.rs"),
        include_str!("../../../../crates/inflect-text/tests/words_kept_tests.rs"),
    ];
    let mut found: Vec<String> = sources.into_iter().flat_map(strings).collect();
    let mut seen = std::collections::HashSet::new();
    found.retain(|text| seen.insert(text.clone()));
    found
}

fn entry(term: &str, heard_as: &[&str], in_names: &[&str]) -> VocabEntry {
    let owned = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
    VocabEntry {
        id: VocabId::new(term),
        term: term.to_owned(),
        heard_as: owned(heard_as),
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: owned(in_names),
    }
}

const TERMS: &[(&str, &[&str], &[&str])] = &[
    ("NoteSector", &["note secret"], &[]),
    ("NoteSector Pro", &["note secret pro", "note secrets"], &[]),
    ("Claude", &["cloud", "clawed"], &["clawed"]),
    ("Claude", &["cloud"], &[]),
    ("Zecret", &["secret"], &[]),
    ("C++", &["see plus plus"], &[]),
    ("C#", &[], &[]),
    (".NET", &[], &[]),
    ("Next.js", &["next js"], &[]),
    (
        "Grok",
        &["rock", "crock"],
        &["rock four", "crock", "the rock"],
    ),
    ("Marc", &["mark"], &["mark"]),
    ("Rhys", &["rice", "Reese"], &["rice"]),
    ("Kubernetes", &[], &[]),
    ("Anthropic", &[], &[]),
    ("FastAPI", &["fast a p i"], &[]),
    ("Tobiah Lindqvist", &[], &[]),
    ("Vexera", &["vex era"], &[]),
    ("Quorbit", &[], &[]),
    ("NoteHarbor", &[], &[]),
    ("T3 Code", &[], &[]),
    ("Kasimir Dolan", &[], &[]),
    ("Isa", &["is a"], &[]),
    ("Ian", &[], &[]),
    ("Zoë Müller", &["zoe miller", "zoe"], &[]),
    ("Straße", &[], &[]),
    ("npm", &[], &[]),
    ("Penn", &[], &[]),
    ("Versal Labs", &["versal"], &[]),
    ("Dietrich-Boxes", &["dietrich’s"], &[]),
    ("  ", &["x"], &[]),
    ("...", &[], &[]),
    ("CellCo", &["cell"], &["cell"]),
];

/// `word` as somebody would misspell it, or as it could be written as a name.
pub fn other_spelling(word: &str, random: &mut Random) -> String {
    let mut chars: Vec<char> = word.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let at = random.below(chars.len());
    match random.below(9) {
        0 => {
            chars.remove(at);
        }
        1 => chars.insert(
            at,
            *random.pick(&['a', 'e', 'i', 'o', 'k', 's', 'h', 'n', 't']),
        ),
        2 => chars[at] = *random.pick(&['a', 'e', 'i', 'c', 'k', 'z', 'd', 'y', 'f']),
        3 if at + 1 < chars.len() => chars.swap(at, at + 1),
        4 => return word.to_uppercase(),
        5 => return word.to_lowercase(),
        6 => chars[at] = chars[at].to_uppercase().next().unwrap(),
        _ => {}
    }
    if let Some(first) = chars.first_mut() {
        *first = first.to_uppercase().next().unwrap();
    }
    chars.into_iter().collect()
}

/// A few terms, most of them for something that stands in `text` or sounds like it.
pub fn vocabulary_for(text: &str, random: &mut Random) -> Vec<VocabEntry> {
    let words: Vec<&str> = text.split(' ').collect();
    (0..random.below(5))
        .map(|n| {
            let mut one = if random.one_in(3) {
                let (term, heard, names) = *random.pick(TERMS);
                entry(term, heard, names)
            } else {
                let from = random.below(words.len());
                let to = (from + 1 + random.below(3)).min(words.len());
                let parts: Vec<String> = words[from..to]
                    .iter()
                    .map(|word| other_spelling(word, random))
                    .collect();
                let term = parts.join(random.pick(&["", "", " ", "-"]));
                let said = words[from..to].join(" ");
                let mut heard = Vec::new();
                let mut names = Vec::new();
                if random.one_in(3) {
                    heard.push(said.as_str());
                }
                let longer = words[from.saturating_sub(1)..(to + 1).min(words.len())].join(" ");
                if random.one_in(6) {
                    names.push(if random.one_in(2) {
                        said.as_str()
                    } else {
                        longer.as_str()
                    });
                }
                entry(&term, &heard, &names)
            };
            if random.one_in(3) {
                one.source = VocabSource::Learned;
            }
            one.enabled = !random.one_in(9);
            one.hits = random.below(4) as u32;
            one.id = VocabId::new(format!("{n}-{}", one.term));
            one
        })
        .collect()
}

/// `n` names of people, most of them two words.
fn people(n: usize, random: &mut Random) -> Vec<VocabEntry> {
    let names: Vec<&str> = include_str!("../../../../crates/inflect-text/data/peoples_names.txt")
        .lines()
        .collect();
    (0..n)
        .map(|_| {
            let mut parts = vec![other_spelling(random.pick(&names), random)];
            if !random.one_in(3) {
                parts.push(other_spelling(random.pick(&names), random));
            }
            let term = parts.join(random.pick(&[" ", " ", ""]));
            let heard = term.to_lowercase();
            let heard = other_spelling(&heard, random);
            entry(
                &term,
                if random.one_in(2) {
                    &[]
                } else {
                    std::slice::from_ref(&heard)
                }
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice(),
                &[],
            )
        })
        .collect()
}

fn written(result: open_text::vocab::VocabMatchResult) -> Written {
    Written {
        text: result.text,
        ids: result
            .matched_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut texts = module.literals().to_vec();
    texts.extend(tests());
    let mut all = texts::with_changed_copies(texts.clone(), 30_000, &mut random);
    all.extend(texts::fixtures());
    let said = |texts: &[String], random: &mut Random| -> Vec<Said> {
        texts
            .iter()
            .map(|text| {
                let entries = vocabulary_for(text, random);
                let mut words: Vec<String> = Vec::new();
                for _ in 0..random.below(3) {
                    let parts: Vec<&str> = text.split(' ').collect();
                    let word = parts[random.below(parts.len())];
                    words.push(word.to_lowercase());
                    words.push(entries.first().map_or_else(String::new, |e| e.term.clone()));
                }
                Said {
                    entries,
                    text: text.clone(),
                    words,
                }
            })
            .collect()
    };
    module.case("apply_with_hits", said(&all, &mut random), |said| {
        written(VocabMatcher::compile(&said.entries).apply_with_hits(&said.text))
    });
    let some: Vec<String> = all.iter().take(20_000).cloned().collect();
    module.case("keeping", said(&some, &mut random), |said| {
        let matcher = VocabMatcher::compile(&said.entries);
        written(matcher.apply_with_hits_keeping(&said.text, &said.words))
    });
    module.case("as_written", said(&some, &mut random), |said| {
        written(VocabMatcher::compile(&said.entries).apply_as_written(&said.text))
    });
    module.case("leaving", said(&some, &mut random), |said| {
        let pairs = said
            .words
            .chunks(2)
            .map(|pair| (pair[0].clone(), pair[1].clone()));
        VocabMatcher::compile(&said.entries)
            .leaving(pairs)
            .apply(&said.text)
    });
    module.case("reads", said(&some, &mut random), |said| {
        let matcher = VocabMatcher::compile(&said.entries);
        let words = said.text.split(' ').take(40);
        words
            .map(|word| {
                [
                    matcher.reads(word),
                    matcher.has_own_word(word),
                    matcher.has_term_word(word),
                ]
            })
            .collect::<Vec<_>>()
    });
    // Names nobody taught, beside words of the user's own.
    let names =
        texts::with_changed_copies(texts::literals("text.known_names"), 15_000, &mut random);
    module.case("write_names", said(&names, &mut random), |said| {
        write_names(&said.text, &VocabMatcher::compile(&said.entries))
    });

    // A window that shows words of its own, which no name may take.
    module.case("shown", said(&names, &mut random), |said| {
        let screen = ScreenText {
            pieces: said.words.clone(),
            ..ScreenText::default()
        };
        let matcher =
            VocabMatcher::compile(&said.entries).with_words_shown(&Nearby::new(Some(&screen), &[]));
        let shown: Vec<bool> = said
            .text
            .split(' ')
            .map(|word| matcher.is_shown(word))
            .collect();
        Shown {
            text: write_names(&said.text, &matcher),
            shown,
        }
    });
    let vocabularies: Vec<Vec<VocabEntry>> = (0..200)
        .map(|n| people(if n % 10 == 0 { 2_000 } else { n }, &mut random))
        .collect();
    module.case("hints", vocabularies.iter().cloned(), |entries| {
        vocabulary_hints(entries)
    });
    let sizes = |n: usize, random: &mut Random| -> Vec<Vec<VocabEntry>> {
        (0..20).map(|_| people(n, random)).collect()
    };
    for (name, n) in [
        ("compile_10", 10),
        ("compile_1000", 1_000),
        ("compile_10000", 10_000),
    ] {
        module.case(name, sizes(n, &mut random), |entries| {
            VocabMatcher::compile(entries).is_empty()
        });
    }
    // The time of these is that of 100 texts, with little of it for building the matcher.
    for (name, n) in [("texts_10", 10), ("texts_100", 100), ("texts_1000", 1_000)] {
        let large: Vec<Large> = (0..20)
            .map(|_| {
                let entries = people(n, &mut random);
                let texts = (0..100)
                    .map(|_| {
                        let mut text = random.pick(&texts).clone();
                        if random.one_in(2) {
                            let term = &random.pick(&entries).term;
                            text = format!("{text} {}", other_spelling(term, &mut random));
                        }
                        text
                    })
                    .collect();
                Large { entries, texts }
            })
            .collect();
        module.case(name, large, |large| {
            let matcher = VocabMatcher::compile(&large.entries);
            large
                .texts
                .iter()
                .map(|text| matcher.apply(text))
                .collect::<Vec<_>>()
        });
    }
}
