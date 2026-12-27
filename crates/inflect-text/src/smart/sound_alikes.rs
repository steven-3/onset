//! Words that sound the same ("sell", "cell"). A recognizer sometimes writes the wrong one, most
//! often the common one for the rare one and at the start of a sentence, before it heard what
//! would have told them apart. The words around it often do tell them apart, and then the right
//! one is written.
//!
//! A small network reads the words around the place, six on each side by their place and ten more
//! on each side as a heap, and says how well each word of the group fits. The word changes only
//! when another one fits better by [`SURE`]. In doubt it stays. The network is made by
//! `scripts/sound-alikes` and runs in a few hundredths of a millisecond a word.
//!
//! Words of software that sound nearly like an ordinary one ("commit", "comet") are decided by the
//! patterns in `software.rs`, under the same conditions.

mod network;
mod software;
mod swaps;
mod words;

use super::words::{Word, split};
use inflect_core::CodePlace;
use swaps::SWAPS;
use words::WORDS;

/// How much better another word must fit, as the logarithm of the odds. For a word that is more
/// common than the other one it is more, by half the logarithm of how much more common. At 4 it
/// broke nearly four times as many right words in ordinary text and fixed a quarter more wrong ones.
const SURE: f32 = 6.0;

/// In a sentence with one of these, the speaker may be talking about the words themselves.
const ABOUT_WORDS: &[&str] = &[
    "homophone",
    "homophones",
    "letter",
    "letters",
    "pronounced",
    "pun",
    "rhyme",
    "rhymes",
    "spell",
    "spelled",
    "spelling",
    "spells",
    "spelt",
    "typo",
    "word",
    "words",
];

/// Words beside a name in code, a file name or an address that is read out: "sell dot txt".
const PART_OF_A_NAME: &[&str] = &[
    "backslash",
    "colon",
    "dot",
    "hashtag",
    "hyphen",
    "slash",
    "underscore",
];

/// What stands between two words that are set against each other: "cell or sell".
const SETS_AGAINST: &[&str] = &[
    ",", "and", "as", "in", "instead", "is", "not", "of", "or", "than", "the", "to", "versus",
    "vs", "with",
];

/// `text` with each word that sounds like the one meant written as the one meant. A word `keep`
/// names stays, whatever stands around it.
pub(super) fn right_words(
    text: &str,
    place: CodePlace,
    keep: impl Fn(&str) -> bool,
) -> Option<String> {
    let may_be_another = |word: &str| swaps(word).is_some() || software::may_be(word);
    if !text
        .split_whitespace()
        .any(|chunk| may_be_another(chunk.trim_matches(|c: char| !c.is_alphanumeric())))
    {
        return None;
    }
    let words = split(text);
    let tokens = tokens(&words, &["um", "uh"]);
    // Nobody has decided yet whether a "like" is filler, so a word changes only if it would with
    // the "like" and without.
    let without_like = words
        .iter()
        .any(|word| word.is("like"))
        .then(|| self::tokens(&words, &["um", "uh", "like"]));
    let mut out = String::new();
    let mut written = 0;
    let mut in_quote = false;
    for (at, token) in tokens.iter().enumerate() {
        let Some(word) = token.word.map(|word| &words[word]) else {
            continue;
        };
        let quoted = in_quote;
        in_quote ^= (quotes(word.lead) + quotes(word.trail)) % 2 == 1;
        if quoted
            || !may_be_another(word.core)
            || !may_change(&words, &tokens, at)
            || keep(word.core)
        {
            continue;
        }
        let Some(right) = meant(&tokens, at, place) else {
            continue;
        };
        // "The difference between a tale and a tail": both were said, so both were heard right.
        let (from, to) = sentence(&tokens, at);
        if tokens[from..to].iter().any(|token| token.text == right) {
            continue;
        }
        if let Some(tokens) = &without_like {
            let at = tokens.iter().position(|other| other.word == token.word);
            if at.and_then(|at| meant(tokens, at, place)) != Some(right) {
                continue;
            }
        }
        let from = word.core.as_ptr() as usize - text.as_ptr() as usize;
        out.push_str(&text[written..from]);
        if word.starts_upper() {
            super::words::push_capitalized(&mut out, right);
        } else {
            out.push_str(right);
        }
        written = from + word.core.len();
    }
    if written == 0 {
        return None;
    }
    out.push_str(&text[written..]);
    Some(out)
}

/// The swaps `word` is written for, if there are any.
fn swaps(word: &str) -> Option<&'static [(&'static str, &'static str)]> {
    // The longest word of the list has eleven letters.
    let mut lower = [0u8; 11];
    let lower = lower.get_mut(..word.len())?;
    lower.copy_from_slice(word.as_bytes());
    lower.make_ascii_lowercase();
    let from = SWAPS.partition_point(|(written, _)| written.as_bytes() < &*lower);
    let count = SWAPS[from..]
        .iter()
        .take_while(|(written, _)| written.as_bytes() == &*lower)
        .count();
    (count > 0).then(|| &SWAPS[from..from + count])
}

/// Where `word` stands in `WORDS`.
fn find(word: &str) -> Option<usize> {
    WORDS
        .binary_search_by(|(known, ..)| (*known).cmp(word))
        .ok()
}

/// A word in lower case, or a pause (",") or sentence end (".") after one.
struct Token {
    text: String,
    /// Which word it is, for a word.
    word: Option<usize>,
    /// Written with a capital inside a sentence.
    name: bool,
}

