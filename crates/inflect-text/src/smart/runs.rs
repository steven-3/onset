//! Numbers said one digit or one group at a time: "four seven two nine" is "4729", "port fifty
//! four thirty two" is "port 5432", "fifty fifty" is "50/50" and "twenty four seven" is "24/7".
//! Runs before filler removal, which takes "five five five" for a stutter.

use super::counts::counts_something;
use super::numbers::{is_number, parse_phrase};
use super::words::{Out, Word, split};

/// Words shortly before a run of digits that say it is a code or a phone number.
const CUES: &[&str] = &[
    "code",
    "pin",
    "number",
    "number's",
    "password",
    "passcode",
    "extension",
    "id",
    "zip",
    "call",
    "dial",
    "phone",
    "text",
    "room",
    "ticket",
    "error",
    "port",
    "flight",
    "account",
];

/// The cues of a phone number, which is written in groups.
const PHONE_CUES: &[&str] = &["number", "number's", "call", "dial", "phone", "text"];

/// Words that label a number said in groups: "port eighty eighty".
const GROUPED: &[&str] = &[
    "port",
    "room",
    "ticket",
    "code",
    "error",
    "extension",
    "pin",
    "flight",
    "suite",
    "apartment",
];

const DIGITS: [&str; 10] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
];

/// How far before a run its cue may be, in words.
const REACH: usize = 4;

pub(super) fn join_runs(text: &str) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        let starts = i == 0 || !words[i - 1].trail.is_empty() || !is_number(&words[i - 1]);
        let run = starts
            .then(|| {
                digits_at(&words, i)
                    .or_else(|| groups_at(&words, i))
                    .or_else(|| idiom_at(&words, i))
            })
            .flatten();
        if let Some((text, end)) = run {
            out.gap(words[i].gap);
            out.push(words[i].lead);
            out.push(&text);
            out.push(words[end - 1].trail);
            i = end;
            changed = true;
        } else {
            out.word(&words[i]);
            i += 1;
        }
    }
    changed.then(|| out.finish())
}

/// The digits a word says: "four", "oh", "472" or "five-five-five".
fn said_digits(word: &Word<'_>, first: bool) -> Option<String> {
    if !word.core.is_empty() && word.core.bytes().all(|b| b.is_ascii_digit()) {
        return (word.core.len() <= 4).then(|| word.core.to_owned());
    }
    word.core
        .split('-')
        .map(|part| {
            if !first && (part.eq_ignore_ascii_case("oh") || part.eq_ignore_ascii_case("o")) {
                return Some('0');
            }
            let digit = DIGITS.iter().position(|d| part.eq_ignore_ascii_case(d))?;
            char::from_digit(digit as u32, 10)
        })
        .collect()
}

/// Four digits or more in a row, or three after a cue. Counting ("one two three four") is none.
fn digits_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let mut digits = String::new();
    let mut spoken = 0;
    let mut since_pause = 0;
    let mut end = i;
    while let Some(word) = words.get(end) {
        if end > i {
            let before = words[end - 1].trail;
            // "Five five five, oh one two three": a pause between two groups.
            let pause = matches!(before, "," | "-") && since_pause >= 3;
            if !word.lead.is_empty() || !before.is_empty() && !pause {
                break;
            }
            if pause {
                let group = words[end..]
                    .iter()
                    .take(3)
                    .filter(|w| said_digits(w, false).is_some());
                if group.count() < 3 {
                    break;
                }
                since_pause = 0;
            }
        }
        let times = if word.is("double") {
            2
        } else if word.is("triple") {
            3
        } else {
            0
        };
        let (said, len) = if times > 0 {
            let next = words.get(end + 1).filter(|_| word.trail.is_empty())?;
            let Some(digit) = said_digits(next, false).filter(|d| d.len() == 1) else {
                break;
            };
            (digit.repeat(times), 2)
        } else {
            let Some(said) = said_digits(word, end == i) else {
                break;
            };
            (said, 1)
        };
        spoken += usize::from(!word.core.starts_with(|c: char| c.is_ascii_digit()));
        since_pause += said.len();
        digits.push_str(&said);
        end += len;
    }
    let cued = cued(words, i, CUES);
    if spoken < 2
        || end - i < 2
        || digits.len() < if cued { 3 } else { 4 }
        || counts_up_or_down(&digits) && !cued
        || words[end - 1].trail.is_empty() && goes_on(words, end)
    {
        return None;
    }
    Some((as_phone_number(words, i, digits), end))
}

