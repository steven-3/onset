//! What belongs together in a prompt. A line that only says something with the one before it stays
//! beside it, so a point is said once and whole: "You hit enter and it closes the keyboard. That
//! drove me crazy. It should add a line." `layout.rs` says how the points stand on the page.

use super::check::{names_something, rules_out};
use super::lines::Line;
use super::words::{is_empty_word, is_order, key, order_of, wishes, words_of};

/// A point of more words than this is hard to read at once.
pub(super) const LONG_POINT: usize = 70;
/// After "the last thing is a question", a point of up to this many words has only begun.
const HARDLY_SAID: usize = 20;
/// "The search is a mess": what follows up to this many words may say more about it.
const FEW_TO_TELL: usize = 15;
/// "I'm good at chess. I'm bad at cards.": two sentences this short are one thought.
const A_FEW_WORDS: usize = 8;

/// The lines of each point, in the order they were said.
pub(super) fn points(lines: &[Line]) -> Vec<Vec<usize>> {
    let row = in_a_row(lines);
    let asks_for_a_text = lines.first().is_some_and(wants_something_made);
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut words = 0;
    for (at, line) in lines.iter().enumerate() {
        let count = line.words();
        match out.last_mut() {
            Some(point)
                if words + count <= LONG_POINT
                    && !(line.step || line.topic || line.aside || line.follows)
                    && !point.iter().any(|&k| lines[k].step || lines[k].topic)
                    && row[at].is_none()
                    // "When an order has both" is about the first one too.
                    && !(point.iter().any(|&k| row[k].is_some_and(|nth| nth > 0))
                        && speaks_of_both(&line.text))
                    && (goes_on_with(lines, point, at, asks_for_a_text)
                        || (leads_on(&lines[point[0]].text) && words <= HARDLY_SAID)
                        // What is said between "the first one" and "the second one".
                        || (row[at..].iter().any(Option::is_some)
                            && point.iter().any(|&k| row[k].is_some())
                            && !opens_a_point(&line.text))
                        || (words <= FEW_TO_TELL
                            && !opens_a_point(&line.text)
                            && tells_more(&lines[point[0]], line))) =>
            {
                point.push(at);
                words += count;
            }
            _ => {
                out.push(vec![at]);
                words = count;
            }
        }
    }
    out
}

/// Whether the line at `at` says something only with the ones of `point`, which stand before it.
fn goes_on_with(lines: &[Line], point: &[usize], at: usize, asks_for_a_text: bool) -> bool {
    let (line, last) = (&lines[at], &lines[at - 1]);
    if leads_on(&last.text) {
        return true;
    }
    if opens_a_point(&line.text) {
        return false;
    }
    let first = line.joined.split([' ', ',']).next().unwrap_or_default();
    let opener = |word: &str| first.eq_ignore_ascii_case(word);
    // "But the search is a mess" goes on to the search.
    if opener("but") && !opens_with_a_thing(&line.text) {
        return true;
    }
    // "So maybe we need a limit" draws from what was said.
    let second = words_of(&line.text).get(1).map(|word| word.lower.clone());
    if opener("for") && second.is_some_and(|word| word == "example" || word == "instance") {
        return true;
    }
    if opener("so") && !line.text.ends_with('?') && draws_from(&line.text) {
        return true;
    }
    let asks = |line: &Line| line.text.ends_with('?');
    if asks(last) && !asks(line) && answers(&line.text) {
        return true;
    }
    // "Write an ad. ... The number is 12. Don't make it sound like a bank.": "it" is the ad.
    // "Call it Otto" says what the thing just named is.
    let names = opener("call") || opener("name");
    if asks_for_a_text
        && is_order(&line.text)
        && !is_order(&last.text)
        && !names
        && !names_those(&line.text)
    {
        return false;
    }
    if points_back(&line.text) || is_one_more_of_a_kind(&last.text, &line.text) {
        return true;
    }
    // A new question is a new point, also when it names something that was named.
    let told: usize = point.iter().map(|&k| lines[k].words()).sum();
    if asks(line) && told > HARDLY_SAID {
        return false;
    }
    says_why(&last.text, &line.text)
        || is_about(
            &line.text,
            point
                .iter()
                .map(|&k| lines[k].text.as_str())
                // "Three lists: the open ones, the late ones, and the old ones" names what the
                // next lines are about, one after the other.
                .filter(|text| !(text.contains(':') && text.contains(','))),
        )
}

