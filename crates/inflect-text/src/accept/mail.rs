//! What a Professional edit owes the words it was given, beyond the checks every edit passes.

use super::{
    GRAMMAR_WORDS, STOP_AND_FILLER_WORDS, expanded_words, letters_and_digits, same_word_family,
};
use crate::learn::is_ordinary;

/// Words that say little enough for an edit to drop them, and spoken short forms it writes out.
const MAY_GO: &[&str] = &[
    "anyway",
    "anyways",
    "basically",
    "cause",
    "definitely",
    "gonna",
    "gotta",
    "guess",
    "honestly",
    "kinda",
    "literally",
    "lot",
    "lots",
    "obviously",
    "sorta",
    "stuff",
    "thing",
    "things",
    "totally",
    "wanna",
    "yeah",
];

/// `wrote` leaves out a word of `said` that says something and stands nowhere else in it: the
/// hotel of "as for the hotel, we have a rate".
pub(super) fn loses_a_word(said: &str, wrote: &str) -> bool {
    let kept = expanded_words(wrote);
    let run = letters_and_digits(wrote);
    let spoken = expanded_words(said);
    spoken.iter().enumerate().any(|(at, word)| {
        let short = word.chars().count() < 4;
        // "log in page" as "login page". A short word may stand in a longer one by chance.
        let joined = if short {
            let with_next = spoken.get(at + 1).map(|next| format!("{word}{next}"));
            with_next.is_some_and(|both| kept.contains(&both))
        } else {
            run.contains(word.as_str())
        };
        word.chars().count() >= 3
            && word.chars().all(char::is_alphabetic)
            && ![STOP_AND_FILLER_WORDS, GRAMMAR_WORDS, MAY_GO]
                .iter()
                .any(|list| list.contains(&word.as_str()))
            && !joined
            // A word that is none ("sektor") may be a name the edit spells right.
            && is_ordinary(word)
            && !kept.iter().any(|other| same_word_family(word, other))
    })
}

/// `wrote` with the quotation mark at its start or end that `said` has there and the edit left
/// out: a quotation cut into pieces has one mark in each. None when another one is missing.
pub(super) fn with_quotes_of(said: &str, wrote: &str) -> Option<String> {
    const MARKS: [char; 3] = ['"', '“', '”'];
    let count = |text: &str| text.matches(MARKS).count();
    let mut out = wrote.to_owned();
    if let Some(mark) = said.chars().next().filter(|c| MARKS.contains(c))
        && !wrote.starts_with(MARKS)
    {
        out.insert(0, mark);
    }
    if let Some(mark) = said.chars().last().filter(|c| MARKS.contains(c))
        && !wrote.ends_with(MARKS)
    {
        out.push(mark);
    }
    (count(&out) == count(said)).then_some(out)
}

const PEOPLE: &[&[&str]] = &[
    &["i", "me", "my", "mine", "myself"],
    &["you", "your", "yours", "yourself"],
    &["we", "us", "our", "ours", "ourselves"],
    &["he", "him", "his", "himself"],
    &["she", "her", "hers", "herself"],
];

/// `wrote` says of one person what `said` says of another: "you read the chapter" for "I read
/// the chapter". One of them is in it more often, and one less.
pub(super) fn changes_who(said: &str, wrote: &str) -> bool {
    let times = |text: &str| -> Vec<usize> {
        let mut times = vec![0; PEOPLE.len()];
        for word in text.split(|c: char| !c.is_alphanumeric()) {
            let word = word.to_lowercase();
            if let Some(who) = PEOPLE.iter().position(|who| who.contains(&word.as_str())) {
                times[who] += 1;
            }
        }
        times
    };
    let (before, after) = (times(said), times(wrote));
    let changed = |by: fn(&usize, &usize) -> bool| before.iter().zip(&after).any(|(b, a)| by(b, a));
    changed(|before, after| after > before) && changed(|before, after| after < before)
}

