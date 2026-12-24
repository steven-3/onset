//! What belongs together in a prompt. A line that only says something with the one before it stays
//! beside it, so a point is said once and whole: "You hit enter and it closes the keyboard. That
//! drove me crazy. It should add a line." Points of a few words are a list. Points that tell
//! something are paragraphs, and a short request is one.

use super::check::{names_something, rules_out};
use super::lines::Line;
use super::words::{is_empty_word, is_order, key, wishes, words_of};

/// A point of more words than this is hard to read at once.
const LONG_POINT: usize = 70;
/// Up to this many words, one or two points need no list.
const SHORT: usize = 45;
/// A point of this many words tells something, and is no item of a list.
const TOLD: usize = 25;
/// After "the last thing is a question", a point of up to this many words has only begun.
const HARDLY_SAID: usize = 20;
/// "The search is a mess": what follows up to this many words may say more about it.
const FEW_TO_TELL: usize = 15;
/// A point of fewer words is no paragraph.
const FEW: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Paragraph,
    Paragraphs,
    List,
}

/// The lines of each point, in the order they were said.
pub(super) fn points(lines: &[Line]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut words = 0;
    for (at, line) in lines.iter().enumerate() {
        let count = line.words();
        match out.last_mut() {
            Some(point)
                if words + count <= LONG_POINT
                    && !(line.step || line.topic || line.aside || line.follows)
                    && !point.iter().any(|&k| lines[k].step || lines[k].topic)
                    && (leads_on(&lines[at - 1].text)
                        || (leads_on(&lines[point[0]].text) && words <= HARDLY_SAID)
                        || (!opens_a_point(&line.text)
                            && (belongs(line, point.iter().map(|&k| lines[k].text.as_str()))
                                || (words <= FEW_TO_TELL
                                    && tells_more(&lines[point[0]], line))))) =>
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

/// How the points stand on the page.
pub(super) fn shape(lines: &[Line], points: &[Vec<usize>]) -> Shape {
    if let Some(step) = points.iter().position(|point| lines[point[0]].step) {
        // Steps in the middle of what somebody tells.
        return if step > 2 {
            Shape::Paragraphs
        } else {
            Shape::List
        };
    }
    let named = usize::from(lines[0].topic);
    let count: usize = lines.iter().map(Line::words).sum();
    let told: usize = points
        .iter()
        .map(|point| words_in(lines, point))
        .filter(|&words| words >= TOLD)
        .sum();
    match points.len() - named {
        0 | 1 => Shape::Paragraph,
        2 if named == 0 && count <= SHORT => Shape::Paragraph,
        _ if told * 2 >= count => Shape::Paragraphs,
        // One dash alone is no list.
        2 if named == 0 => Shape::Paragraphs,
        _ => Shape::List,
    }
}

fn words_in(lines: &[Line], point: &[usize]) -> usize {
    point.iter().map(|&k| lines[k].words()).sum()
}

/// Points of a few words beside the ones they were said with.
pub(super) fn paragraphs(lines: &[Line], points: Vec<Vec<usize>>) -> Vec<Vec<usize>> {
    let words = |point: &[usize]| words_in(lines, point);
    let mut out: Vec<Vec<usize>> = Vec::new();
    for point in points {
        let first = &lines[point[0]];
        match out.last_mut() {
            Some(before) if first.step || lines[before[0]].step => out.push(point),
            Some(before)
                if (before.len() == 1 && lines[before[0]].topic)
                    || (words(&point) < FEW
                        && words(before) + words(&point) <= LONG_POINT
                        && !(first.topic || first.aside || opens_a_point(&first.text))) =>
            {
                before.extend(point);
            }
            _ => out.push(point),
        }
    }
    out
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
fn opens_a_point(text: &str) -> bool {
    let words = words_of(text);
    let word = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    match word(0) {
        "separately" | "secondly" | "finally" | "lastly" | "another" | "next" | "first"
        | "second" | "third" => true,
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

fn belongs<'a>(line: &Line, point: impl Iterator<Item = &'a str>) -> bool {
    let first = line.joined.split([' ', ',']).next().unwrap_or_default();

    // "But the search is a mess" goes on to the search.
    let but = first.eq_ignore_ascii_case("but") && !opens_with_a_thing(&line.text);
    but || points_back(&line.text) || is_about(&line.text, point)
}

fn opens_with_a_thing(text: &str) -> bool {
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
    tells(&first.text)
        && tells(&line.text)
        && matches!(
            words.first().map_or("", |word| word.lower.as_str()),
            "you" | "i" | "we" | "when" | "whenever" | "if" | "sometimes"
        )
}

/// Whether the first thing `text` speaks of was named before: "That drove me crazy", "I think it's
/// because we wait", "Look into that and fix it", "Find out why".
fn points_back(text: &str) -> bool {
    let words = words_of(text);
    let lower = |at: usize| words.get(at).map_or("", |word| word.lower.as_str());
    for (at, word) in words.iter().enumerate() {
        let before = if at > 0 { lower(at - 1) } else { "" };
        let next = lower(at + 1);
        match word.lower.as_str() {
            // "It would be nice if the header ..."
            "it" => {
                return !(matches!(next, "would" | "might" | "could")
                    && lower(at + 2) == "be"
                    && words[at..].iter().any(|word| word.lower == "if"));
            }
            "its" | "it's" | "it'll" | "it'd" | "they" | "they're" | "them" | "their" | "he"
            | "she" | "him" | "his" | "her" | "instead" | "both" | "ones" => return true,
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
        .filter(|word| !is_empty_word(&word.lower))
        .map(|word| key(&word.lower))
        .collect()
}
