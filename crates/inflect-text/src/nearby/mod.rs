//! Words that are likely now: what the window in front shows, and other names somebody hands in.
//! When a dictation has something that sounds like one of them and cannot be right as it is, the
//! word from the screen goes there.
//!
//! The list is made for one dictation and dropped with it. It holds the user's screen, so it has no
//! `Debug` that shows it, and nothing here logs or keeps a word of it.

mod go_on;
mod pick;
mod place;
mod sound;

use crate::known_names::names_to_know;
use crate::learn::{is_ordinary, is_ordinary_phrase};
use crate::smart::looks_foreign;
pub use go_on::go_on;
use inflect_core::ScreenText;
pub(crate) use pick::Kind;
use pick::{Term, pick};
use sound::Phone;
pub(crate) use sound::number_words;
use std::collections::HashSet;
use std::sync::LazyLock;

/// The most names a recognizer listens for. In 1,246 clips a list of 50 wrote one of them for
/// another name that sounds like it, and longer ones did so more often.
const MAX_NAMES: usize = 50;
/// How many of them the window has room for, however many words the user taught Onset.
const ROOM_FOR_THE_WINDOW: usize = 20;
/// The most words of the window a language model is told.
const MAX_HINTS: usize = 60;

/// What a recognizer that hears names better when it knows them listens for: of the words the user
/// `taught` Onset, in their order, those that are names, then the names the window shows. A name
/// that is an ordinary word too ("Linear", "Corrections") is not among them: the recognizer knows
/// the word, and would write it for others that sound like it. Nor is one that nobody can say, with
/// a control character in it.
pub fn names_to_hear(taught: &[String], nearby: Option<&Nearby>) -> Vec<String> {
    let numbered = |name: &str| name.contains(|c: char| c.is_ascii_digit());
    let shown: Vec<String> = nearby.into_iter().flat_map(Nearby::names).collect();
    taught
        .iter()
        .filter(|name| !name.contains(char::is_control))
        .filter(|name| numbered(name) || !is_ordinary_phrase(name))
        .take(MAX_NAMES - shown.len().min(ROOM_FOR_THE_WINDOW))
        .cloned()
        .chain(shown)
        .take(MAX_NAMES)
        .collect()
}

#[derive(Default)]
pub struct Nearby {
    words: Vec<Likely>,
}

/// A word that is likely now, with the ways to say it.
struct Likely {
    term: Term,
    ways: Vec<Way>,
}

struct Way {
    phones: Vec<Phone>,
    /// The digits in it, which a text for it must not contradict.
    digits: String,
    /// The words it is said in: "use auth store".
    words: Vec<String>,
}

impl std::fmt::Debug for Nearby {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Nearby({} words)", self.words.len())
    }
}

impl Nearby {
    /// The words worth knowing of `screen`, and `names` that are likely without it
    /// ([`crate::names_to_know`]). A word has to sound more like one of those.
    pub fn new(screen: Option<&ScreenText>, names: &[String]) -> Self {
        let mut terms = Vec::new();
        if let Some(screen) = screen {
            let pieces = [screen.before_cursor.as_str(), screen.after_cursor.as_str()]
                .into_iter()
                .chain(screen.pieces.iter().map(String::as_str))
                .chain(screen.window_title.as_deref());
            terms = pick(pieces);
        }
        let shown: HashSet<String> = terms.iter().map(|t| t.text.to_lowercase()).collect();
        let unseen = names
            .iter()
            .filter(|name| !shown.contains(&name.to_lowercase()));
        terms.extend(unseen.map(|name| Term {
            text: name.clone(),
            kind: Kind::Known,
        }));
        let words = terms
            .into_iter()
            .map(|term| Likely {
                ways: ways_to_say(&term.text),
                term,
            })
            .filter(|likely| !likely.ways.is_empty())
            .collect();
        Self { words }
    }

