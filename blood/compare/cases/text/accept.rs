use crate::table::Module;
use crate::texts::Random;

use open_text::RejectReason;
use open_text::accept::has_added_markup;
use inflect_core::ModeKind;
use serde::{Deserialize, Serialize};

const REASONS: [RejectReason; 17] = [
    RejectReason::Empty,
    RejectReason::PreambleOrMeta,
    RejectReason::AnsweredInput,
    RejectReason::LengthDrift,
    RejectReason::ChangedNumbers,
    RejectReason::ChangedNegation,
    RejectReason::ChangedLiteral,
    RejectReason::LostLayout,
    RejectReason::ChangedListItem,
    RejectReason::DroppedName,
    RejectReason::DroppedContent,
    RejectReason::AddedContent,
    RejectReason::AddedMarkup,
    RejectReason::ChangedCertainty,
    RejectReason::ChangedActor,
    RejectReason::ChangedOrder,
    RejectReason::SelfCorrection,
];

/// A text and what somebody made of it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Edit {
    pub raw: String,
    pub wrote: String,
}

/// Every string in the tests of `inflect-text` that call this module or `request`, and in the source
/// of both, in the order they stand there: an edit follows the text it was made of.
pub fn test_texts() -> Vec<String> {
    fn strings(tokens: proc_macro2::TokenStream, found: &mut Vec<String>) {
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Group(group) => strings(group.stream(), found),
                proc_macro2::TokenTree::Literal(literal) => {
                    if let syn::Lit::Str(text) = syn::Lit::new(literal) {
                        found.push(text.value());
                    }
                }
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    for source in [
        include_str!("../../../../crates/inflect-text/tests/prompts_and_accept_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/prompt_style_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/prompt_meaning_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/prompt_format_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/prompt_cleanup_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/dictation_model_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/model_pieces_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/words_kept_tests.rs"),
        include_str!("../../../../crates/inflect-text/tests/taken_back_tests.rs"),
        include_str!("../../../../crates/inflect-text/src/accept/mod.rs"),
        include_str!("../../../../crates/inflect-text/src/accept/cuts.rs"),
        include_str!("../../../../crates/inflect-text/src/accept/dictation.rs"),
        include_str!("../../../../crates/inflect-text/src/accept/tidy.rs"),
        include_str!("../../../../crates/inflect-text/src/accept/prompt.rs"),
        include_str!("../../../../crates/inflect-text/src/request/mod.rs"),
        include_str!("../../../../crates/inflect-text/src/request/check.rs"),
        include_str!("../../../../crates/inflect-text/src/request/lines.rs"),
    ] {
        strings(source.parse().expect("Rust source"), &mut found);
    }
    found
}

/// What the rules of this module look for, put between the words of a text.
const SAID: &[&str] = &[
    "hey,", "Okay so", "um", "I think", "maybe", "can you please", "could you", "would you mind", "I was wondering if",
    "please", "you know,", "I mean", "no wait", "actually", "actually,", "so", "So", "So,", "First,", "second,",
    "I need two things.", "a few things:", "not", "never", "don't", "can't", "cannot", "won't", "shan't", "ain't", "let's",
    "Let’s", "it's", "It’s", "what's", "I'm", "I", "you", "she'd", "we'll", "they've", "only", "unless", "if", "or", "because",
    "but", "and", "the", "a", "twenty", "20", "1,000", "9:30", "4.5", "one", "3", "Kestrel", "`npm run dev`", "\"red door\"",
    "“left”", "src/app.ts", "useEffect", "--force", "/tmp/x", "snake_case", "robin@example.com", "really", "just", "like,",
    "right?", ", right?", "you know what I mean?", "be able to", "way", "whether", "is it", "What", "why does", "so it doesn't",
    "well", "now", "then", "check", "do you think you could", "go ahead and", "maybe look into", "Mrs.", "gonna", "stuff",
];

/// `text` as somebody else might have it: words gone, doubled, moved, traded and brought in, and
/// sentences joined and split.
pub fn edited(text: &str, times: usize, random: &mut Random) -> String {
    let mut words: Vec<String> = text.split(' ').map(str::to_owned).collect();
    for _ in 0..times {
        let at = random.below(words.len());
        match random.below(13) {
            0 | 1 => {
                let to = (at + 1 + random.below(3)).min(words.len());
                words.drain(at..to);
                if words.is_empty() {
                    words.push(String::new());
                }
            }
            2 => words.insert(at, words[at].clone()),
            3 => {
                let other = (at + 1 + random.below(4)) % words.len();
                words.swap(at, other);
            }
            4 | 5 => words.insert(at, (*random.pick(SAID)).to_owned()),
            6 => words[at] = (*random.pick(SAID)).to_owned(),
            7 => words[at] = words[at].trim_end_matches(['.', ',', '?', '!']).to_owned(),
            8 => words[at] += random.pick(&[".", ",", "?", "!", ";", ":", "s", "ing", "ed", "\n", "\n-", "\n2.", "\""]),
            9 => {
                let mut chars = words[at].chars();
                if let Some(first) = chars.next() {
                    let upper: String = first.to_uppercase().chain(chars).collect();
                    words[at] = upper;
                }
            }
            10 => words[at] = words[at].to_lowercase(),
            11 => words[at] = words[at].replace("'", "’"),
            _ => {
                let joined = words[at].trim_end_matches('.').to_owned() + random.pick(&[" and", ",", ", so", " but", ". So"]);
                words[at] = joined;
            }
        }
    }
    words.join(" ")
}

/// Texts and edits of them: the ones that stand side by side in the tests, `n` made from the tests
/// and a few from other texts.
pub fn edits(module: &Module, n: usize) -> Vec<Edit> {
    let texts = test_texts();
    let mut random = module.random();
    let edit = |raw: &str, wrote: &str| Edit { raw: raw.to_owned(), wrote: wrote.to_owned() };
    let mut all: Vec<Edit> = texts.iter().map(|text| edit(text, text)).collect();
    all.extend(texts.windows(2).flat_map(|pair| [edit(&pair[0], &pair[1]), edit(&pair[1], &pair[0])]));
    all.extend(texts.windows(3).map(|three| edit(&three[0], &three[2])));
    let long: Vec<&String> = texts.iter().filter(|text| text.contains(' ')).collect();
    let others = module.some_texts(n / 8);
    for at in 0..n {
        let from: &str = if at % 5 == 0 { random.pick(&others) } else { random.pick(&long) };
        let times = random.below(4);
        let raw = edited(from, times, &mut random);
        let times = 1 + random.below(4);
        let wrote = edited(&raw, times, &mut random);
        all.push(Edit { raw, wrote });
    }
    all
}

pub fn cases(module: &mut Module) {
    module.case("reasons", [0], |_: &u8| {
        REASONS.map(|reason| [reason.as_str(), reason.as_str_for_part()])
    });
    let mut random = module.random();
    let edits = module.some_texts(3_000).into_iter().map(|raw| {
        let mark = random.pick(&["```", "**", "*", "<strong>", "</strong>", ""]);
        Edit {
            wrote: format!("{mark}{raw}{mark}"),
            raw: if random.one_in(3) { format!("{mark}{raw}") } else { raw },
        }
    });
    module.case("has_added_markup", edits.collect::<Vec<_>>(), |edit| {
        has_added_markup(&edit.raw, &edit.wrote, &ModeKind::Clean)
    });
}