fn tokens(words: &[Word<'_>], filler: &[&str]) -> Vec<Token> {
    let mut tokens = Vec::with_capacity(words.len() + words.len() / 4);
    for (at, word) in words.iter().enumerate() {
        if word.starts_line() && tokens.last().is_some_and(|last: &Token| last.text != ".") {
            tokens.push(Token::mark("."));
        }
        if !word.core.contains(char::is_alphanumeric) {
            continue;
        }
        // Filler says nothing about the words beside it.
        if word.is_any(filler) {
            continue;
        }
        let text = if word.core.contains(char::is_numeric) {
            "#".to_owned()
        } else {
            word.core.to_lowercase().replace('\u{2019}', "'")
        };
        let name = word.starts_upper() && tokens.last().is_some_and(|last| last.text != ".");
        tokens.push(Token {
            text,
            word: Some(at),
            name,
        });
        if word.ends_sentence() {
            tokens.push(Token::mark("."));
        } else if word.ends_clause() {
            tokens.push(Token::mark(","));
        }
    }
    tokens
}

impl Token {
    fn mark(mark: &str) -> Self {
        Self {
            text: mark.to_owned(),
            word: None,
            name: false,
        }
    }
}

fn quotes(marks: &str) -> usize {
    marks.matches(['"', '\u{201C}', '\u{201D}', '`']).count()
}

/// Whether the word is an ordinary word of the sentence: no name, nothing quoted, no part of code
/// or a file name, and no word somebody talks about.
fn may_change(words: &[Word<'_>], tokens: &[Token], at: usize) -> bool {
    let Some(index) = tokens[at].word else {
        return false;
    };
    let word = &words[index];
    let plain = |marks: &str, allowed: &[char]| marks.chars().all(|c| allowed.contains(&c));
    if !plain(word.lead, &['(']) || !plain(word.trail, &['.', ',', '?', '!', ';', ':', ')', '…'])
    {
        return false;
    }
    let starts = at == 0 || tokens[at - 1].text == ".";
    if word.starts_upper() {
        // "Cash App", and "Mark Sell" too.
        let next = words
            .get(index + 1)
            .filter(|_| !word.ends_clause())
            .is_some_and(|next| next.starts_upper() && !is_i(next.core));
        let rest_is_lower = !word.core.chars().skip(1).any(char::is_uppercase);
        if !starts || next || !rest_is_lower {
            return false;
        }
    }
    let beside = [at.checked_sub(1), Some(at + 1)];
    if beside
        .into_iter()
        .flatten()
        .filter_map(|at| tokens.get(at))
        .any(|token| PART_OF_A_NAME.contains(&token.text.as_str()))
    {
        return false;
    }
    let (from, to) = sentence(tokens, at);
    let mut letters = 0;
    for pair in from..to {
        let text = tokens[pair].text.as_str();
        letters += usize::from(text.len() == 1 && !matches!(text, "a" | "i" | "," | "#"));
        let as_in = text == "as" && tokens.get(pair + 1).is_some_and(|next| next.text == "in");
        if as_in || letters > 2 || ABOUT_WORDS.contains(&text) {
            return false;
        }
    }
    true
}

fn is_i(word: &str) -> bool {
    word == "I" || word.starts_with("I'") || word.starts_with("I\u{2019}")
}

/// The tokens of the sentence around `at`, without its end.
fn sentence(tokens: &[Token], at: usize) -> (usize, usize) {
    let from = tokens[..at].iter().rposition(|t| t.text == ".");
    let to = tokens[at..].iter().position(|t| t.text == ".");
    (
        from.map_or(0, |from| from + 1),
        to.map_or(tokens.len(), |to| at + to),
    )
}

/// Another word of the group stands near, set against this one: "cell or sell", "their, not there".
fn set_against(tokens: &[Token], at: usize, others: &[u16]) -> bool {
    let is_other = |text: &str| {
        others
            .iter()
            .any(|&other| WORDS[usize::from(other)].0 == text)
    };
    let mut before = tokens[..at].iter().rev().take(4);
    let mut after = tokens[at + 1..].iter().take(4);
    let meets = |side: &mut dyn Iterator<Item = &Token>| {
        for token in side {
            if is_other(&token.text) {
                return true;
            }
            if !SETS_AGAINST.contains(&token.text.as_str()) {
                return false;
            }
        }
        false
    };
    meets(&mut before) || meets(&mut after)
}

/// The word that was meant, when it is another one than the word at `at`.
fn meant(tokens: &[Token], at: usize, place: CodePlace) -> Option<&'static str> {
    sounds_the_same(tokens, at).or_else(|| software::meant(tokens, at, place))
}

/// The word that sounds the same and fits better.
fn sounds_the_same(tokens: &[Token], at: usize) -> Option<&'static str> {
    let written = tokens[at].text.as_str();
    let may_be = swaps(written)?;
    let word = find(written)?;
    let (_, common, others) = WORDS[word];
    if set_against(tokens, at, others) {
        return None;
    }
    let fits = network::Fits::at(tokens, at);
    let (other, fit) = others
        .iter()
        .map(|&other| (usize::from(other), fits.word(usize::from(other))))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let (right, other_common, _) = WORDS[other];
    let advantage = (common as f32 / other_common as f32).ln().max(0.0) / 2.0;
    let happens = may_be.iter().any(|(_, meant)| *meant == right);
    (happens && fit - fits.word(word) >= SURE + advantage).then_some(right)
}
