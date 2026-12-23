//! Puts a correction somebody made in a text field into the vocabulary, and takes it out again.

use super::ordinary::{is_function_word, is_ordinary, plain_words};
use super::{CorrectionCandidate, MergeOutcome, merge_correction};
use crate::vocab::VocabMatcher;
use inflect_core::{LearnedWord, VocabEntry};

/// Adds `correction` to `entries`, and says what was added. `inserted` is the text it was made in.
///
/// `None`, with nothing added, when it would not help: Onset says it learned a word only when it
/// would now write that very sentence the way the user did. An ordinary word ("mark" for "Marc")
/// is replaced only where the text around it shows a name (`VocabEntry::in_names`), so a sentence
/// that does not show one teaches nothing.
pub fn teach(
    entries: &mut Vec<VocabEntry>,
    correction: &CorrectionCandidate,
    inserted: &str,
) -> Option<LearnedWord> {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let (heard, meant) = (correction.heard.as_str(), correction.replacement.as_str());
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

    let mut next = entries.clone();
    let (entry_id, created) = match merge_correction(&mut next, correction) {
        MergeOutcome::CreatedEntry { entry_id } => (entry_id, true),
        MergeOutcome::AddedAlias { entry_id } => (entry_id, false),
        MergeOutcome::AlreadyPresent { .. } => return None,
    };
    let entry = next.iter_mut().find(|e| e.id == entry_id)?;
    if is_said_without_the_name(heard) {
        entry.in_names.push(heard.to_owned());
    }
    if created && is_said_without_the_name(meant) && !same(heard, meant) {
        entry.in_names.push(meant.to_owned());
    }

    let written = VocabMatcher::compile_for_apply(&next).apply(inserted);
    if times_in(meant, &written) <= times_in(meant, inserted) {
        return None;
    }
    let learned = LearnedWord {
        entry_id,
        term: entry_term(&next, &correction.replacement),
        heard: heard.to_owned(),
        created,
    };
    *entries = next;
    Some(learned)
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
    let before = entry.heard_as.len();
    entry.heard_as.retain(|word| !is_it(word));
    entry.in_names.retain(|word| !is_it(word));
    entry.heard_as.len() < before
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
            2 => glue > 0,
            _ => glue > 1,
        }
}

fn entry_term(entries: &[VocabEntry], meant: &str) -> String {
    entries
        .iter()
        .find(|e| e.term.eq_ignore_ascii_case(meant))
        .map_or_else(|| meant.to_owned(), |e| e.term.clone())
}

/// How often `text` holds `name`, "Kaitlyn's" and "Kaitlyns" included.
fn times_in(name: &str, text: &str) -> usize {
    let name: Vec<&str> = name.split(' ').collect();
    let text = super::judge::words(text);
    let is_name = |at: &[super::judge::Word]| {
        at.iter().zip(&name).enumerate().all(|(i, (word, part))| {
            let rest = word.text.strip_prefix(part);
            rest.is_some_and(|rest| {
                rest.is_empty() || (i + 1 == name.len() && matches!(rest, "s" | "'s" | "s'"))
            })
        })
    };
    text.windows(name.len()).filter(|at| is_name(at)).count()
}
