//! A word the speaker spelled right after saying it ("Caitlin, K-A-I-T-L-Y-N") is written the
//! way they spelled it, and the letters go.
//!
//! Letters after a word are often an acronym instead ("the app A P I docs", "raw R A M usage"),
//! so a spelling counts only on evidence that the speaker meant to clarify the word:
//!
//! - The letters spell the word exactly ("Jon J O N"). Nothing changes but the letters going.
//! - Or they spell something close to it, and the speaker set the spelling off: a pause or a
//!   cue ("spelled", "that's") between the word and the letters, or letters joined by hyphens,
//!   and the spelling ends at a pause or the end of the dictation. A spelling that sounds like
//!   the word ("comma C O M A.") needs only to end at a pause.
//!
//! The letters end at the first pause that the speaker did not put after every letter, so "Jon
//! J O N, I need him" keeps its "I".

use super::words::{Out, Word, split};
use crate::phonetic::{damerau_levenshtein, phonetic_code};

/// The fewest letters that count as a spelling. Two letters are initials too often.
const MIN_LETTERS: usize = 3;

/// Letter names as a recognizer may write them, and the letter each one names.
const LETTER_NAMES: &[(&str, u8)] = &[
    ("ay", b'a'),
    ("bee", b'b'),
    ("cee", b'c'),
    ("see", b'c'),
    ("dee", b'd'),
    ("ee", b'e'),
    ("eff", b'f'),
    ("ef", b'f'),
    ("gee", b'g'),
    ("aitch", b'h'),
    ("eye", b'i'),
    ("jay", b'j'),
    ("kay", b'k'),
    ("el", b'l'),
    ("ell", b'l'),
    ("em", b'm'),
    ("en", b'n'),
    ("oh", b'o'),
    ("pee", b'p'),
    ("cue", b'q'),
    ("ar", b'r'),
    ("ess", b's'),
    ("tee", b't'),
    ("you", b'u'),
    ("vee", b'v'),
    ("ex", b'x'),
    ("why", b'y'),
    ("wye", b'y'),
    ("zee", b'z'),
    ("zed", b'z'),
];

/// Letter names that are no English word, so a run of letter names holds a spelling only when
/// at least two of these are in it: "see oh em ay", not "I see you are".
const PURE_LETTER_NAMES: &[&str] = &[
    "ay", "cee", "dee", "ee", "eff", "ef", "aitch", "el", "ell", "em", "en", "ess", "vee", "wye",
    "zee", "zed", "ar",
];

/// Words between the spoken word and its letters, which set the spelling off.
const CUES: &[&[&str]] = &[
    &["spelled"],
    &["spelt"],
    &["spelling"],
    &["that's"],
    &["that", "is"],
    &["it's"],
    &["um"],
    &["uh"],
];

/// Words a speaker never spells out to clarify.
const NEVER_SPELLED: &[&str] = &[
    "a", "an", "the", "and", "or", "of", "to", "in", "on", "at", "is", "it", "as", "by", "for",
    "go", "so", "no", "do", "be", "we", "us", "me", "my", "he", "she", "they", "you", "your",
    "our", "his", "her", "its", "if", "up", "this", "that", "with", "from", "are", "was", "were",
    "has", "have", "had", "not", "but", "all", "any", "can", "did", "get", "got", "let", "like",
    "just", "then", "than", "there", "their", "said", "say", "says", "letters", "initials",
    "called", "named", "word", "name", "spell", "spelled",
];

/// The text with each clarified word respelled, and the respelled words in lower case, which
/// the vocabulary must not turn into other words.
pub(super) struct Respelled {
    /// What was said for each, and how it is written now.
    pub pairs: Vec<(String, String)>,
    pub text: String,
    pub words: Vec<String>,
}

/// Letters spelled from word `start` on.
struct Run {
    start: usize,
    /// The letters, in lower case, and the index after the word that holds each one.
    letters: Vec<u8>,
    ends: Vec<usize>,
    /// "C-O-M-A": one word, letters joined by hyphens.
    hyphenated: bool,
    /// "see oh em ay": letter names, which no acronym is written with.
    named: bool,
}

impl Run {
    fn end(&self) -> usize {
        self.ends.last().copied().unwrap_or(self.start)
    }
}