/// A number, or something the last digit counts, follows: "four of the five two star hotels".
fn goes_on(words: &[Word<'_>], end: usize) -> bool {
    words.get(end).is_some_and(is_number) || counts_something(words, end)
}

fn cued(words: &[Word<'_>], i: usize, cues: &[&str]) -> bool {
    words[i.saturating_sub(REACH)..i]
        .iter()
        .rev()
        .take_while(|w| !w.ends_sentence())
        .any(|w| w.is_any(cues))
}

/// "1234" and "4321".
fn counts_up_or_down(digits: &str) -> bool {
    let steps = |step: i16| {
        digits
            .as_bytes()
            .windows(2)
            .all(|pair| i16::from(pair[1]) - i16::from(pair[0]) == step)
    };
    steps(1) || steps(-1)
}

fn as_phone_number(words: &[Word<'_>], i: usize, digits: String) -> String {
    if !cued(words, i, PHONE_CUES) {
        return digits;
    }
    match digits.len() {
        7 => format!("{}-{}", &digits[..3], &digits[3..]),
        10 => format!("{}-{}-{}", &digits[..3], &digits[3..6], &digits[6..]),
        _ => digits,
    }
}

/// "Port fifty four thirty two" and "room two twelve".
fn groups_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    if i == 0 || !words[i - 1].trail.is_empty() || !words[i - 1].is_any(GROUPED) {
        return None;
    }
    let mut digits = String::new();
    let mut groups = 0;
    let mut end = i;
    while end == i || words[end - 1].trail.is_empty() {
        let Some(group) = parse_phrase(words, end).filter(|p| !p.ordinal && p.value < 100) else {
            break;
        };
        digits.push_str(&group.value.to_string());
        groups += 1;
        end = group.end;
    }
    let whole = groups >= 2
        && (3..=6).contains(&digits.len())
        && !(words[end - 1].trail.is_empty() && goes_on(words, end));
    whole.then_some((digits, end))
}

/// "Nineteen twenty" of "nineteen twenty by ten eighty".
fn size_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let half = |at: usize, least: u64| {
        parse_phrase(words, at).filter(|p| !p.ordinal && (least..100).contains(&p.value))
    };
    let first = half(i, 1).filter(|p| words[p.end - 1].trail.is_empty())?;
    let second = half(first.end, 10)?;
    Some((format!("{}{}", first.value, second.value), second.end))
}

/// "Fifty fifty", "nineteen twenty by ten eighty", "twenty twenty vision" and "twenty four seven".
fn idiom_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let next = words.get(i + 1);
    let joined = words[i].trail.is_empty();
    let fifty = |w: &Word<'_>| w.is("fifty") || w.is("50");
    if words[i].is("fifty-fifty") || joined && fifty(&words[i]) && next.is_some_and(fifty) {
        let end = i + if words[i].is("fifty-fifty") { 1 } else { 2 };
        return (!goes_on(words, end) || !words[end - 1].trail.is_empty())
            .then(|| ("50/50".to_owned(), end));
    }
    if joined
        && words[i].is("twenty")
        && next.is_some_and(|w| w.is("twenty") && w.trail.is_empty())
        && words.get(i + 2).is_some_and(|w| w.is("vision"))
    {
        return Some(("20/20".to_owned(), i + 2));
    }
    if let Some((width, by)) = size_at(words, i)
        && words
            .get(by)
            .is_some_and(|w| w.is("by") && w.trail.is_empty())
        && let Some((height, end)) = size_at(words, by + 1)
    {
        return Some((format!("{width} by {height}"), end));
    }
    let hours = parse_phrase(words, i).map_or(i + 1, |p| p.end);
    let round_the_clock = (words[i].is("24")
        || parse_phrase(words, i).is_some_and(|p| p.value == 24))
        && words[hours - 1].trail.is_empty()
        && words.get(hours).is_some_and(|w| w.is("seven") || w.is("7"));
    (round_the_clock && (!words[hours].trail.is_empty() || !goes_on(words, hours + 1)))
        .then(|| ("24/7".to_owned(), hours + 1))
}
