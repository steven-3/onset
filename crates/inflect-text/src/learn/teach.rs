//! Puts a correction somebody made into the vocabulary, and takes it out again.

use super::judge::{Word, words};
use super::ordinary::{is_everyday, is_function_word, is_ordinary, plain_words};
use super::{CorrectionCandidate, MergeOutcome, merge_correction};
use crate::vocab::VocabMatcher;
use inflect_core::{LearnedWord, VocabEntry, VocabSource};

/// Adds `correction` to `entries`, and says what was added. `inserted` is the text it was made in.
///
/// `None`, with nothing added, when it would not help: Onset says it learned a word only when it
/// would now write that very sentence the way the user did. An ordinary word ("mark" for "Marc")
/// is replaced only where the text around it shows a name, or stands as it stood here
/// (`VocabEntry::in_names`).
pub fn teach(
    entries: &mut Vec<VocabEntry>,
    correction: &CorrectionCandidate,
    inserted: &str,
) -> Option<LearnedWord> {
    let (next, learned) = taught(entries, correction, inserted)?;
    let written = VocabMatcher::compile_for_apply(&next).apply(inserted);
    let meant = correction.replacement.as_str();
    if times_in(meant, &written) <= times_in(meant, inserted) {
        return None;
    }
    *entries = next;
    Some(learned)
}

/// `teach` for somebody who said that it is a correction ("Fix a word" in History). It is kept
/// also when the text it was made in does not show how it will help.
pub fn teach_asked(
    entries: &mut Vec<VocabEntry>,
    correction: &CorrectionCandidate,
    inserted: &str,
) -> Option<LearnedWord> {
    let (next, learned) = taught(entries, correction, inserted)?;
    *entries = next;
    Some(learned)
}

/// `entries` with `correction`, and what is new in them.
fn taught(
    entries: &[VocabEntry],
    correction: &CorrectionCandidate,
    inserted: &str,
) -> Option<(Vec<VocabEntry>, LearnedWord)> {
    let (heard, meant) = (correction.heard.as_str(), correction.replacement.as_str());
    let mut next = entries.to_vec();
    let told = |entry: &VocabEntry, created: bool| LearnedWord {
        entry_id: entry.id.clone(),
        term: entry.term.clone(),
        heard: heard.to_owned(),
        created,
    };

    // The vocabulary writes the word already, only not the way the user does.
    if let Some(at) = next.iter().position(|e| {
        e.enabled
            && same(&e.term, heard)
            && (same(heard, meant) || e.source == VocabSource::Learned)
    }) {
        let is_free = !next
            .iter()
            .enumerate()
            .any(|(i, e)| i != at && is_taken(e, meant));
        let entry = &mut next[at];
        let only_capitals = same(heard, meant);
        if entry.term == meant || !is_free || (only_capitals && has_capital(&entry.term)) {
            return None;
        }
        if !only_capitals {
            entry.heard_as.retain(|word| !same(word, meant));
            entry.heard_as.push(entry.term.clone());
        }
        entry.term = meant.to_owned();
        let learned = told(entry, false);
        return Some((next, learned));
    }

    // Off in Vocabulary stays off. And a word the user has as the wrong one of another entry, or
    // as an entry of its own, is one they write both ways.
    let conflict = entries.iter().any(|e| {
        (same(&e.term, meant) && !e.enabled)
            || (same(&e.term, heard) && !same(heard, meant))
            || (!same(&e.term, meant)
                && e.heard_as.iter().any(|h| same(h, heard) || same(h, meant)))
    });
    if conflict {
        return None;
    }

    let (entry_id, created) = match merge_correction(&mut next, correction) {
        MergeOutcome::CreatedEntry { entry_id } => (entry_id, true),
        MergeOutcome::AddedAlias { entry_id } => (entry_id, false),
        // The word is known, and was left alone in this text because nothing in it shows a name.
        MergeOutcome::AlreadyPresent { entry_id } => {
            let entry = next.iter_mut().find(|e| e.id == entry_id)?;
            let place = place_of(heard, inserted)?;
            if !entry.in_names.iter().any(|w| same(w, heard)) || entry.in_names.contains(&place) {
                return None;
            }
            entry.in_names.push(place);
            let learned = told(entry, false);
            return Some((next, learned));
        }
    };
    let at = next.iter().position(|e| e.id == entry_id)?;
    if is_said_without_the_name(heard) {
        next[at].in_names.push(heard.to_owned());
        if created && is_said_without_the_name(meant) && !same(heard, meant) {
            next[at].in_names.push(meant.to_owned());
        }
        let written = VocabMatcher::compile_for_apply(&next).apply(inserted);
        if times_in(meant, &written) <= times_in(meant, inserted) {
            next[at].in_names.extend(place_of(heard, inserted));
        }
    } else if created && is_said_without_the_name(meant) && !same(heard, meant) {
        next[at].in_names.push(meant.to_owned());
    }
    let learned = told(&next[at], created);
    Some((next, learned))
}

