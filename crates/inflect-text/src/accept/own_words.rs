//! Whether an edit is the speaker's own words, in the speaker's order, with nothing gone that
//! says something. One rule for every way an edit can change what was meant: a word moved
//! ("take off the box lid"), a preposition traded, an "if" or an "or" lost, a clause cut as
//! padding. What may go is listed; every other word stays.

use super::prompt::{so_says_what_for, word_stem};
use super::{RejectReason, expanded_words, small_number_word};
use std::collections::HashMap;

/// Words an edit may leave out anywhere and may put in to join what it cut.
const SAYS_NOTHING: &[&str] = &["and", "the", "a", "an"];

/// More words an edit may leave out: they stress or join.
const MAY_GO: &[&str] = &[
    "so", "just", "then", "really", "like", "um", "uh", "er", "hmm",
];

/// Words that say nothing at the start of a sentence or after a pause: "well, it's late, right?"
const MAY_GO_ASIDE: &[&str] = &["well", "right", "now"];

/// Words that hold for the rest of their sentence, so no part after one may become a sentence
/// of its own: "make sure it fits and the colours match".
const HOLDS_THE_REST: &[&str] = &[
    "if", "unless", "until", "except", "without", "instead", "when", "while", "because", "only",
    "or", "sure", "check", "ensure", "want", "see", "that", "whether", "not", "never",
];

/// How near a word an edit leaves out must be said again, when the edit keeps it there.
const SAID_NEARBY: usize = 12;

/// Past this many word pairs the two texts are not lined up. About 2,000 words each.
const MAX_PAIRS: usize = 4_000_000;

/// What `wrote` did to the words of `said`, or `None` when it only tightened them. `fluff` is
/// true for each byte of `said` that is part of a phrase an edit may cut.
pub(super) fn changes_what_was_said(
    said: &str,
    fluff: &[bool],
    wrote: &str,
) -> Option<RejectReason> {
    let (spoken, edited) = (words_of(said), words_of(wrote));
    let keys = |words: &[Word]| -> Vec<String> { words.iter().map(|w| w.key.clone()).collect() };
    let (spoken_keys, edited_keys) = (keys(&spoken), keys(&edited));
    let Some(partners) = line_up(&spoken_keys, &edited_keys) else {
        return Some(RejectReason::DroppedContent);
    };

    let mut kept = vec![false; edited.len()];
    for &partner in partners.iter().flatten() {
        kept[partner] = true;
    }
    let brought_in = edited
        .iter()
        .zip(&kept)
        .any(|(word, kept)| !kept && !SAYS_NOTHING.contains(&word.text.as_str()));
    if brought_in {
        return Some(RejectReason::ChangedOrder);
    }

    let gone: Vec<bool> = partners.iter().map(Option::is_none).collect();
    let is_fluff = |at: usize| fluff.get(spoken[at].start).copied().unwrap_or(false);
    let lost = (0..spoken.len()).any(|at| {
        let word = spoken[at].text.as_str();
        let aside = spoken[at].opens || (at > 0 && spoken[at - 1].pauses);
        let may_go = (MAY_GO.contains(&word)
            && !opens_a_thought(&spoken, at)
            && !(word == "so" && draws_a_conclusion(&spoken, at)))
            || (MAY_GO_ASIDE.contains(&word) && aside);
        gone[at]
            && !is_fluff(at)
            && !SAYS_NOTHING.contains(&word)
            && !may_go
            && !said_again(&spoken_keys, &gone, at)
    });
    if lost {
        return Some(RejectReason::DroppedContent);
    }

    // Two sentences do not become one, nor one two when its first part holds for the second.
    let mut before: Option<(usize, usize)> = None;
    let mut holds = false;
    for (at, partner) in partners.iter().enumerate() {
        holds &= !spoken[at].opens;
        if let &Some(partner) = partner {
            if let Some((from, to)) = before {
                let ended = spoken[from + 1..=at].iter().any(|word| word.opens);
                let ends = edited[to + 1..=partner].iter().any(|word| word.opens);
                if (ended && !ends) || (ends && !ended && holds) {
                    return Some(RejectReason::ChangedOrder);
                }
            }
            before = Some((at, partner));
        }
        holds |= !is_fluff(at) && HOLDS_THE_REST.contains(&spoken[at].text.as_str());
    }
    None
}

/// The word at `at`, which the edit left out, is said again there and kept: the later copy at
/// once after the words that went, or the earlier one with nothing but repeats between.
fn said_again(spoken: &[String], gone: &[bool], at: usize) -> bool {
    let from = (0..at).rev().find(|&k| !gone[k]).map_or(0, |k| k + 1);
    let to = (at..spoken.len())
        .find(|&k| !gone[k])
        .unwrap_or(spoken.len());
    let same = |k: usize| !gone[k] && spoken[k] == spoken[at];
    let repeats = |kept: usize| (from..to).any(|j| spoken[j] == spoken[kept]);
    (to..spoken.len().min(to + (to - from) + 2)).any(same)
        || (at.saturating_sub(SAID_NEARBY)..at)
            .any(|k| same(k) && (k + 1..at).filter(|&j| !gone[j]).all(repeats))
}