pub(super) fn respell(text: &str) -> Option<Respelled> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut spelled = Vec::new();
    let mut pairs = Vec::new();
    let mut written = 0;
    let mut j = 0;
    while j < words.len() {
        let Some(run) = letter_run(&words, j) else {
            j += 1;
            continue;
        };
        let Some(m) = clarified(&words, written, &run) else {
            // Never read the same letters twice: the scan stays linear.
            j = run.end();
            continue;
        };
        for word in &words[written..m.start] {
            out.word(word);
        }
        let first = &words[m.start];
        out.gap(first.gap);
        out.push(first.lead);
        let mut respelled =
            String::from_utf8(run.letters[..m.letters].to_vec()).unwrap_or_default();
        spelled.push(respelled.clone());
        if first.starts_upper() {
            respelled[..1].make_ascii_uppercase();
        }
        out.push(&respelled);
        out.push(&m.trail);
        let said: Vec<&str> = words[m.start..m.said_end].iter().map(|w| w.core).collect();
        pairs.push((said.join(" "), respelled));
        written = m.end;
        j = m.end;
    }
    if spelled.is_empty() {
        return None;
    }
    for word in &words[written..] {
        out.word(word);
    }
    Some(Respelled {
        pairs,
        text: out.finish(),
        words: spelled,
    })
}

