//! What an edit somebody made by hand teaches, when nobody said it is a correction. Only the
//! spelling of a name or a term counts. Everything else people change after a dictation (another
//! word, a tense, a typo, a number, another person) must teach nothing, so each rule here says
//! no unless the edit can only be a spelling.

use super::ordinary::{
    is_function_word, is_known_name, is_ordinary, is_ordinary_phrase, plain_words,
};
use super::sound::{names_sound_alike, plain_letters};
use super::{CorrectionCandidate, has_valid_term_chars, is_plausible_mishearing};
use crate::phonetic::{damerau_levenshtein, phonetic_code};
use crate::smart::{looks_english, looks_foreign};
use crate::sounds::{Sounds, apart};

/// A word of some text, without the punctuation around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) text: String,
    /// Where the word is in its text, in bytes.
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) starts_sentence: bool,
}

/// The words of `text`. What holds only punctuation is no word.
pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut starts_sentence = true;
    let mut at = 0;
    for piece in text.split(char::is_whitespace) {
        let from = at;
        at += piece.len();
        let gap = text[at..].chars().next();
        at += gap.map_or(0, char::len_utf8);
        let word = piece.trim_matches(is_edge);
        if !word.is_empty() {
            let start = from + (piece.len() - piece.trim_start_matches(is_edge).len());
            out.push(Word {
                text: word.replace('’', "'"),
                start,
                end: start + word.len(),
                starts_sentence: starts_sentence || piece.starts_with(['"', '“']),
            });
            starts_sentence = false;
        }
        let ending = piece.trim_end_matches(['"', '”', ')', '\'', '’']);
        starts_sentence |= (ending.ends_with(['.', '!', '?', '…', ':'])
            && !matches!(ending, "Mr." | "Mrs." | "Ms." | "Dr." | "St."))
            || gap == Some('\n');
    }
    out
}

fn is_edge(c: char) -> bool {
    matches!(
        c,
        '.' | ','
            | '!'
            | '?'
            | ';'
            | ':'
            | '…'
            | '"'
            | '“'
            | '”'
            | '‘'
            | '’'
            | '\''
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '—'
            | '–'
            | '-'
            | '*'
            | '_'
            | '`'
            | '/'
            | '\u{fffc}'
    )
}

/// The name or term that `meant` teaches in place of `heard`, or nothing. `inserted` is the text
/// `heard` stands in.
pub(crate) fn judge(heard: &[Word], meant: &[Word], inserted: &str) -> Option<CorrectionCandidate> {
    if heard.is_empty() || meant.is_empty() || heard.len() > 3 || meant.len() > 3 {
        return None;
    }
    if !is_a_language_with_plain_nouns(inserted) {
        return None;
    }
    let starts_sentence = heard[0].starts_sentence;
    if !can_tell_words_from_names(inserted, &heard[0], &meant[0]) {
        return None;
    }
    let mut heard = joined(heard);
    let mut meant = joined(meant);
    strip_possessive(&mut heard, &mut meant);
    if heard == meant
        || meant.len() > 50
        || !has_valid_term_chars(&heard)
        || !has_valid_term_chars(&meant)
    {
        return None;
    }

    // "don't" to "doesn't" is grammar.
    let short_form = |s: &str| {
        ["n't", "'re", "'ve", "'ll", "'d", "'m"]
            .iter()
            .any(|end| s.to_lowercase().split(' ').any(|word| word.ends_with(end)))
    };
    if short_form(&heard) || short_form(&meant) {
        return None;
    }
    let digits = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };
    let (heard_words, meant_words) = (plain_words(&heard), plain_words(&meant));
    if digits(&heard) != digits(&meant)
        || meant_words.iter().any(|w| is_function_word(w))
        || (heard_words.len() == 1 && is_function_word(&heard_words[0]))
    {
        return None;
    }
    let (heard_letters, meant_letters) = (plain_letters(&heard), plain_letters(&meant));
    if heard_letters.len() < 2 || meant_letters.len() < 2 {
        return None;
    }

    let is_spelling = if heard_letters == meant_letters {
        writes_it_properly(&heard, &meant)
    } else {
        heard_letters.len() >= 3
            && names_a_thing(&meant, starts_sentence)
            // "post gress" for "Postgres" is no plural.
            && !(is_other_form(&heard_letters, &meant_letters)
                && (heard_words.len() == meant_words.len()
                    || heard_letters.len() < meant_letters.len()))
            && sounds_the_same(&heard, &meant, &heard_letters, &meant_letters)
    };
    is_spelling.then_some(CorrectionCandidate {
        heard,
        replacement: meant,
    })
}

