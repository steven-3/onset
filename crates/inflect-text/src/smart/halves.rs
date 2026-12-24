//! Numbers a speech model wrote in two styles side by side: "1.8 point one", "a hundred and $40",
//! "19 ninety nine", "3 thirty PM", "$1 million two hundred thousand". Each half alone is a
//! wrong number, so the two become one, or both stay as they were heard: "100 and three were
//! broken" and "100 and two beers" may be two numbers.
//!
//! Runs before the other number rules, which read what this leaves in one style.

use super::counts::counts_something;
use super::numbers::{
    MONTHS, NUMBER_WORDS, fraction_at, grouped, is_number, ordinal_suffix, parse_phrase,
};
use super::words::{Out, Word, split};

/// What is written for the words from one on, and the index after the last of them.
type Joined = Option<(String, usize)>;

pub(super) fn join_halves(text: &str) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        let joined = joined_at(&words, i);
        out.gap(words[i].gap);
        if let Some((text, end)) = joined {
            out.push(words[i].lead.trim_end_matches('$'));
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

fn joined_at(words: &[Word<'_>], i: usize) -> Joined {
    if i > 0 && words[i - 1].trail.is_empty() && is_number(&words[i - 1]) {
        return None;
    }
    if digits(&words[i]).is_some() {
        if !words[i].trail.is_empty() {
            return None;
        }
        point(words, i)
            .or_else(|| scaled(words, i))
            .or_else(|| clock(words, i))
            .or_else(|| year(words, i))
            .or_else(|| ordinal(words, i))
            .or_else(|| rest_in_words(words, i))
    } else {
        dollars_after(words, i)
            .or_else(|| clock(words, i))
            .or_else(|| year(words, i))
            .or_else(|| ordinal(words, i))
            .or_else(|| zero_after(words, i))
    }
}

/// A number the recognizer wrote in digits: its dollar sign, its digits as written, and its value
/// when it is a whole one.
struct Digits<'a> {
    dollar: &'static str,
    text: &'a str,
    value: Option<u64>,
}

fn digits<'a>(word: &Word<'a>) -> Option<Digits<'a>> {
    let dollar = match word.lead {
        "" => "",
        "$" => "$",
        _ => return None,
    };
    let text = word.core;
    let numeric = text.starts_with(|c: char| c.is_ascii_digit())
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b',' || b == b'.');
    numeric.then(|| Digits {
        dollar,
        text,
        value: text.replace(',', "").parse().ok(),
    })
}

