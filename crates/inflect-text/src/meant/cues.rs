//! The words with which a speaker tells the dictation that something was wrong. The rules have
//! their own list for cutting by themselves. Here a model has already understood the text, and an
//! announcement only says how much of it the model may have taken out.

use super::Word;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Force {
    /// "Sorry", "no", "actually": mostly said about something else.
    Bare,
    /// "I messed that up", "I meant".
    Slip,
    /// "Change Friday to Monday in what I just said": tells what to do, wherever it was.
    Addressed,
    /// "Scratch that".
    Erases,
    /// "Let me start over".
    StartsOver,
}

impl Force {
    /// How many words before the announcement it can be about.
    pub(super) const fn reach(self) -> usize {
        match self {
            Self::Bare => 12,
            Self::Slip => 20,
            Self::Erases => 60,
            Self::Addressed | Self::StartsOver => usize::MAX,
        }
    }

    /// How many words that say something may go for it.
    pub(super) const fn most_lost(self) -> usize {
        match self {
            Self::Bare => 6,
            Self::Slip => 12,
            Self::Addressed => 10,
            Self::Erases => 60,
            Self::StartsOver => usize::MAX,
        }
    }

    /// How many words after the announcement may still belong to it.
    pub(super) const fn explains(self) -> usize {
        match self {
            Self::Addressed => 12,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Cue {
    pub(super) range: Range<usize>,
    pub(super) force: Force,
    /// The letters of a word, one by one.
    pub(super) is_spelled: bool,
}

/// Announce a slip however they are said.
const SLIPS: &[&str] = &[
    "i meant",
    "i mean",
    "i fucked",
    "i messed",
    "i screwed",
    "i botched",
    "i misspoke",
    "fucked that up",
    "messed that up",
    "screwed that up",
    "fucked it up",
    "messed it up",
    "screwed it up",
    "no wait",
    "wait no",
    "no no",
    "no sorry",
    "sorry no",
    "oh no",
    "or rather",
    "make that",
    "my bad",
    "my mistake",
    "hold on",
    "hang on",
    "i said that wrong",
    "said that wrong",
    "that's wrong",
    "that is wrong",
    "that was wrong",
    "that's not right",
    "not what i meant",
    "i should have said",
    "i should say",
    "take that back",
    "correct that",
    "fix that",
];

/// Announce one only when the speaker stopped before or after them.
const BARE: &[&str] = &[
    "no",
    "nope",
    "wait",
    "sorry",
    "actually",
    "rather",
    "oops",
    "whoops",
    "correction",
    "wrong",
    "instead",
    "shit",
    "fuck",
    "damn",
    "crap",
    "excuse me",
];

const ERASERS: &[&str] = &[
    "scratch that",
    "scratch the",
    "scrap that",
    "scrap the",
    "strike that",
    "strike the",
    "forget it",
    "forget that",
    "forget what i",
    "fuck that",
    "screw that",
    "ignore that",
    "ignore what i",
    "disregard that",
    "delete that",
    "delete the",
    "remove that",
    "remove the",
    "drop that",
    "undo that",
    "skip that",
    "cross that out",
    "take that out",
    "leave that out",
    "never mind",
    "nevermind",
    "do not say that",
    "do not write that",
    "do not type that",
];

const STARTS_OVER: &[&str] = &[
    "start over",
    "start again",
    "start that over",
    "start that again",
    "begin again",
    "try again",
    "try that again",
    "do that again",
    "say that again",
    "say it again",
    "redo that",
    "rephrase",
    "rephrase that",
    "reword that",
    "restart",
];

/// Say that the dictation is meant.
const ADDRESSED: &[&str] = &[
    "what i just said",
    "what i said",
    "i just said",
    "in the last sentence",
    "in that sentence",
    "in the first sentence",
    "in the previous sentence",
    "is spelled",
    "it's spelled",
    "that's spelled",
    "is spelt",
    "it's spelt",
    "spelled with",
];

/// Words about the slip itself, which go with the announcement.
pub(super) fn is_a_remark(word: &str) -> bool {
    matches!(
        word,
        "that"
            | "this"
            | "it"
            | "up"
            | "the"
            | "last"
            | "whole"
            | "previous"
            | "sentence"
            | "part"
            | "bit"
            | "line"
            | "thing"
            | "one"
            | "word"
            | "name"
            | "number"
            | "day"
            | "wrong"
            | "again"
            | "all"
            | "of"
            | "out"
            | "just"
            | "said"
            | "i"
            | "me"
            | "let"
            | "about"
            | "everything"
            | "fix"
            | "sorry"
            | "my"
            | "mistake"
            | "bad"
            | "oh"
            | "so"
            | "and"
            | "no"
            | "wait"
            | "fuck"
            | "fucking"
            | "shit"
            | "damn"
            | "god"
            | "actually"
            | "please"
            | "is"
            | "was"
            | "it's"
            | "that's"
    )
}

/// After "scratch that" without a pause a new sentence opens, and no thing to scratch.
fn opens(word: &str) -> bool {
    matches!(
        word,
        "just"
            | "i"
            | "we"
            | "it"
            | "he"
            | "she"
            | "they"
            | "you"
            | "let's"
            | "make"
            | "please"
            | "can"
            | "could"
            | "instead"
            | "actually"
            | "so"
    )
}

/// The announcements in `said`, in order. Nothing stands before the first word that could be wrong.
pub(super) fn cues(said: &[Word]) -> Vec<Cue> {
    let has = |phrases: &[&str], at: usize| {
        phrases
            .iter()
            .filter(|phrase| {
                phrase
                    .split(' ')
                    .enumerate()
                    .all(|(n, word)| said.get(at + n).is_some_and(|said| said.is(word)))
            })
            .map(|phrase| phrase.split(' ').count())
            .max()
    };
    let paused = |at: usize| at == 0 || said[at - 1].stops;
    let mut out = Vec::new();
    for at in 1..said.len() {
        let mut add = |len: usize, force: Force| {
            out.push(Cue {
                range: at..at + len,
                force,
                is_spelled: len > 1 && said[at..at + len].iter().all(is_a_letter),
            });
        };
        if let Some(len) = has(ERASERS, at)
            && names_the_dictation(said, at + len)
        {
            add(len, Force::Erases);
        }
        if let Some(len) = has(STARTS_OVER, at) {
            let asks = (at.saturating_sub(2)..at).any(|k| {
                matches!(
                    said[k].text.as_str(),
                    "let" | "me" | "i'll" | "let's" | "gonna"
                )
            });
            if asks || (paused(at) && said[at + len - 1].stops) {
                add(len, Force::StartsOver);
            }
        }
        if let Some(len) = has(ADDRESSED, at) {
            add(len, Force::Addressed);
        }
        if said[at].is("dictation") && (said[at].stops || paused(at)) {
            add(1, Force::Addressed);
        }
        // "Sara without an h".
        let one_letter = matches!(said[at].text.as_str(), "with" | "without")
            && said
                .get(at + 1)
                .is_some_and(|word| word.is("a") || word.is("an"))
            && said.get(at + 2).is_some_and(is_a_letter);
        if one_letter {
            add(3, Force::Addressed);
        }
        let letters = said[at..]
            .iter()
            .position(|word| !is_a_letter(word) || word.stops)
            .map_or(said.len() - at, |last| {
                last + usize::from(is_a_letter(&said[at + last]))
            });
        if letters > 1 && (paused(at) || !is_a_letter(&said[at - 1])) {
            add(letters, Force::Addressed);
        }
        if let Some(len) = has(SLIPS, at) {
            add(len, Force::Slip);
        }
        if let Some(len) = has(BARE, at)
            && (paused(at) || said[at + len - 1].stops)
        {
            add(len, Force::Bare);
        }
    }
    out
}

fn is_a_letter(word: &Word) -> bool {
    word.text.len() == 1 && word.text.as_bytes()[0].is_ascii_alphabetic()
}

/// "Delete that last sentence" and "scratch that, make it", but not "delete that last function".
fn names_the_dictation(said: &[Word], after: usize) -> bool {
    let mut at = after;
    loop {
        if said[at - 1].stops || at == said.len() {
            return true;
        }
        if !is_a_remark(&said[at].text) {
            return at == after && opens(&said[at].text);
        }
        at += 1;
    }
}