/// The letters spelled from word `j` on, if at least three. A letter followed by punctuation
/// that the first letter did not have ends the run ("J O N, I" ends at "N,"), so "K, A, I" and
/// "J. O. N." stay whole.
fn letter_run(words: &[Word<'_>], j: usize) -> Option<Run> {
    let word = &words[j];
    if !word.lead.is_empty() {
        return None;
    }
    if word.core.contains('-') {
        let letters = hyphenated_letters(word.core)?;
        return (letters.len() >= MIN_LETTERS).then(|| Run {
            start: j,
            ends: vec![j + 1; letters.len()],
            letters,
            hyphenated: true,
            named: false,
        });
    }
    let style = word.trail;
    let mut letters = Vec::new();
    let mut ends = Vec::new();
    let mut pure_names = 0;
    let mut first_name = None;
    for (k, w) in words.iter().enumerate().skip(j) {
        if !w.lead.is_empty() || !w.trail.chars().all(|c| matches!(c, ',' | '.' | ';')) {
            break;
        }
        if let [b] = w.core.as_bytes()
            && b.is_ascii_alphabetic()
        {
            letters.push(b.to_ascii_lowercase());
        } else if let Some(&(name, letter)) = LETTER_NAMES.iter().find(|(n, _)| w.is(n)) {
            first_name.get_or_insert(letters.len());
            letters.push(letter);
            pure_names += usize::from(PURE_LETTER_NAMES.contains(&name));
        } else {
            break;
        }
        ends.push(k + 1);
        if w.trail != style {
            break;
        }
    }
    // Letter names that are English words ("I see you are") count only beside two that are
    // not: otherwise the run ends before the first of them ("K A T E you can").
    let named = first_name.is_some() && pure_names >= 2;
    if let Some(at) = first_name
        && !named
    {
        letters.truncate(at);
        ends.truncate(at);
    }
    (letters.len() >= MIN_LETTERS).then_some(Run {
        start: j,
        letters,
        ends,
        hyphenated: false,
        named,
    })
}

/// "C-O-M-A" spells "coma".
fn hyphenated_letters(core: &str) -> Option<Vec<u8>> {
    core.split('-')
        .map(|part| match part.as_bytes() {
            [b] if b.is_ascii_alphabetic() => Some(b.to_ascii_lowercase()),
            _ => None,
        })
        .collect()
}

/// A clarified word: words `start..end` become the first `letters` letters of the run,
/// followed by `trail`.
struct Clarified {
    start: usize,
    said_end: usize,
    end: usize,
    letters: usize,
    trail: String,
}

/// The word or words right before the letters that the letters clarify. `floor` is the first
/// word not yet written, so a match never reaches back into text already rewritten.
fn clarified(words: &[Word<'_>], floor: usize, run: &Run) -> Option<Clarified> {
    let mut said_end = run.start;
    let cue = CUES.iter().find(|cue| {
        said_end.checked_sub(cue.len()).is_some_and(|at| {
            at >= floor
                && words[at..said_end]
                    .iter()
                    .zip(cue.iter())
                    .all(|(w, c)| w.is(c) && w.lead.is_empty())
        })
    });
    if let Some(cue) = cue {
        said_end -= cue.len();
    }
    let last_letter = &words[run.end() - 1];
    let ends_at_pause =
        run.hyphenated || run.named || last_letter.ends_clause() || run.end() == words.len();

    let mut best: Option<(usize, usize, usize)> = None; // (start, letters, distance)
    for len in 1..=3 {
        let Some(start) = said_end.checked_sub(len) else {
            break;
        };
        if start < floor {
            break;
        }
        let span = &words[start..said_end];
        let joined_cleanly = span[..len - 1].iter().all(|w| w.trail.is_empty())
            && span.iter().all(|w| w.lead.is_empty());
        // A said word is a word, not a letter of an acronym before it ("P D F. P D F files").
        if !joined_cleanly
            || span
                .iter()
                .any(|w| w.core.len() < 2 || !w.core.bytes().all(|b| b.is_ascii_alphabetic()))
            || span[0].is_any(NEVER_SPELLED)
        {
            break;
        }
        let said: Vec<u8> = span
            .iter()
            .flat_map(|w| w.core.bytes().map(|b| b.to_ascii_lowercase()))
            .collect();
        let set_off = cue.is_some() || span[len - 1].ends_clause() || run.hyphenated || run.named;
        // The letters spell the word: take as many as it has, and leave the rest ("Jon J O N
        // I need him" keeps the "I").
        let exact = said.len() >= MIN_LETTERS
            && run.letters.starts_with(&said)
            && (said.len() == run.letters.len() || (!set_off && !run.hyphenated));
        if exact {
            best = Some((start, said.len(), 0));
            break;
        }
        if !ends_at_pause || span[len - 1].trail.chars().any(|c| !matches!(c, ',' | '.')) {
            continue;
        }
        let Some((distance, sounds_same)) = alike(&said, &run.letters) else {
            continue;
        };
        // Joining words claims more, so the spelling must match them more closely.
        let close_enough = len == 1 || distance * 3 <= 1000;
        if close_enough && (set_off || sounds_same) && best.is_none_or(|(_, _, d)| distance < d) {
            best = Some((start, run.letters.len(), distance));
        }
    }
    let (start, letters, _) = best?;
    let end = run.ends[letters - 1];
    let said_trail = words[said_end - 1].trail;
    let cue_trail = cue.map_or("", |_| words[run.start - 1].trail);
    // Letters written as initials ("J. O. N. to call me") each carry a stop, and the last one is
    // the letter's own unless a sentence starts after it.
    let initials = !run.hyphenated && words[run.start..end].iter().all(|w| w.trail == ".");
    let sentence_follows = words
        .get(end)
        .is_none_or(|w| !w.core.starts_with(char::is_lowercase));
    let run_trail = if initials && !sentence_follows {
        ""
    } else {
        words[end - 1].trail
    };
    let terminal = |t: &str| t.trim_start_matches([',', ';']).to_owned();
    let trail = if run_trail.contains(['.', '!', '?']) {
        terminal(run_trail)
    } else if said_trail.contains(['.', '!', '?']) {
        terminal(said_trail)
    } else if said_trail.is_empty() && cue_trail.is_empty() {
        // "Call Jon J O N, I need him": the pause after the letters stays.
        run_trail.to_owned()
    } else {
        // "the word cash, spelled C-A-C-H-E, in the title": the aside goes with its commas.
        String::new()
    };
    Some(Clarified {
        start,
        said_end,
        end,
        letters,
        trail,
    })
}

/// How far apart the spoken word and the spelling are, in edits per thousand letters, and
/// whether they sound the same, when they are close enough to be the same word: at most half
/// the letters differ, or they sound the same.
fn alike(said: &[u8], spelled: &[u8]) -> Option<(usize, bool)> {
    if said.len() < 2 {
        return None;
    }
    let edits = damerau_levenshtein(said, spelled);
    let longest = said.len().max(spelled.len());
    let sounds_same = {
        let a = phonetic_code(said, true);
        !a.is_empty() && a == phonetic_code(spelled, true)
    };
    (edits * 2 <= longest || sounds_same).then_some((edits * 1000 / longest, sounds_same))
}