/// Takes out exactly what `teach` added. An entry the user has added to since keeps the rest.
/// `false` when nothing of it is left.
pub fn forget(entries: &mut Vec<VocabEntry>, learned: &LearnedWord) -> bool {
    let Some(at) = entries.iter().position(|e| e.id == learned.entry_id) else {
        return false;
    };
    let entry = &mut entries[at];
    let is_it = |word: &String| *word == learned.heard;
    let untouched = entry.term == learned.term && entry.heard_as.iter().all(is_it);
    if learned.created && untouched {
        entries.remove(at);
        return true;
    }
    drop_heard(entry, &learned.heard)
}

/// Takes `heard` out of what `entry` is written for, and where. `false` when it was not in it.
fn drop_heard(entry: &mut VocabEntry, heard: &str) -> bool {
    let before = entry.heard_as.len();
    entry.heard_as.retain(|word| !same(word, heard));
    entry
        .in_names
        .retain(|phrase| !same(phrase, heard) && edge_of(phrase, heard).is_none());
    entry.heard_as.len() < before
}

/// The user put another word in the place of one the vocabulary had written. When that is the word
/// they said (`said` is the transcript), the vocabulary was wrong there: an entry Onset learned
/// loses it, and goes when nothing is left of it. Returns the term that is not to be written for
/// that word again.
pub fn take_back(
    entries: &mut Vec<VocabEntry>,
    change: &CorrectionCandidate,
    said: &str,
) -> Option<String> {
    let (term, back) = (change.heard.as_str(), change.replacement.as_str());
    let at = entries
        .iter()
        .position(|e| e.enabled && e.term == term && !same(term, back))?;
    let phrase = plain_words(back);
    if phrase.is_empty()
        || !plain_words(said)
            .windows(phrase.len())
            .any(|at| at == phrase)
    {
        return None;
    }
    let entry = &mut entries[at];
    if entry.heard_as.iter().any(|word| same(word, back)) {
        // The user has typed it in as a wrong one.
        if entry.source == VocabSource::Manual {
            return None;
        }
        drop_heard(entry, back);
        if entry.heard_as.is_empty() {
            entries.remove(at);
        }
    }
    Some(term.to_owned())
}

/// Gives an entry Onset learned in small letters the capital the recognizer writes in the middle
/// of a sentence: whoever typed "claude" in a hurry still means "Claude".
pub fn raise_capitals(entries: &mut [VocabEntry], said: &str) -> bool {
    let is_small = |e: &VocabEntry| e.source == VocabSource::Learned && !has_capital(&e.term);
    if !entries.iter().any(is_small) {
        return false;
    }
    let said = words(said);
    let mut raised = false;
    for entry in entries.iter_mut().filter(|e| is_small(e)) {
        let written = said.iter().find(|word| {
            let name = word.text.strip_suffix("'s").unwrap_or(&word.text);
            !word.starts_sentence
                && has_capital(name)
                && name.chars().any(char::is_lowercase)
                && same(name, &entry.term)
        });
        if let Some(word) = written {
            entry.term = word.text.trim_end_matches("'s").to_owned();
            raised = true;
        }
    }
    raised
}