    /// The names Onset knows without a window, for a dictation whose window was not read.
    pub fn without_a_window() -> &'static Self {
        static KNOWN: LazyLock<Nearby> =
            LazyLock::new(|| Nearby::new(None, &names_to_know::<&str>(&[])));
        &KNOWN
    }

    /// The words the window shows that are no ordinary ones, in lower case. No rule may take one
    /// of them for another name.
    pub(crate) fn shown_words(&self) -> Vec<String> {
        let shown = self.words.iter().filter(|w| w.kind() != Kind::Known);
        let mut words: Vec<String> = shown
            .flat_map(|w| w.text().split(' '))
            .map(str::to_lowercase)
            .filter(|word| !is_ordinary(word))
            .collect();
        words.sort_unstable();
        words.dedup();
        words
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// For a language model that is told how words are spelled, the most likely ones first.
    pub fn hints(&self) -> Vec<String> {
        let words = self.words.iter().take(MAX_HINTS);
        words.map(|w| w.term.text.clone()).collect()
    }

    /// The names the window shows, those nearest to the cursor first. Not what is said in other
    /// words than it is written in, like a file, and not a name with the number that only stands
    /// beside it ("Kaitlyn 10" in a chat).
    fn names(&self) -> impl Iterator<Item = String> {
        self.words
            .iter()
            .filter(|w| w.kind() == Kind::Name && !ends_in_a_count(w.text()))
            .map(|w| w.term.text.clone())
    }

    /// `text` with the words of the screen where it has something that sounds like them. `None`
    /// when nothing changes. `taught` says which words the user's own vocabulary has: those stay
    /// for it.
    /// Reads English, so a text in another language stays.
    pub fn put_right(&self, text: &str, taught: impl Fn(&str) -> bool) -> Option<String> {
        if self.is_empty() || looks_foreign(text) {
            return None;
        }
        place::put_right(text, &self.words, &taught)
    }
}

/// "Kaitlyn 10", not "Opus 5.6".
fn ends_in_a_count(name: &str) -> bool {
    let last = name.rsplit(' ').next().unwrap_or_default();
    last.bytes().all(|b| b.is_ascii_digit())
}

/// The words `term` is said in, for each way to say it.
fn ways_to_say(term: &str) -> Vec<Way> {
    let parts = parts(term);
    if parts.is_empty() || parts.len() > 12 {
        return Vec::new();
    }
    let mut ways: Vec<Vec<String>> = vec![Vec::new()];
    for (at, part) in parts.iter().enumerate() {
        let said: Vec<Vec<String>> = match part {
            Part::Word(word) => vec![vec![word.to_lowercase()]],
            Part::Letters(letters) => {
                vec![letters.to_lowercase().chars().map(String::from).collect()]
            }
            Part::Number(number) => numbers(number),
            // "pyproject dot toml", or without the dot.
            Part::Dot if at > 0 => vec![vec!["dot".to_owned()], Vec::new()],
            Part::Dot => vec![Vec::new()],
        };
        ways = ways
            .into_iter()
            .flat_map(|way| {
                said.iter()
                    .map(move |more| way.iter().chain(more).cloned().collect())
            })
            .take(8)
            .collect();
    }
    let digits: String = term.chars().filter(char::is_ascii_digit).collect();
    ways.into_iter()
        .map(|words| Way {
            phones: phones(words.iter().map(String::as_str)),
            digits: digits.clone(),
            words,
        })
        .filter(|way| way.phones.len() >= 3)
        .collect()
}

fn phones<'a>(words: impl IntoIterator<Item = &'a str>) -> Vec<Phone> {
    words.into_iter().flat_map(word_phones).collect()
}