/// Every list of ordinary words here is English. In another language "ses" to "ces" and "esta" to
/// "está" would look like the spelling of a term, so there only a capital inside a sentence
/// speaks for a name.
fn can_tell_words_from_names(inserted: &str, heard: &Word, meant: &Word) -> bool {
    let capital = |word: &Word| word.text.starts_with(char::is_uppercase);
    if looks_english(inserted) || (capital(heard) && capital(meant) && !heard.starts_sentence) {
        return true;
    }
    if looks_foreign(inserted) || looks_foreign(&meant.text) {
        return false;
    }
    let all = words(inserted);
    let ordinary = all.iter().filter(|w| is_ordinary(&plain_letters(&w.text)));
    // A name on its own shows no language.
    ordinary.count() * 2 >= all.len() || all.len() == 1 || all.iter().all(capital)
}

fn joined(words: &[Word]) -> String {
    let words: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    words.join(" ")
}

/// "Katelyn's" to "Kaitlyn's" is about the name, and so is "Katelyns" to "Kaitlyn's".
fn strip_possessive(heard: &mut String, meant: &mut String) {
    if !meant.ends_with("'s") {
        return;
    }
    let cut = if heard.ends_with("'s") {
        2
    } else if heard.len() > 3 && heard.ends_with('s') {
        1
    } else {
        return;
    };
    // "Katelyns" to "Katelyn's" is only an apostrophe, and stays whole to be refused.
    if heard[..heard.len() - cut] != meant[..meant.len() - 2] {
        heard.truncate(heard.len() - cut);
        meant.truncate(meant.len() - 2);
    }
}

/// The same letters with other capitals, spaces or accents: "notesector" to "NoteSector". Not
/// "mark" to "Mark", which would put a capital on every mark, nor a word somebody shouts, nor a
/// capital taken away.
fn writes_it_properly(heard: &str, meant: &str) -> bool {
    // "resume" to "résumé" would put accents on the verb too.
    // Nobody writes an ordinary word like "TypeScript".
    let mixed = meant.split(['-', ' ']).any(|word| {
        word.chars().any(char::is_lowercase) && word.chars().skip(1).any(char::is_uppercase)
    });
    if !mixed && (is_ordinary_phrase(meant) || is_ordinary(&plain_letters(meant))) {
        return false;
    }
    let shouted = meant.len() > 6
        && meant.chars().all(|c| !c.is_lowercase())
        && meant.chars().any(char::is_uppercase);
    let capitals = |s: &str| s.chars().filter(|c| c.is_uppercase()).count();
    let merged = heard.split(' ').count() > meant.split(' ').count();
    let accents = !meant.is_ascii() && heard.is_ascii();
    // An apostrophe or a hyphen on its own is punctuation.
    !shouted && (capitals(meant) > capitals(heard) || merged || accents)
}

/// Whether `meant` can be a name or a term at all.
fn names_a_thing(meant: &str, starts_sentence: bool) -> bool {
    let capital = meant.chars().any(char::is_uppercase);
    if !capital {
        // A lower-case term is one word that English does not have: "ripgrep".
        return !meant.contains(' ') && !is_ordinary_phrase(meant);
    }
    // At the start of a sentence every word has a capital.
    let inner_capital = meant.chars().skip(1).any(char::is_uppercase);
    !(starts_sentence && !inner_capital && is_ordinary_phrase(meant))
        && !is_calendar_word(&meant.to_lowercase())
}

/// One is the other with something at its end: a plural, a tense, a longer or a shorter name.
fn is_other_form(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    long.strip_prefix(short).is_some_and(|rest| {
        matches!(rest, "s" | "es" | "ed" | "d" | "r" | "er" | "ing" | "ly") || rest.len() > 2
    })
}

fn sounds_the_same(heard: &str, meant: &str, heard_letters: &str, meant_letters: &str) -> bool {
    let is_slip = starts_lower(heard)
        && is_ordinary(heard_letters)
        && (heard_letters.len() >= 6 || starts_lower(meant))
        && !is_known_name(meant_letters)
        && is_typed_wrong(heard_letters, meant_letters);
    !is_slip
        && (is_the_same_name(heard, meant, heard_letters, meant_letters)
            || is_heard_for(heard, meant))
}