/// The number words from `i` on, when they are words.
fn in_words(words: &[Word<'_>], i: usize) -> Option<(u64, usize)> {
    let word = words.get(i)?;
    if !word.lead.is_empty() || digits(word).is_some() {
        return None;
    }
    let number = parse_phrase(words, i).filter(|p| !p.ordinal)?;
    let all_words = words[i..number.end].iter().all(|w| digits(w).is_none());
    all_words.then_some((number.value, number.end))
}

/// Nothing that the number could count comes after it.
fn stands_alone(words: &[Word<'_>], end: usize) -> bool {
    !words[end - 1].trail.is_empty() || end == words.len() || !counts_something(words, end)
}

/// What follows makes the last number one of its own: "100 and three were broken".
fn goes_on_alone(words: &[Word<'_>], end: usize) -> bool {
    words[end - 1].trail.is_empty()
        && words.get(end).is_some_and(|w| {
            w.is_any(&[
                "are", "came", "did", "failed", "had", "has", "have", "is", "left", "more", "of",
                "other", "others", "was", "went", "were",
            ])
        })
}

/// "Between a hundred and $40" and "add 100 and five" name two numbers.
fn names_two(words: &[Word<'_>], i: usize) -> bool {
    words[i.saturating_sub(3)..i].iter().any(|w| {
        w.is_any(&[
            "add", "between", "both", "compare", "from", "multiply", "numbers",
        ])
    })
}

/// "1.8 point one" is "1.8.1", and "$3 point five million" is "$3.5 million".
fn point(words: &[Word<'_>], i: usize) -> Joined {
    let number = digits(&words[i])?;
    if number.value.is_some() && number.dollar.is_empty() {
        return None;
    }
    let mut text = format!("{}{}", number.dollar, number.text);
    let mut end = i + 1;
    while words[end - 1].trail.is_empty()
        && words
            .get(end)
            .is_some_and(|w| w.is("point") && w.trail.is_empty())
        && let Some((fraction, after)) = fraction_at(words, end + 1)
        && !goes_on_alone(words, after)
    {
        text.push('.');
        text.push_str(&fraction);
        end = after;
    }
    (end > i + 1).then_some((text, end))
}

/// "2.5 thousand" is "2,500", "3 and a half million" is "3.5 million" and "$1 million two hundred
/// thousand" is "$1.2 million".
fn scaled(words: &[Word<'_>], i: usize) -> Joined {
    let number = digits(&words[i])?;
    let sign = number.dollar;
    let is = |at: usize, word: &str| words.get(at).is_some_and(|w| w.is(word));
    let and_a_half = number.value.is_some()
        && is(i + 1, "and")
        && is(i + 2, "a")
        && is(i + 3, "half")
        && words[i + 1..i + 4].iter().all(|w| w.trail.is_empty());
    let (text, scale) = if and_a_half {
        (format!("{}.5", number.text), i + 4)
    } else {
        (number.text.to_owned(), i + 1)
    };
    let unit = words.get(scale)?;
    if let Some((whole, fraction)) = text.split_once('.')
        && unit.is("thousand")
        && fraction.len() <= 3
        && let (Ok(whole), Ok(part)) = (
            whole.replace(',', "").parse::<u64>(),
            fraction.parse::<u64>(),
        )
    {
        let value = whole * 1_000 + part * 10_u64.pow(3 - fraction.len() as u32);
        return Some((format!("{sign}{}", grouped(value)), scale + 1));
    }
    if !unit.is_any(&["million", "billion"]) {
        return None;
    }
    if and_a_half {
        return Some((
            format!("{sign}{text} {}", unit.core.to_ascii_lowercase()),
            scale + 1,
        ));
    }
    let whole = number
        .value
        .filter(|_| unit.is("million") && unit.trail.is_empty())?;
    let (rest, end) = in_words(words, scale + 1)
        .filter(|(rest, _)| (1_000..1_000_000).contains(rest) && rest.is_multiple_of(1_000))?;
    Some(if rest.is_multiple_of(100_000) {
        (format!("{sign}{whole}.{} million", rest / 100_000), end)
    } else {
        (format!("{sign}{}", grouped(whole * 1_000_000 + rest)), end)
    })
}

/// "$1,000 two hundred" is "$1,200" and "100 and twenty cars" is "120 cars": the words fill the
/// zeros the digits end in.
fn rest_in_words(words: &[Word<'_>], i: usize) -> Joined {
    let number = digits(&words[i])?;
    let value = number.value?;
    let and = words
        .get(i + 1)
        .is_some_and(|w| w.is("and") && w.trail.is_empty());
    let at = i + 1 + usize::from(and);
    let (rest, end) = in_words(words, at)?;
    if value == 0 || names_two(words, i) || goes_on_alone(words, end) {
        return None;
    }
    let scale = [1_000, 100, 10]
        .into_iter()
        .find(|scale| value.is_multiple_of(*scale))?;
    // "In 2000 twenty six people came".
    let may_be_year = number.dollar.is_empty() && !number.text.contains(',') && value >= 1_900;
    let fits = match scale {
        1_000 if !and => (100..1_000).contains(&rest) && !may_be_year,
        1_000 | 100 => and && rest < scale && !(may_be_year || starts_anew(words, rest, end)),
        // "20 five minutes", but "20 two person tents" and "$20 five times".
        _ => {
            !and && value < 100
                && (1..10).contains(&rest)
                && (stands_alone(words, end)
                    && (!words[end - 1].trail.is_empty() || end == words.len())
                    || number.dollar.is_empty() && counts_many(words, end))
        }
    };
    let own_noun = !number.dollar.is_empty() && !stands_alone(words, end);
    (fits && !own_noun).then(|| (format!("{}{}", number.dollar, grouped(value + rest)), end))
}

/// "One for 200 and one for 300", "he owes me 100 and two beers", "it was 300 and ten percent of
/// that": the number after the "and" is most often one of its own, and a sum of the two reads right
/// and is wrong.
fn starts_anew(words: &[Word<'_>], rest: u64, end: usize) -> bool {
    let next = words.get(end).filter(|_| words[end - 1].trail.is_empty());
    rest < 20
        || next.is_some_and(|w| w.is_any(&["percent", "for", "at", "per", "each", "to", "from"]))
}

/// A plural follows, and no size: "minutes", not "minute meetings". "He scored 40 two minutes
/// later" and "40 two times" may be two numbers.
fn counts_many(words: &[Word<'_>], end: usize) -> bool {
    let apart = words.get(end).is_some_and(|w| w.is("times"))
        || words
            .get(end + 1)
            .is_some_and(|w| w.is_any(&["after", "ago", "before", "earlier", "later"]));
    !apart
        && counts_something(words, end)
        && words
            .get(end)
            .is_some_and(|w| w.core.ends_with('s') || w.is_any(&["people", "percent"]))
}

/// "A hundred and $40" is "$140". "A hundred $20 bills" counts the bills.
fn dollars_after(words: &[Word<'_>], i: usize) -> Joined {
    let a = words[i].is("a") && words[i].trail.is_empty();
    let (value, end) = match words.get(i + 1).filter(|_| a) {
        Some(scale) if scale.is("hundred") => (100, i + 2),
        Some(scale) if scale.is("thousand") => (1_000, i + 2),
        _ => in_words(words, i)?,
    };
    let scale = [1_000, 100]
        .into_iter()
        .find(|scale| value > 0 && value.is_multiple_of(*scale))?;
    if !words[end - 1].trail.is_empty() {
        return None;
    }
    let and = words
        .get(end)
        .is_some_and(|w| w.is("and") && w.trail.is_empty());
    let at = end + usize::from(and);
    let dollars = digits(words.get(at)?).filter(|d| d.dollar == "$")?;
    let rest = dollars.value.filter(|rest| *rest > 0 && *rest < scale)?;
    (!names_two(words, i) && stands_alone(words, at + 1))
        .then(|| (format!("${}", grouped(value + rest)), at + 1))
}

/// "3 thirty PM" and "three 45 PM" are "3:30 PM" and "3:45 PM", and "at 3 thirty" is a time too.
fn clock(words: &[Word<'_>], i: usize) -> Joined {
    if !words[i].trail.is_empty() || !words[i].lead.is_empty() {
        return None;
    }
    let (hour, minutes, end) = if let Some(hour) = digits(&words[i]).and_then(|d| d.value) {
        let (minutes, end) = in_words(words, i + 1)?;
        (hour, minutes, end)
    } else {
        let (hour, end) = in_words(words, i).filter(|(_, end)| *end == i + 1)?;
        let minutes = digits(words.get(end)?).filter(|d| d.text.len() == 2)?;
        (
            hour,
            minutes.value.filter(|_| minutes.dollar.is_empty())?,
            end + 1,
        )
    };
    if !(1..=12).contains(&hour) || !(10..60).contains(&minutes) {
        return None;
    }
    let next = words.get(end).filter(|_| words[end - 1].trail.is_empty());
    let marked = next.is_some_and(|w| w.is_any(&["am", "pm", "a.m", "p.m", "o'clock"]));
    let said = minutes % 5 == 0
        && stands_alone(words, end)
        && (next.is_some_and(|w| w.is_any(&["today", "tomorrow", "tonight"]))
            || i > 0
                && words[i - 1].trail.is_empty()
                && words[i - 1].is_any(&["at", "until", "till", "before", "after", "since"]));
    (marked || said).then(|| (format!("{hour}:{minutes:02}"), end))
}

/// "19 ninety nine" and "nineteen 99" are "1999".
fn year(words: &[Word<'_>], i: usize) -> Joined {
    if !words[i].trail.is_empty() || !words[i].lead.is_empty() {
        return None;
    }
    let (century, rest, end) = if let Some(century) = digits(&words[i]).and_then(|d| d.value) {
        let (rest, end) = in_words(words, i + 1)?;
        (century, rest, end)
    } else {
        let (century, end) = in_words(words, i).filter(|(_, end)| *end == i + 1)?;
        let rest = digits(words.get(end)?).filter(|d| d.text.len() == 2 && d.dollar.is_empty())?;
        (century, rest.value?, end + 1)
    };
    let year = century * 100 + rest;
    let next = words.get(end).filter(|_| words[end - 1].trail.is_empty());
    ((19..=20).contains(&century)
        && (10..100).contains(&rest)
        && (1_900..=2_039).contains(&year)
        && !next.is_some_and(is_number)
        && stands_alone(words, end))
    .then(|| (year.to_string(), end))
}

/// "The 20 first century" is "the 21st century", "March 20 second" is "March 22" and "twenty 2nd"
/// is "22nd". "A 20 second timer" counts seconds.
fn ordinal(words: &[Word<'_>], i: usize) -> Joined {
    if !words[i].trail.is_empty() || !words[i].lead.is_empty() {
        return None;
    }
    let in_digits = digits(&words[i]).and_then(|d| d.value);
    let tens = in_digits
        .or_else(|| {
            in_words(words, i)
                .filter(|(_, end)| *end == i + 1)
                .map(|(value, _)| value)
        })
        .filter(|tens| (20..100).contains(tens) && tens.is_multiple_of(10))?;
    let last = words.get(i + 1).filter(|w| w.lead.is_empty())?;
    let of_a_month = i > 0 && words[i - 1].is_any(MONTHS) && words[i - 1].trail.is_empty();
    let unit = if in_digits.is_some() {
        let (_, unit, _, ordinal) = NUMBER_WORDS.iter().find(|(word, ..)| last.is(word))?;
        let counts_seconds = last.is("second") && !of_a_month;
        // "The 20 first users".
        if !*ordinal || !(1..10).contains(unit) || counts_seconds || !stands_alone(words, i + 2) {
            return None;
        }
        *unit
    } else {
        ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|suffix| last.core.strip_suffix(suffix)?.parse().ok())
            .filter(|unit| (1..10).contains(unit))?
    };
    let value = tens + unit;
    Some((
        if of_a_month {
            value.to_string()
        } else {
            format!("{value}{}", ordinal_suffix(value))
        },
        i + 2,
    ))
}

/// "Four 04" is "404".
fn zero_after(words: &[Word<'_>], i: usize) -> Joined {
    if !words[i].trail.is_empty() {
        return None;
    }
    let (first, end) = in_words(words, i).filter(|(value, _)| (1..10).contains(value))?;
    let rest = digits(words.get(end)?)?;
    (rest.dollar.is_empty() && rest.text.len() == 2 && rest.text.starts_with('0'))
        .then(|| (format!("{first}{}", rest.text), end + 1))
}