/// One letter is said by its name, apart from the two that are words.
fn word_phones(word: &str) -> Vec<Phone> {
    if word.len() == 1 && word != "a" {
        sound::spelled_out(word)
    } else {
        sound::of_word(word)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Part<'a> {
    Word(&'a str),
    /// Read letter by letter: "PDF".
    Letters(&'a str),
    Number(&'a str),
    Dot,
}

/// "useAuthStore" is "use", "Auth", "Store". "Qwen3.5" is "Qwen", "3.5".
fn parts(term: &str) -> Vec<Part<'_>> {
    let chars: Vec<(usize, char)> = term.char_indices().collect();
    let end_of = |at: usize| chars.get(at).map_or(term.len(), |(i, _)| *i);
    let is = |at: usize, test: fn(char) -> bool| chars.get(at).is_some_and(|(_, c)| test(*c));
    let digit = |c: char| c.is_ascii_digit();
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let start = at;
        let c = chars[at].1;
        if digit(c) {
            while is(at, |c| c.is_ascii_digit())
                || (is(at, |c| c == '.') && is(at + 1, |c| c.is_ascii_digit()))
            {
                at += 1;
            }
            out.push(Part::Number(&term[end_of(start)..end_of(at)]));
        } else if c.is_alphabetic() {
            while is(at, |c| c.is_uppercase()) {
                at += 1;
            }
            // "HTMLParser": the last capital belongs to the next word.
            if at - start > 1 && is(at, char::is_lowercase) {
                at -= 1;
            }
            let capitals = at - start;
            if capitals <= 1 {
                while is(at, |c| c.is_alphabetic() && !c.is_uppercase()) || is(at, |c| c == '\'') {
                    at += 1;
                }
            }
            let word = &term[end_of(start)..end_of(at)];
            let after_dot = matches!(out.last(), Some(Part::Dot));
            let letters = (capitals > 1 && capitals <= 4)
                || (after_dot && matches!(word, "ts" | "js" | "md" | "csv" | "pdf" | "py" | "rs"));
            out.push(if letters {
                Part::Letters(word)
            } else {
                Part::Word(word)
            });
        } else {
            if c == '.' {
                out.push(Part::Dot);
            }
            at += 1;
        }
    }
    out
}

/// "5.6" is "five point six". "0423" is said with a zero or an "oh", and "7718" also as two
/// numbers.
fn numbers(number: &str) -> Vec<Vec<String>> {
    let owned = |words: Vec<&str>| words.into_iter().map(str::to_owned).collect::<Vec<_>>();
    if number.contains('.') {
        let with = |between: Option<&str>| {
            let mut out: Vec<String> = Vec::new();
            for (at, part) in number.split('.').enumerate() {
                if at > 0 {
                    out.extend(between.map(str::to_owned));
                }
                out.extend(owned(sound::number_words(part)));
            }
            out
        };
        return vec![with(Some("point")), with(None)];
    }
    let plain = owned(sound::number_words(number));
    let mut out = vec![plain.clone()];
    if plain.iter().any(|w| w == "zero") && number.len() > 1 {
        out.push(
            plain
                .iter()
                .map(|w| {
                    if w == "zero" {
                        "o".to_owned()
                    } else {
                        w.clone()
                    }
                })
                .collect(),
        );
    }
    if matches!(number.len(), 3 | 4) && !number.starts_with('0') {
        let (a, b) = number.split_at(number.len() - 2);
        if !b.starts_with('0') {
            let mut pair = sound::number_words(a);
            pair.extend(sound::number_words(b));
            out.push(owned(pair));
        }
    }
    out
}

/// What `place` needs to know about a word that is likely.
impl Likely {
    fn text(&self) -> &str {
        &self.term.text
    }
    fn kind(&self) -> Kind {
        self.term.kind
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(term: &str) -> Vec<String> {
        ways_to_say(term)
            .into_iter()
            .map(|way| way.words.join(" "))
            .collect()
    }

    #[test]
    fn a_recognizer_listens_for_names_only() {
        let screen = ScreenText {
            before_cursor: "I spoke with Siobhan".to_owned(),
            pieces: vec![
                "Kaitlyn 10:02  Opus 5.6 is done, see src/ledger_test.py and kubectl".to_owned(),
            ],
            ..ScreenText::default()
        };
        let nearby = Nearby::new(Some(&screen), &["Vercel".to_owned()]);
        let taught = ["Zustand", "Linear", "Hugging Face", "Opus 4.8"].map(str::to_owned);
        assert_eq!(
            names_to_hear(&taught, Some(&nearby)),
            [
                "Zustand", "Opus 4.8", "Siobhan", "Kaitlyn", "Opus 5.6", "Opus"
            ]
        );
        assert_eq!(names_to_hear(&taught, None), ["Zustand", "Opus 4.8"]);

        // Many taught words leave room for the names of the window.
        let many: Vec<String> = (0..80).map(|n| format!("Zustand {n}")).collect();
        let heard = names_to_hear(&many, Some(&nearby));
        assert_eq!(heard.len(), MAX_NAMES);
        assert_eq!(heard[MAX_NAMES - 4..], names_to_hear(&[], Some(&nearby)));
    }

    #[test]
    fn a_name_beside_a_null_character_is_heard_without_it() {
        let screen = ScreenText {
            before_cursor: "Quarterly plan for Siobhan\0".to_owned(),
            pieces: vec!["\0Kaitlyn\u{1b}Meyers and Lor\0can".to_owned()],
            window_title: Some("Bramblewick\0".to_owned()),
            ..ScreenText::default()
        };
        let nearby = Nearby::new(Some(&screen), &[]);
        let taught = ["Zustand\0", "Turso"].map(str::to_owned);
        let heard = names_to_hear(&taught, Some(&nearby));
        for name in ["Turso", "Siobhan", "Kaitlyn", "Meyers", "Bramblewick"] {
            assert!(heard.iter().any(|h| h == name), "{name} in {heard:?}");
        }
        assert!(!heard.iter().any(|h| h.contains(char::is_control)));
        let text = nearby.put_right("Ask shivon about it.", |_| false);
        assert_eq!(text.as_deref(), Some("Ask Siobhan about it."));
    }

    #[test]
    fn terms_are_said_in_words() {
        assert!(said("Opus 5.6").contains(&"opus five point six".to_owned()));
        assert_eq!(said("useAuthStore"), ["use auth store"]);
        assert!(
            said("invoice_0423.pdf").contains(&"invoice o four two three dot p d f".to_owned())
        );
        assert!(said("HL-211").contains(&"h l two eleven".to_owned()));
        assert!(said("Qwen3.5").contains(&"qwen three point five".to_owned()));
        assert_eq!(said("CrashLoopBackOff"), ["crash loop back off"]);
    }
}