/// Whether `heard` is what a recognizer that does not know `meant` writes for it: "clawed" for
/// "Claude", "rock" for "Grok". People also put a name in the place of an ordinary word or of
/// another name on purpose, and then the two hardly ever sound alike. The shorter they are the
/// likelier that is, and the closer they have to be.
fn is_heard_for(heard: &str, meant: &str) -> bool {
    let (a, b) = (Sounds::of(heard), Sounds::of(&said_apart(meant)));
    let words = plain_words(heard);
    let is_name = words.len() == 1 && heard.starts_with(char::is_uppercase);
    let ordinary = words.iter().all(|w| w.len() == 1 || is_ordinary(w));
    // Written like no person's name: "PostHog", "T3 Code".
    let is_brand = meant.chars().any(|c| c.is_ascii_digit())
        || meant.split(' ').any(|word| {
            word.chars().any(char::is_lowercase) && word.chars().skip(1).any(char::is_uppercase)
        });
    let known = is_known_name(&meant.to_lowercase());
    let limit = match (is_name, ordinary) {
        // Two names. Only `is_the_same_name` tells those apart.
        (true, false) if !is_brand => return false,
        (true, _) if !is_brand => 60,
        (true, _) => 150,
        _ if known => 100,
        _ if a.weight().min(b.weight()) < 300 => 230,
        (_, true) => 260,
        (_, false) => 340,
    };
    apart(&a, &b, limit) <= limit
}

/// `typed` is `word` with a slip of the finger in it: "meetign".
fn is_typed_wrong(word: &str, typed: &str) -> bool {
    let sorted = |s: &str| {
        let mut letters = s.as_bytes().to_vec();
        letters.sort_unstable();
        letters
    };
    damerau_levenshtein(word.as_bytes(), typed.as_bytes()) <= 1 || sorted(word) == sorted(typed)
}

/// `term` with its parts as words of their own: "NoteSector" is said as two.
pub(crate) fn said_apart(term: &str) -> String {
    let mut out = String::with_capacity(term.len() + 4);
    let mut was_lower = false;
    for c in term.chars() {
        if was_lower && c.is_uppercase() {
            out.push(' ');
        }
        was_lower = c.is_lowercase();
        out.push(c);
    }
    out
}

fn is_the_same_name(heard: &str, meant: &str, heard_letters: &str, meant_letters: &str) -> bool {
    let several = heard.contains(' ');
    if !several && !meant.contains(' ') {
        if names_sound_alike(heard, meant) {
            return true;
        }
        // A name the recogniser wrote as a name is only another spelling when it sounds the same.
        if heard.chars().any(char::is_uppercase) {
            return false;
        }
        let known_word = is_ordinary(heard_letters);
        // An ordinary word has to be much closer: people trade those for names all the time.
        return if known_word {
            close(
                heard_letters,
                meant_letters,
                (heard_letters.len() / 4).max(1),
            )
        } else {
            close(heard_letters, meant_letters, 3)
        };
    }
    // A name in two words, one of them right already: "Ada Smyth" to "Ada Smith".
    if several && heard.split(' ').count() == meant.split(' ').count() {
        let mut changed = heard
            .split(' ')
            .zip(meant.split(' '))
            .filter(|(a, b)| a != b);
        return changed.all(|(a, b)| {
            names_sound_alike(a, b)
                || (starts_lower(a)
                    && is_plausible_mishearing(
                        plain_letters(a).as_bytes(),
                        plain_letters(b).as_bytes(),
                    ))
        });
    }
    if names_sound_alike(heard_letters, meant_letters) {
        return true;
    }
    // One term heard as several words, "cube netties" for "Kubernetes". The other way round, one
    // word to several, is somebody adding words.
    several && is_plausible_mishearing(heard_letters.as_bytes(), meant_letters.as_bytes())
}

fn starts_lower(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_lowercase)
}

fn close(a: &str, b: &str, letters: usize) -> bool {
    let (ca, cb) = (
        phonetic_code(a.as_bytes(), true),
        phonetic_code(b.as_bytes(), true),
    );
    ca.as_bytes().first() == cb.as_bytes().first()
        && damerau_levenshtein(ca.as_bytes(), cb.as_bytes()) <= 1
        && damerau_levenshtein(a.as_bytes(), b.as_bytes()) <= letters
}

/// Written with a capital without being a name.
pub(crate) fn is_calendar_word(word: &str) -> bool {
    CALENDAR.contains(&word)
}

const CALENDAR: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// German writes every noun with a capital, so a capital says nothing about names there, and
/// "Termin" to "Termine" would be learned as one.
fn is_a_language_with_plain_nouns(text: &str) -> bool {
    if looks_english(text) || !looks_foreign(text) {
        return true;
    }
    !words(text)
        .iter()
        .any(|word| GERMAN.contains(&word.text.to_lowercase().as_str()))
}

const GERMAN: &[&str] = &[
    "aber", "auch", "auf", "bei", "bitte", "das", "dem", "der", "die", "ein", "eine", "einen",
    "einer", "für", "haben", "hat", "ich", "im", "ist", "kann", "mir", "mit", "nicht", "noch",
    "oder", "sie", "sind", "und", "uns", "von", "wir", "zu", "zum", "zur",
];