/// "It's late, so we stop", "so it doesn't tip over": what follows is the reason's result or the
/// aim. At the start of a sentence "so" mostly only begins, and "so slow" stresses.
fn draws_a_conclusion(spoken: &[Word], at: usize) -> bool {
    let rest: Vec<String> = spoken[at + 1..]
        .iter()
        .take_while(|word| !word.opens)
        .take(3)
        .map(|word| word.text.clone())
        .collect();
    let word = |k: usize| rest.get(k).map_or("", String::as_str);
    // The words of "doesn't" stand apart here.
    let denied = word(2) == "not" && matches!(word(1), "do" | "does") && word(0) != "i";
    if denied || so_says_what_for(&rest) {
        return true;
    }
    // "Um, so the lid is stuck" only begins.
    let said = at >= 2 && !spoken[at].opens && !spoken[at - 1].opens;
    let joins = said && spoken[at - 1].pauses;
    let subject = rest.first().is_some_and(|word| {
        matches!(
            word.as_str(),
            "i" | "we" | "you" | "it" | "they" | "he" | "she" | "the" | "that" | "there" | "this"
        )
    });
    joins && subject
}

struct Word {
    text: String,
    /// What two forms of one word share: "checking" and "check", "20" and "twenty".
    key: String,
    start: usize,
    /// It starts a line or a sentence.
    opens: bool,
    /// A comma follows it.
    pauses: bool,
}

/// "It's like, okay, rent could go up": without "like" what was thought runs into "it's".
fn opens_a_thought(spoken: &[Word], at: usize) -> bool {
    let word = |back: usize| at.checked_sub(back).map_or("", |k| spoken[k].text.as_str());
    word(0) == "like"
        && spoken[at].pauses
        && matches!(word(1), "is" | "am" | "are" | "was" | "were")
        && matches!(word(2), "i" | "you" | "we" | "they" | "he" | "she" | "it")
}

fn words_of(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut opens = true;
    let mut token_start = 0;
    for token in text.split_inclusive(char::is_whitespace) {
        let start = token_start + token.find(char::is_alphanumeric).unwrap_or(0);
        token_start += token.len();
        let body = token.trim_end();
        let words = expanded_words(body);
        // A list's own numbers and dashes are no words.
        let marker = opens
            && body
                .strip_suffix('.')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !marker {
            for word in words {
                push_word(&mut out, &word, start, opens);
                opens = false;
            }
            if let Some(last) = out.last_mut() {
                last.pauses |= body.ends_with(',');
            }
        }
        opens |= token.contains('\n')
            || body
                .trim_end_matches(['"', '\'', '”', '’', ')'])
                .ends_with(['.', '?', '!']);
    }
    out
}

fn push_word(out: &mut Vec<Word>, word: &str, start: usize, opens: bool) {
    let mut push = |text: &str, key: &str, opens: bool| {
        out.push(Word {
            text: text.to_owned(),
            key: key.to_owned(),
            start,
            opens,
            pauses: false,
        });
    };
    if let Some(subject) = word.strip_suffix("'s").filter(|subject| {
        matches!(
            *subject,
            "it" | "that" | "there" | "he" | "she" | "what" | "who" | "where" | "how" | "here"
        )
    }) {
        push(subject, word_stem(subject), opens);
        push("is", "is", false);
        return;
    }
    let number = (0..=20)
        .chain((30..=100).step_by(10))
        .chain([1000])
        .find(|&n| small_number_word(n) == Some(word));
    match number {
        Some(n) => push(word, &n.to_string(), opens),
        None => push(word, word_stem(word), opens),
    }
}

/// For each word of `said`, the word of `wrote` it became, by the longest run of words both hold
/// in the same order. `None` when the texts are too long to line up.
pub(super) fn line_up(said: &[String], wrote: &[String]) -> Option<Vec<Option<usize>>> {
    // Most of an edit is a copy: only what stands between the copied ends is worked out.
    let same = |(a, b): &(&String, &String)| a == b;
    let head = said.iter().zip(wrote).take_while(same).count();
    let (rest, new) = (&said[head..], &wrote[head..]);
    let tail = rest
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(same)
        .count();
    let (rest, new) = (&rest[..rest.len() - tail], &new[..new.len() - tail]);
    if rest.len().checked_mul(new.len())? > MAX_PAIRS {
        return None;
    }

    // A number for each word, so that comparing two takes no time.
    let mut numbers: HashMap<&str, u32> = HashMap::new();
    let mut number = |word| {
        let next = u32::try_from(numbers.len()).unwrap_or(u32::MAX);
        *numbers.entry(word).or_insert(next)
    };
    let ours: Vec<u32> = rest.iter().map(|word| number(word)).collect();
    let theirs: Vec<u32> = new.iter().map(|word| number(word)).collect();
    let width = theirs.len() + 1;
    // longest[i * width + j]: the longest common run of ours[i..] and theirs[j..].
    let mut longest = vec![0u16; (ours.len() + 1) * width];
    for i in (0..ours.len()).rev() {
        let (row, below) = longest[i * width..].split_at_mut(width);
        for j in (0..theirs.len()).rev() {
            row[j] = if ours[i] == theirs[j] {
                below[j + 1] + 1
            } else {
                below[j].max(row[j + 1])
            };
        }
    }

    let mut partners: Vec<Option<usize>> = (0..head).map(Some).collect();
    let (mut i, mut j) = (0, 0);
    while i < ours.len() {
        if j < theirs.len() && ours[i] == theirs[j] {
            partners.push(Some(head + j));
            i += 1;
            j += 1;
        } else if j == theirs.len() || longest[(i + 1) * width + j] >= longest[i * width + j + 1] {
            partners.push(None);
            i += 1;
        } else {
            j += 1;
        }
    }
    partners.extend((wrote.len() - tail..wrote.len()).map(Some));
    Some(partners)
}
