use crate::table::Module;
use crate::texts::with_changed_copies;

use inflect_core::ModeKind;
use open_text::fillers::{
    Depth, NUMBER_WORDS, drops_a_foreign_not, drops_a_hesitation_word, drops_a_named_word,
    from_speech, is_function_stutter_word, is_hesitation_word, is_leading_discourse_opener,
    is_mention_word, is_plain_action, is_safe_comma_content_opener, is_subordinate_opener_word,
    opens_with_a_verb, starts_subordinate_clause, waits_for_a_clause,
};
use proc_macro2::{TokenStream, TokenTree};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Serialize, Deserialize)]
pub struct Beside {
    pub word: String,
    pub next: String,
    pub after: String,
}

/// Three words in a row, mostly ones the rules of `fillers` know.
pub fn beside(module: &Module, many: usize) -> Vec<Beside> {
    let words = words(module);
    let mut random = module.random();
    let mut one = || random.pick(&words).clone();
    (0..many)
        .map(|_| Beside {
            word: one(),
            next: one(),
            after: one(),
        })
        .collect()
}

/// Every word in the source of `fillers`, in lower case, and "" for none.
pub fn words(module: &Module) -> Vec<String> {
    let mut words: Vec<String> = module
        .literals()
        .iter()
        .chain(&crate::texts::literals("text.fillers"))
        .flat_map(|text| text.split_whitespace().map(str::to_lowercase))
        .chain([String::new()])
        .collect();
    words.sort_unstable();
    words.dedup();
    words
}

/// Every string in the tests of `inflect-text`, and both sides of their tables: what the rules are
/// held to stands there, and not beside the rules.
pub fn tested() -> Vec<String> {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/inflect-text/tests");
    let mut found: Vec<String> = ["disfluencies.txt", "edits.txt"]
        .iter()
        .flat_map(|name| {
            let table = std::fs::read_to_string(tests.join("data").join(name)).unwrap();
            table
                .split(['\n', '|'])
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut files: Vec<_> = std::fs::read_dir(&tests)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|end| end == "rs"))
        .collect();
    files.sort();
    for file in files {
        let source = std::fs::read_to_string(file).unwrap();
        strings(source.parse().expect("Rust source"), &mut found);
    }
    // The examples in the comments of the rules: there is one for nearly every branch.
    let rules = tests.join("../src");
    for name in [
        "fillers.rs",
        "fillers/asides.rs",
        "fillers/commas.rs",
        "fillers/like.rs",
        "fillers/marks.rs",
        "fillers/repeats.rs",
        "fillers/restarts.rs",
        "fillers/second_try.rs",
        "fillers/taken_back.rs",
        "fillers/taken_back/cues.rs",
        "fillers/taken_back/doubt.rs",
        "fillers/taken_back/things.rs",
    ] {
        let source = std::fs::read_to_string(rules.join(name)).unwrap();
        let comments: Vec<&str> = source
            .lines()
            .filter_map(|line| line.trim_start().strip_prefix("//"))
            .map(|line| line.trim_start_matches(['/', '!', ' ']))
            .collect();
        found.extend(
            comments
                .join(" ")
                .split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_owned),
        );
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn strings(tokens: TokenStream, found: &mut Vec<String>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => strings(group.stream(), found),
            TokenTree::Literal(literal) => {
                if let syn::Lit::Str(text) = syn::Lit::new(literal) {
                    found.push(text.value());
                }
            }
            _ => {}
        }
    }
}

/// `texts()` of the module, the tests, and `n` changed copies of those.
pub fn dictations(module: &Module, n: usize) -> Vec<String> {
    let mut all = module.texts();
    all.extend(with_changed_copies(tested(), n, &mut module.random()));
    all
}

#[derive(Serialize, Deserialize)]
pub struct Edit {
    pub said: String,
    pub wrote: String,
}

