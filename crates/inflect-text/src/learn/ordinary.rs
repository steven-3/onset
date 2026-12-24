//! Which words are ordinary English. A name learned for one of them must not replace it
//! everywhere: "mark the date" stays, whoever Marc is.

use crate::common_words::is_common_english_word;

/// Sorted, one word a line. `data/README.md` says where it comes from.
const ORDINARY: &str = include_str!("../../data/ordinary_words.txt");

/// The ones of them people say every day. Sorted.
const EVERYDAY: &str = include_str!("../../data/everyday_words.txt");

/// Names everybody knows, in lower case: people, places, companies. Sorted.
const KNOWN_NAMES: &str = include_str!("../../data/known_names.txt");

/// More first names and surnames, in lower case. Sorted.
const PEOPLES_NAMES: &str = include_str!("../../data/peoples_names.txt");

/// Whether people say `word`, in lower case, every day. "clawed" is ordinary too, but whoever has
/// once written "Claude" for it means that nearly every time.
pub(crate) fn is_everyday(word: &str) -> bool {
    is_common_english_word(word) || in_lines(EVERYDAY, word)
}

/// Whether `word`, in lower case, is a name every recognizer knows, so one it wrote was said.
pub(crate) fn is_known_name(word: &str) -> bool {
    in_lines(KNOWN_NAMES, word)
}

/// Whether people are called `word`, in lower case, or it is a name everybody knows.
pub(crate) fn is_somebodys_name(word: &str) -> bool {
    in_lines(PEOPLES_NAMES, word) || is_known_name(word)
}

/// Whether `word`, in lower case, is an ordinary English word or a common form of one.
pub(crate) fn is_ordinary(word: &str) -> bool {
    if listed(word) {
        return true;
    }
    ENDINGS.iter().any(|(ending, put_back)| {
        word.strip_suffix(ending).is_some_and(|stem| {
            stem.len() >= 3
                && put_back.iter().any(|rest| match *rest {
                    "" => listed(stem),
                    rest => listed(&format!("{stem}{rest}")),
                })
        })
    })
}

/// Endings a word list leaves out for the rarer words, and what stood there before.
const ENDINGS: &[(&str, &[&str])] = &[
    ("s", &[""]),
    ("es", &[""]),
    ("ies", &["y"]),
    ("ed", &["", "e"]),
    ("ing", &["", "e"]),
    ("ly", &[""]),
    ("ily", &["y"]),
    ("ness", &[""]),
    ("iness", &["y"]),
];

fn listed(word: &str) -> bool {
    is_common_english_word(word) || in_lines(ORDINARY, word)
}

/// Whether the sorted lines of `lines` hold `word`.
fn in_lines(lines: &str, word: &str) -> bool {
    if word.is_empty() || !word.bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    let bytes = lines.as_bytes();
    let (mut low, mut high) = (0, bytes.len());
    while low < high {
        let middle = low + (high - low) / 2;
        let start = bytes[..middle]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |at| at + 1);
        let end = bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |at| start + at);
        match bytes[start..end].cmp(word.as_bytes()) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => low = end + 1,
            std::cmp::Ordering::Greater => high = start,
        }
    }
    false
}

/// Words that hold a sentence together. No name is ever learned for one, because no context
/// tells "will" from "Will" often enough.
pub(crate) fn is_function_word(word: &str) -> bool {
    word.len() == 1 || FUNCTION_WORDS.binary_search(&word).is_ok()
}