/// Whether `phrase` of `VocabEntry::in_names` belongs to a word that `entry` still has.
pub fn is_guard_of(phrase: &str, entry: &VocabEntry) -> bool {
    std::iter::once(&entry.term)
        .chain(&entry.heard_as)
        .any(|word| same(word, phrase) || edge_of(phrase, word).is_some())
}

/// What stands before and behind `word` in `phrase`, which starts or ends with it: "rock four".
pub(crate) fn edge_of<'a>(phrase: &'a str, word: &str) -> Option<(&'a str, &'a str)> {
    if word.is_empty() || phrase.len() <= word.len() {
        return None;
    }
    let cut = phrase.len() - word.len();
    if phrase.is_char_boundary(word.len())
        && same(&phrase[..word.len()], word)
        && phrase[word.len()..].starts_with(' ')
    {
        return Some(("", phrase[word.len()..].trim_start()));
    }
    (phrase.is_char_boundary(cut) && same(&phrase[cut..], word) && phrase[..cut].ends_with(' '))
        .then(|| (phrase[..cut].trim_end(), ""))
}

/// `heard` with the word next to it that says the most, in lower case: "rock four", or "switch the
/// model to rock". Only the words between two pauses count.
fn place_of(heard: &str, inserted: &str) -> Option<String> {
    let all = words(inserted);
    let wanted: Vec<&str> = heard.split(' ').collect();
    let at = all
        .windows(wanted.len())
        .position(|at| at.iter().zip(&wanted).all(|(w, h)| same(bare(&w.text), h)))?;
    let end = at + wanted.len();
    let glued = |a: &Word, b: &Word| inserted[a.end..b.start].chars().all(char::is_whitespace);
    let says_much = |word: &Word| {
        let word = word.text.to_lowercase();
        word.len() > 1 && !is_function_word(&word)
    };
    let heard = heard.to_lowercase();
    if let Some(next) = all.get(end)
        && glued(&all[end - 1], next)
        && says_much(next)
        && bare(&all[end - 1].text).len() == all[end - 1].text.len()
    {
        return Some(format!("{heard} {}", next.text.to_lowercase()));
    }
    let mut from = at;
    while from > 0 && at - from < 4 && glued(&all[from - 1], &all[from]) {
        from -= 1;
        if says_much(&all[from]) {
            let before: Vec<&str> = all[from..at].iter().map(|w| w.text.as_str()).collect();
            return Some(format!("{} {heard}", before.join(" ").to_lowercase()));
        }
    }
    None
}

fn bare(word: &str) -> &str {
    word.strip_suffix("'s").unwrap_or(word)
}

/// Whether people say `phrase` without meaning a name: an ordinary word, or two that stand next
/// to each other in ordinary sentences ("on set"). Three ordinary words that happen to sound like
/// a term ("swift you eye") are rare enough.
fn is_said_without_the_name(phrase: &str) -> bool {
    let words = plain_words(phrase);
    let glue = words.iter().filter(|w| is_function_word(w)).count();
    words.iter().all(|w| w.len() == 1 || is_ordinary(w))
        && match words.len() {
            0 => false,
            1 => true,
            2 => glue > 0 && words.iter().all(|w| is_everyday(w) || is_function_word(w)),
            _ => glue > 1,
        }
}

/// Whether another entry has `word` already.
fn is_taken(entry: &VocabEntry, word: &str) -> bool {
    same(&entry.term, word) || entry.heard_as.iter().any(|h| same(h, word))
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

fn has_capital(word: &str) -> bool {
    word.chars().any(char::is_uppercase)
}

/// How often `text` holds `name`, "Kaitlyn's" and "Kaitlyns" included.
fn times_in(name: &str, text: &str) -> usize {
    let name: Vec<&str> = name.split(' ').collect();
    let text = words(text);
    let is_name = |at: &[Word]| {
        at.iter().zip(&name).enumerate().all(|(i, (word, part))| {
            let rest = word.text.strip_prefix(part);
            rest.is_some_and(|rest| {
                rest.is_empty() || (i + 1 == name.len() && matches!(rest, "s" | "'s" | "s'"))
            })
        })
    };
    text.windows(name.len()).filter(|at| is_name(at)).count()
}