/// `wrote`, with "I'm" where the speaker said "I'm" and the edit wrote it out. People's mails
/// have short forms, and a small model writes some of them out and leaves others.
pub(super) fn with_contractions_of(said: &str, wrote: &str) -> String {
    let words = |text: &str| -> Vec<String> {
        text.split_whitespace()
            .map(|word| {
                word.trim_matches(|c: char| !c.is_alphanumeric())
                    .replace('’', "'")
                    .to_lowercase()
            })
            .collect()
    };
    let spoken = words(said);
    if !spoken.iter().any(|word| word.contains('\'')) {
        return wrote.to_owned();
    }
    let mut out = String::with_capacity(wrote.len());
    let mut chunks = wrote.split_inclusive(char::is_whitespace).peekable();
    let mut before = String::new();
    while let Some(chunk) = chunks.next() {
        let first = chunk.trim_end();
        let gap = &chunk[first.len()..];
        let short = chunks
            .peek()
            .filter(|_| gap == " " && first.chars().all(char::is_alphanumeric))
            .and_then(|next| {
                let core = next.trim_end();
                let tail = core.trim_start_matches(char::is_alphanumeric);
                let short = shortened(&first.to_lowercase(), &core[..core.len() - tail.len()])?;
                // The speaker said it so at this place: after the same word, or as an opening.
                let there = spoken.iter().enumerate().any(|(at, word)| {
                    *word == short && (at == 0 || before.is_empty() || spoken[at - 1] == before)
                });
                let written_out =
                    |pair: &[String]| shortened(&pair[0], &pair[1]).is_some_and(|s| s == short);
                (there && !spoken.windows(2).any(written_out))
                    .then(|| short[first.len()..].to_owned())
            });
        match short {
            Some(end) => {
                let next = chunks.next().unwrap_or_default();
                let core = next.trim_end();
                let tail = core.trim_start_matches(char::is_alphanumeric);
                out.push_str(first);
                out.push_str(&end);
                out.push_str(tail);
                out.push_str(&next[core.len()..]);
                before = format!("{}{end}", first.to_lowercase());
            }
            None => {
                out.push_str(chunk);
                before = first
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .replace('’', "'")
                    .to_lowercase();
            }
        }
    }
    out
}

/// "I" and "am" as "i'm".
fn shortened(first: &str, second: &str) -> Option<String> {
    let end = match second.to_lowercase().as_str() {
        "am" if first == "i" => "'m",
        "are" => "'re",
        "have" => "'ve",
        "will" => "'ll",
        "would" => "'d",
        "is" => "'s",
        "not" if !matches!(first, "am" | "can" | "i" | "will") => "n't",
        _ => return None,
    };
    Some(format!("{first}{end}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_forms_stay_as_they_were_said() {
        for (said, wrote, kept) in [
            (
                "I'm writing about the leak.",
                "I am writing about the leak.",
                "I'm writing about the leak.",
            ),
            (
                "I'm late and I've no key.",
                "I am late, and I have no key.",
                "I'm late, and I've no key.",
            ),
            (
                "We don't have it.",
                "We do not have it.",
                "We don't have it.",
            ),
            (
                "I am here. I'm late.",
                "I am here. I'm late.",
                "I am here. I'm late.",
            ),
            (
                "It's done, they're here.",
                "It is done; they are here.",
                "It's done; they're here.",
            ),
            ("We will come.", "We will come.", "We will come."),
        ] {
            assert_eq!(with_contractions_of(said, wrote), kept);
        }
    }

    #[test]
    fn a_word_that_says_something_is_missed() {
        let said = "As for the hotel, we have a red room until Monday.";
        assert!(loses_a_word(said, "We have a red room until Monday."));
        assert!(loses_a_word(
            said,
            "As for the hotel, we have a room until Monday."
        ));
        assert!(!loses_a_word(
            said,
            "For the hotel, we have a red room until Monday."
        ));
        assert!(!loses_a_word(
            "We basically need, we need a van.",
            "We need a van."
        ));
        assert!(!loses_a_word(
            "A lot of people asked for it.",
            "Many people asked for it."
        ));
    }
}