const FUNCTION_WORDS: &[&str] = &[
    "about",
    "after",
    "again",
    "all",
    "also",
    "am",
    "an",
    "and",
    "another",
    "any",
    "are",
    "as",
    "at",
    "be",
    "because",
    "been",
    "before",
    "being",
    "both",
    "but",
    "by",
    "can",
    "could",
    "did",
    "do",
    "does",
    "done",
    "down",
    "each",
    "either",
    "else",
    "ever",
    "every",
    "few",
    "for",
    "from",
    "get",
    "go",
    "got",
    "had",
    "has",
    "have",
    "he",
    "hello",
    "her",
    "here",
    "hers",
    "hey",
    "hi",
    "him",
    "his",
    "how",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "just",
    "less",
    "like",
    "many",
    "may",
    "maybe",
    "me",
    "might",
    "mine",
    "more",
    "most",
    "much",
    "must",
    "my",
    "never",
    "new",
    "no",
    "nor",
    "not",
    "now",
    "of",
    "off",
    "oh",
    "ok",
    "okay",
    "on",
    "once",
    "one",
    "only",
    "or",
    "other",
    "our",
    "out",
    "over",
    "own",
    "please",
    "right",
    "same",
    "shall",
    "she",
    "should",
    "so",
    "some",
    "still",
    "such",
    "sure",
    "than",
    "thanks",
    "that",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "this",
    "those",
    "to",
    "today",
    "tomorrow",
    "too",
    "two",
    "under",
    "until",
    "up",
    "us",
    "very",
    "was",
    "we",
    "well",
    "were",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "whom",
    "whose",
    "why",
    "will",
    "with",
    "without",
    "would",
    "yes",
    "yesterday",
    "yet",
    "you",
    "your",
    "yours",
];

/// The words of `phrase` in lower case, without apostrophes: "Hal's co-op" is "hals", "co", "op".
pub(crate) fn plain_words(phrase: &str) -> Vec<String> {
    phrase
        .split(|c: char| c.is_whitespace() || c == '-')
        .map(|word| {
            word.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|word| !word.is_empty())
        .collect()
}

/// Whether every word of `phrase` is ordinary, or its letters are one ordinary word written apart
/// or with a hyphen ("every day", "e-mail").
pub(crate) fn is_ordinary_phrase(phrase: &str) -> bool {
    let words = plain_words(phrase);
    !words.is_empty()
        && (words.iter().all(|w| w.len() == 1 || is_ordinary(w)) || is_ordinary(&words.concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_sorted_for_binary_search() {
        assert!(FUNCTION_WORDS.windows(2).all(|pair| pair[0] < pair[1]));
        let names: Vec<&str> = KNOWN_NAMES.lines().collect();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
        let words: Vec<&str> = ORDINARY.lines().collect();
        assert!(words.len() > 20_000);
        assert!(words.windows(2).all(|pair| pair[0] < pair[1]));
        for lines in [EVERYDAY, KNOWN_NAMES, PEOPLES_NAMES] {
            let words: Vec<&str> = lines.lines().collect();
            assert!(words.len() > 1_000 && words.windows(2).all(|pair| pair[0] < pair[1]));
        }
    }

    #[test]
    fn every_line_is_found_and_nothing_between_them() {
        for word in ORDINARY.lines().step_by(97) {
            assert!(in_lines(ORDINARY, word), "{word}");
            assert!(!in_lines(ORDINARY, &format!("{word}qq")), "{word}qq");
        }
        let (first, last) = (ORDINARY.lines().next(), ORDINARY.lines().last());
        assert!(in_lines(ORDINARY, first.unwrap()) && in_lines(ORDINARY, last.unwrap()));
        assert!(
            !in_lines(ORDINARY, "") && !in_lines(ORDINARY, "zzzz") && !in_lines(ORDINARY, "aaaa")
        );
    }

    #[test]
    fn words_are_ordinary_and_names_are_not() {
        for word in [
            "mark", "name", "cloud", "rice", "receive", "colour", "walked", "servers", "clumsily",
            "tidiness", "baking",
        ] {
            assert!(is_ordinary(word), "{word}");
        }
        for word in [
            "kaitlyn", "katelyn", "marc", "priya", "john", "kubectl", "recieve", "ripgrep",
        ] {
            assert!(!is_ordinary(word), "{word}");
        }
        assert!(is_everyday("cloud") && !is_everyday("clawed"));
        assert!(is_known_name("travis") && !is_known_name("rock") && !is_known_name("vercel"));
        assert!(is_somebodys_name("quinn") && is_somebodys_name("travis"));
        assert!(!is_somebodys_name("vercel") && !is_known_name("quinn"));
        assert!(is_ordinary_phrase("every day") && is_ordinary_phrase("e-mail"));
        assert!(is_ordinary_phrase("it's") && !is_ordinary_phrase("cube netties"));
    }
}
