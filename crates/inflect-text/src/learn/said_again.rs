//! What a dictation teaches by itself: one that is said again right after with one word different,
//! and a name that is spelled out loud.

use super::CorrectionCandidate;
use super::judge::{Word, judge, words};
use super::ordinary::{is_function_word, is_ordinary_phrase};
use super::watch::{hunks, same_words};

/// The word that came out wrong in `first`, when `again` says the same and differs in one name.
///
/// Nobody said that the second one is right, so it has to be plain: the rest is the same, and only
/// the second one has a name there. "Katelyn" and then "Kaitlyn" teaches nothing.
pub fn said_again(first: &str, again: &str) -> Option<CorrectionCandidate> {
    let (old, new) = (words(first), words(again));
    if old.len() < 3 || new.len() < 3 {
        return None;
    }
    let small = |all: &[Word]| -> Vec<Word> {
        let small = |w: &Word| Word {
            text: w.text.to_lowercase(),
            ..w.clone()
        };
        all.iter().map(small).collect()
    };
    let old_small: Vec<String> = small(&old).into_iter().map(|w| w.text).collect();
    let same = same_words(&old_small, &small(&new));
    // Either may go on before or after what both have.
    let (first_same, last_same) = (same.first()?, same.last()?);
    let whole = (last_same.0 + 1 - first_same.0).max(last_same.1 + 1 - first_same.1);
    let telling = same
        .iter()
        .filter(|(at, _)| !is_function_word(&old_small[*at]))
        .count();
    if same.len() < 3 || telling < 2 || same.len() * 4 < whole * 3 || same.len() * 2 < new.len() {
        return None;
    }
    let mut changed = hunks(&same, old.len(), new.len())
        .into_iter()
        .filter(|(a, b)| !a.is_empty() && !b.is_empty());
    let (at, now) = changed.next()?;
    if changed.next().is_some() {
        return None;
    }
    let (heard, meant) = (&old[at], &new[now]);
    let correction = judge(heard, meant, first)?;
    let is_name = |word: &str| word.chars().any(char::is_uppercase) && !is_ordinary_phrase(word);
    (is_name(&correction.replacement) && !is_name(&correction.heard)).then_some(correction)
}

/// The names in `said` that the speaker spelled right after saying them.
pub fn spelled_out(said: &str) -> Vec<CorrectionCandidate> {
    crate::smart::spelled_words(said)
        .into_iter()
        .filter(|(heard, meant)| heard != meant && !is_ordinary_phrase(meant))
        .map(|(heard, replacement)| CorrectionCandidate { heard, replacement })
        .collect()
}