fn speaks_of_both(text: &str) -> bool {
    words_of(text)
        .iter()
        .take(6)
        .any(|word| matches!(word.lower.as_str(), "both" | "either" | "neither"))
}

/// "The first one ...", "The second one ...": which one each line begins, when at least two are
/// said in their order.
pub(super) fn in_a_row(lines: &[Line]) -> Vec<Option<usize>> {
    let mut out = vec![None; lines.len()];
    let mut run: Vec<usize> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        match ordinal(&line.text) {
            Some(which) if which == run.len() => run.push(at),
            Some(0) if run.len() < 2 => run = vec![at],
            _ => {}
        }
    }
    if run.len() > 1 {
        for (which, at) in run.into_iter().enumerate() {
            out[at] = Some(which);
        }
    }
    out
}

/// 0 for "The first one is slow", "First topic, the letter".
pub(super) fn ordinal(text: &str) -> Option<usize> {
    let words = words_of(text);
    let at = usize::from(words.first()?.lower == "the");
    ["first", "second", "third", "fourth", "fifth", "sixth"]
        .iter()
        .position(|which| words.get(at).is_some_and(|word| word.lower == *which))
}

/// "Write me a letter", "I need a plan for the summer": what comes next says how it should be.
pub(super) fn wants_something_made(line: &Line) -> bool {
    let words = words_of(&line.text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    match word(0) {
        "write" | "draft" | "create" | "plan" | "design" | "draw" | "build" => true,
        "find" | "make" | "give" | "help" => matches!(word(1), "me" | "us" | "a" | "an"),
        "can" | "could" => {
            word(1) == "you" && matches!(word(2), "make" | "plan" | "design" | "draw" | "build")
        }
        "i" | "we" => matches!(word(1), "need" | "want") && matches!(word(2), "a" | "an"),
        "what" => word(1) == "i" && matches!(word(2), "need" | "want") && word(3) == "is",
        _ => false,
    }
}

/// "Maybe we need a limit", "I'd rather wait".
fn draws_from(text: &str) -> bool {
    let words = words_of(text);
    words
        .first()
        .is_some_and(|word| matches!(word.lower.as_str(), "maybe" | "i" | "i'd" | "i'm" | "we"))
        && !is_order(text)
}

/// "I'd say keep both", "I think so", "If so, that's bad" after a question.
fn answers(text: &str) -> bool {
    let words = words_of(text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    match word(0) {
        "yes" | "no" | "probably" | "because" => true,
        "if" => matches!(word(1), "so" | "not" | "yes" | "no"),
        "i" => matches!(word(1), "think" | "guess" | "don't" | "believe" | "suppose"),
        "i'd" => word(1) == "say",
        _ => false,
    }
}

/// "Take that out", "call them": what the order is about was said just before.
fn names_those(text: &str) -> bool {
    words_of(text).iter().take(4).any(|word| {
        matches!(
            word.lower.as_str(),
            "that" | "this" | "those" | "these" | "them" | "him" | "her" | "there"
        )
    })
}

/// "I'm good at chess. I'm bad at cards.", "I have the receipts. I kept the box."
fn is_one_more_of_a_kind(last: &str, text: &str) -> bool {
    let of_me = |text: &str| {
        let words = words_of(text);
        words.len() <= A_FEW_WORDS
            && words.first().is_some_and(|word| {
                matches!(
                    word.lower.as_str(),
                    "i" | "i'm" | "i've" | "we" | "we're" | "we've"
                )
            })
            && !wishes(text)
            && !text.ends_with('?')
    };
    // "The same for the other page."
    let words = words_of(text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    let same = match word(0) {
        "the" => word(1) == "same" && matches!(word(2), "for" | "in" | "on" | "with" | "goes"),
        "same" => true,
        _ => false,
    };
    // "Same style as on the other page" says how the thing should be.
    same && word(1) != "style" || (of_me(last) && of_me(text))
}

/// "Don't merge them. Merging text has never gone well."
fn says_why(last: &str, text: &str) -> bool {
    let words = words_of(text);
    let Some(doing) = words.first().filter(|word| word.lower.ends_with("ing")) else {
        return false;
    };
    words_of(last)
        .iter()
        .any(|word| !is_empty_word(&word.lower) && key(&word.lower) == key(&doing.lower))
}

/// "Now the stuff that's not good.", "The last thing, and this is more of a question.": what it
/// is about comes next.
fn leads_on(text: &str) -> bool {
    let words = words_of(text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    words.len() <= 10
        && text.ends_with('.')
        && matches!(
            (word(0), word(1), word(2)),
            ("now" | "then", "the", _) | ("the", "last" | "other" | "next" | "first", "thing")
        )
}

/// Words by which a speaker goes on to something else.
pub(super) fn opens_a_point(text: &str) -> bool {
    let words = words_of(text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    match word(0) {
        "separately" | "secondly" | "finally" | "lastly" | "another" | "next" | "first"
        | "second" | "third" => true,
        // "Back to the letter".
        "back" => word(1) == "to",
        "going" => word(1) == "back" && word(2) == "to",
        // "Otherwise nobody finds it" needs what was said, "otherwise go ahead" does not.
        "otherwise" => is_order(text[words[0].end..].trim_start_matches([',', ' '])),
        // "When you're done with that, compare the two."
        "when" | "once" => {
            matches!(word(1), "you're" | "that's" | "it's" | "this") && word(2) == "done"
        }
        "what" => word(1) == "i" && matches!(word(2), "want" | "need" | "would" | "really"),
        "the" => matches!(word(1), "last" | "other" | "next" | "first") && word(2) == "thing",
        _ => leads_on(text) || is_about_all(text),
    }
}

/// "Fix all of them", "do both today": it is about every point before it.
fn is_about_all(text: &str) -> bool {
    let words = words_of(text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    is_order(text)
        && (1..words.len().min(6)).any(|at| {
            matches!(word(at), "all" | "both")
                && matches!(
                    word(at + 1),
                    "of" | "these" | "those" | "three" | "four" | "" | "and"
                )
        })
}

pub(super) fn opens_with_a_thing(text: &str) -> bool {
    let words = words_of(text);
    words.len() > 1
        && matches!(words[0].lower.as_str(), "the" | "my" | "our" | "a" | "an")
        && !is_empty_word(&words[1].lower)
}

/// "The search is a mess. You type a title and you get every book": what happens, after the few
/// words that say of what.
fn tells_more(first: &Line, line: &Line) -> bool {
    let words = words_of(&line.text);
    let tells = |text: &str| !is_order(text) && !wishes(text) && !text.ends_with('?');
    // "I'm bad at cards. I have two hours a day": the second says nothing of cards.
    (opens_with_a_thing(&first.text) || first.text.starts_with("There"))
        && tells(&first.text)
        && tells(&line.text)
        && matches!(
            words.first().map_or("", |word| word.lower.as_str()),
            "you" | "i" | "we" | "when" | "whenever" | "if" | "sometimes"
        )
}

/// Whether the first thing `text` speaks of was named before: "That drove me crazy", "I think it's
/// because we wait", "Look into that and fix it", "Find out why".
pub(super) fn points_back(text: &str) -> bool {
    let words = words_of(text);
    let lower = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    // The verb of an order: "mention" in "don't mention that".
    let verb = order_of(text).and_then(|verb| {
        let at = words.iter().position(|word| word.lower == verb)?;
        Some(
            at + usize::from(matches!(
                verb.as_str(),
                "don't" | "never" | "let's" | "double"
            )),
        )
    });
    for (at, word) in words.iter().enumerate() {
        let before = if at > 0 { lower(at - 1) } else { "" };
        let next = lower(at + 1);
        match word.lower.as_str() {
            // "It would be nice if the header ..."
            "it" => {
                // "It might rain on Sunday."
                let weather = words[at + 1..].iter().take(3).any(|word| {
                    matches!(
                        word.lower.as_str(),
                        "rain" | "rains" | "raining" | "snow" | "snows"
                    )
                });
                return !weather
                    && !(matches!(next, "would" | "might" | "could")
                        && lower(at + 2) == "be"
                        && words[at..].iter().any(|word| word.lower == "if"));
            }
            "its" | "it's" | "it'll" | "it'd" | "they" | "they're" | "them" | "their" | "he"
            | "he's" | "he'll" | "she's" | "she'll" | "they'll" | "she" | "him" | "his" | "her"
            | "instead" | "both" | "ones" => return true,
            // "There's this gap" names something new, and "this button" may be the one in sight.
            "this" | "these" => {
                return is_empty_word(next) || next.is_empty();
            }
            "those" => return true,
            // "I think that the page ...", "make sure that users ...", "everything that breaks".
            "that" | "that's" => {
                let joins = matches!(
                    before,
                    "think"
                        | "sure"
                        | "say"
                        | "says"
                        | "know"
                        | "hope"
                        | "mean"
                        | "means"
                        | "everything"
                        | "something"
                        | "anything"
                        | "nothing"
                        | "all"
                        | "so"
                );
                if !joins {
                    return true;
                }
            }
            // "There are maybe 20 of those."
            "there"
                if words[at..].windows(2).any(|two| {
                    two[0].lower == "of"
                        && matches!(two[1].lower.as_str(), "those" | "them" | "these")
                }) =>
            {
                return true;
            }
            // "Is there a way to see it?"
            "there" if matches!(before, "is" | "are" | "was" | "were" | "isn't" | "aren't") => {}
            "there" => {
                if !matches!(
                    next,
                    "is" | "are" | "was" | "were" | "should" | "must" | "has"
                ) {
                    return true;
                }
            }
            // "I already saw a few."
            "few" | "some" | "none" | "more" if at + 1 == words.len() => return true,
            "a" if next == "few" => {}
            "the" | "a" | "an" | "my" | "our" | "your" | "every" | "each" | "another" | "any"
            | "some" | "all" | "no" | "one" => {
                if !next.is_empty() && !is_empty_word(next) {
                    return false;
                }
            }
            "like" | "because" if at == 0 => return true,
            // "I lost two of them".
            _ if next == "of" => {}
            _ if word.is_hard() => return false,
            // "Don't write dream home, everybody writes that" names it itself.
            _ if verb.is_some_and(|verb| at > verb)
                && !is_empty_word(&word.lower)
                && word.lower.len() > 3
                && !word.lower.ends_with("ly") =>
            {
                return false;
            }
            // "Users can't sign in because it hangs."
            _ if at == 0
                && !is_empty_word(&word.lower)
                && !matches!(
                    word.lower.as_str(),
                    "right" | "maybe" | "nobody" | "currently"
                )
                && !is_order(text) =>
            {
                return false;
            }
            _ => {}
        }
    }
    is_order(text) && !names_something(text) && !rules_out(text)
}

/// Whether `text` goes on about a thing the point has named: "the first result was a playlist and
/// the band was eighth", "the band should come first". "The cancel button" is not "the save
/// button".
fn is_about<'a>(text: &str, point: impl Iterator<Item = &'a str>) -> bool {
    let things = things_in(text);
    !things.is_empty()
        && point
            .into_iter()
            .any(|before| things_in(before).iter().any(|thing| things.contains(thing)))
}

/// "The band", "a photo", "the actual band": what a text speaks of, by the word after its article.
fn things_in(text: &str) -> Vec<String> {
    let words = words_of(text);
    let says_which = |word: &str| {
        matches!(
            word,
            "actual" | "whole" | "entire" | "same" | "new" | "old" | "current" | "real" | "right"
        )
    };
    (1..words.len())
        .filter(|&at| {
            matches!(
                words[at - 1].lower.as_str(),
                "the" | "a" | "an" | "my" | "our" | "your" | "that" | "this" | "no"
            )
        })
        .filter_map(|at| {
            let at = at + usize::from(says_which(&words[at].lower));
            words.get(at)
        })
        .filter(|word| !is_empty_word(&word.lower) && word.lower != "ones")
        .map(|word| key(&word.lower))
        .collect()
}