/// Dictations with a word of the rules put in here and there, each beside a copy that lost words.
pub fn edits(module: &Module, n: usize) -> Vec<Edit> {
    let mut texts = tested();
    texts.extend(module.some_texts(1_000));
    texts.retain(|text| text.len() < 2_000);
    let known = words(module);
    let named = [
        "word um",
        "say like",
        "word like",
        "not",
        "nicht",
        "não",
        "um",
        "uh",
        "er",
    ];
    let mut random = module.random();
    (0..n)
        .map(|_| {
            let text = random.pick(&texts).clone();
            let mut said: Vec<&str> = text.split(' ').collect();
            for _ in 0..random.below(3) {
                let at = random.below(said.len() + 1);
                said.insert(at, random.pick(&known));
            }
            if random.one_in(2) {
                let at = random.below(said.len() + 1);
                said.insert(at, random.pick(&named));
            }
            let mut wrote = said.clone();
            for _ in 0..random.below(4) {
                if !wrote.is_empty() {
                    wrote.remove(random.below(wrote.len()));
                }
            }
            let (said, wrote) = (said.join(" "), wrote.join(" "));
            if random.one_in(8) {
                Edit {
                    said: wrote,
                    wrote: said,
                }
            } else {
                Edit { said, wrote }
            }
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
struct Speech {
    text: String,
    depth: u8,
}

/// Every dictation at one depth or another, and more with fillers, pauses and words said twice put
/// into them.
fn speech(module: &Module) -> Vec<Speech> {
    let mut random = module.random();
    let mut texts = dictations(module, 20_000);
    let said = tested();
    let put = [
        "um,",
        "uh",
        ", um,",
        "like",
        "like,",
        ", like,",
        "you know,",
        ", you know,",
        "I mean,",
        "kind of",
        "basically,",
        ", basically,",
        "honestly",
        "yeah,",
        "or whatever",
        "right?",
        ",",
        ".",
        "-",
        "the",
        "the,",
        "I",
        "I,",
        "we",
        "it's",
        "to",
        "and",
        "is",
        "a",
        "no",
        "just",
    ];
    for _ in 0..60_000 {
        let text = random.pick(&said).clone();
        let mut words: Vec<&str> = text.split(' ').collect();
        if words.len() > 80 {
            continue;
        }
        for _ in 0..=random.below(3) {
            let at = random.below(words.len() + 1);
            if random.one_in(3) {
                // A stretch said again, with a pause between or without.
                let to = (at + 1 + random.below(4)).min(words.len());
                let again: Vec<&str> = words[at..to].to_vec();
                if random.one_in(2) {
                    words.insert(to, random.pick(&[",", "um,", "uh", "the", "I"]));
                }
                words.splice(at..at, again);
            } else {
                words.insert(at, random.pick(&put));
            }
        }
        texts.push(words.join(" ").replace(" ,", ","));
    }
    texts
        .into_iter()
        .map(|text| Speech {
            text,
            depth: random.below(3) as u8,
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    module.case("from_speech", speech(module), |i| {
        let depth = [Depth::Tone, Depth::Light, Depth::Deep][usize::from(i.depth)];
        from_speech(&i.text, depth).unwrap()
    });
    module.case("named_word", edits(module, 60_000), |i| {
        drops_a_named_word(&i.said, &i.wrote)
    });
    module.case("foreign_not", edits(module, 60_000), |i| {
        drops_a_foreign_not(&i.said, &i.wrote)
    });
    module.case("hesitation", edits(module, 60_000), |i| {
        drops_a_hesitation_word(&i.said, &i.wrote)
    });
    let mut all = words(module);
    all.extend(crate::text_learn_ordinary::words(module));
    module.case("one", all, |word| {
        [
            is_hesitation_word(word),
            is_mention_word(word),
            is_plain_action(word),
            is_function_stutter_word(word),
            is_leading_discourse_opener(word),
            is_safe_comma_content_opener(word),
            is_subordinate_opener_word(word),
            waits_for_a_clause(word),
            NUMBER_WORDS.contains(&word.as_str()),
        ]
    });
    module.case("two", beside(module, 400_000), |i| {
        let after = Some(i.next.as_str()).filter(|word| !word.is_empty());
        [
            opens_with_a_verb(&i.word, after),
            starts_subordinate_clause(&i.word, after),
        ]
    });
    module.case("depth", [0], |_: &u8| {
        let custom = ModeKind::Custom {
            instructions: String::new(),
        };
        [
            ModeKind::Raw,
            ModeKind::Clean,
            ModeKind::Professional,
            custom,
            ModeKind::Casual,
            ModeKind::Prompt,
        ]
        .map(|kind| match Depth::of(&kind) {
            Depth::Tone => 0,
            Depth::Light => 1,
            Depth::Deep => 2,
        })
    });
}
