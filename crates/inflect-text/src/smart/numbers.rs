//! Numbers as a writer puts them: "3:30 PM", "$25", "50%", "2026", "342 emails", "version 2.1".
//! The speech models already write most numbers as digits, so this fixes how they write times
//! ("3.30pm", "3:30 p.m."), converts the number words they leave and joins the ones they wrote
//! half in digits ("2 hundred", "twenty 5"). Numbers from ten on become figures, unless they are
//! part of an idiom ("a hundred times", "in her twenties", "the eleventh hour") or may be two
//! numbers. Whether a smaller one does is decided in `counts.rs`. "Three thirty" is a time after
//! "at" or before "tomorrow" and stays elsewhere. "Two fifty five" is "255" and "three oh two" is
//! "302", unless a time or a count fits as well.

use super::counts::{
    Figures, counts_no_name, counts_something, follows_label, is_figure, range_around,
    starts_sentence,
};
use super::words::{Out, Word, split};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    Unit,
    Teen,
    Tens,
    Hundred,
    Thousand,
    Million,
    Billion,
}

/// Every number word, its value, its class, and whether it is the ordinal form.
pub(super) const NUMBER_WORDS: &[(&str, u64, Class, bool)] = &[
    ("zero", 0, Class::Unit, false),
    ("one", 1, Class::Unit, false),
    ("two", 2, Class::Unit, false),
    ("three", 3, Class::Unit, false),
    ("four", 4, Class::Unit, false),
    ("five", 5, Class::Unit, false),
    ("six", 6, Class::Unit, false),
    ("seven", 7, Class::Unit, false),
    ("eight", 8, Class::Unit, false),
    ("nine", 9, Class::Unit, false),
    ("ten", 10, Class::Teen, false),
    ("eleven", 11, Class::Teen, false),
    ("twelve", 12, Class::Teen, false),
    ("thirteen", 13, Class::Teen, false),
    ("fourteen", 14, Class::Teen, false),
    ("fifteen", 15, Class::Teen, false),
    ("sixteen", 16, Class::Teen, false),
    ("seventeen", 17, Class::Teen, false),
    ("eighteen", 18, Class::Teen, false),
    ("nineteen", 19, Class::Teen, false),
    ("twenty", 20, Class::Tens, false),
    ("thirty", 30, Class::Tens, false),
    ("forty", 40, Class::Tens, false),
    ("fifty", 50, Class::Tens, false),
    ("sixty", 60, Class::Tens, false),
    ("seventy", 70, Class::Tens, false),
    ("eighty", 80, Class::Tens, false),
    ("ninety", 90, Class::Tens, false),
    ("hundred", 100, Class::Hundred, false),
    ("thousand", 1_000, Class::Thousand, false),
    ("million", 1_000_000, Class::Million, false),
    ("billion", 1_000_000_000, Class::Billion, false),
    ("first", 1, Class::Unit, true),
    ("second", 2, Class::Unit, true),
    ("third", 3, Class::Unit, true),
    ("fourth", 4, Class::Unit, true),
    ("fifth", 5, Class::Unit, true),
    ("sixth", 6, Class::Unit, true),
    ("seventh", 7, Class::Unit, true),
    ("eighth", 8, Class::Unit, true),
    ("ninth", 9, Class::Unit, true),
    ("tenth", 10, Class::Teen, true),
    ("eleventh", 11, Class::Teen, true),
    ("twelfth", 12, Class::Teen, true),
    ("thirteenth", 13, Class::Teen, true),
    ("fourteenth", 14, Class::Teen, true),
    ("fifteenth", 15, Class::Teen, true),
    ("sixteenth", 16, Class::Teen, true),
    ("seventeenth", 17, Class::Teen, true),
    ("eighteenth", 18, Class::Teen, true),
    ("nineteenth", 19, Class::Teen, true),
    ("twentieth", 20, Class::Tens, true),
    ("thirtieth", 30, Class::Tens, true),
    ("fortieth", 40, Class::Tens, true),
    ("fiftieth", 50, Class::Tens, true),
    ("sixtieth", 60, Class::Tens, true),
    ("seventieth", 70, Class::Tens, true),
    ("eightieth", 80, Class::Tens, true),
    ("ninetieth", 90, Class::Tens, true),
];

pub(super) const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Words after which "twenty twenty four" is a year.
const YEAR_CUES: &[&str] = &[
    "in", "since", "by", "until", "till", "from", "of", "year", "early", "late", "mid", "summer",
    "winter", "spring", "fall", "autumn", "before", "after", "around", "during",
];

#[derive(Debug, Clone, Copy)]
pub(super) struct Phrase {
    pub value: u64,
    /// The index after the last word of the phrase.
    pub end: usize,
    pub ordinal: bool,
    words: usize,
    /// Read as two halves of a year: "nineteen ninety nine".
    year: bool,
}

pub(super) fn format_numbers(text: &str, figures: Figures) -> Option<String> {
    // A line ends what a number could count, so each is read alone.
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut changed = false;
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let leads_a_list = line.ends_with(':') && lines.get(i + 1).is_some_and(|l| !l.is_empty());
        match format_line(line, figures, leads_a_list) {
            Some(line) => {
                changed = true;
                out.push_str(&line);
            }
            None => out.push_str(line),
        }
    }
    changed.then_some(out)
}

fn format_line(text: &str, figures: Figures, leads_a_list: bool) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        // "We are at fifty five. Fifteen more came.": "55. 15" reads as one number.
        if out.ends_in_a_figure() && starts_sentence(&words, i) && parse_phrase(&words, i).is_some()
        {
            let end = parse_phrase(&words, i).map_or(i + 1, |p| p.end);
            for word in &words[i..end] {
                out.word(word);
            }
            i = end;
            continue;
        }
        let rewrite = date_at(&words, i)
            .or_else(|| time_at(&words, i))
            .or_else(|| name_at(&words, i))
            .or_else(|| place_at(&words, i, figures))
            .or_else(|| amount_at(&words, i, figures))
            .or_else(|| small_at(&words, i, figures, leads_a_list));
        if let Some((text, next)) = rewrite {
            out.gap(words[i].gap);
            out.push(words[i].lead);
            out.push(&text);
            i = next;
            changed = true;
        } else {
            out.word(&words[i]);
            i += 1;
        }
    }
    changed.then(|| out.finish())
}

/// Words that may follow a year, which show the number ended there: "in twenty twenty four
/// we shipped". A noun after it makes it a count instead: "in twenty thirty minutes".
const AFTER_YEAR: &[&str] = &[
    "and", "or", "but", "so", "because", "when", "while", "after", "before", "until", "we", "i",
    "you", "they", "he", "she", "it", "the", "a", "at", "on", "in", "to", "for", "with", "was",
    "is", "will", "would", "did", "had", "has", "then", "too", "again", "already", "yet",
];

/// A pause, the end, or a word in `AFTER_YEAR` follows the year.
fn ends_year(words: &[Word<'_>], year: &Phrase) -> bool {
    words[year.end - 1].ends_clause()
        || words
            .get(year.end)
            .is_none_or(|next| next.is_any(AFTER_YEAR))
}

/// "The twenty twenty six budget", "January twenty nineteen": a year with no word before it that
/// says so. Only from 1900 to 2039, and never where two numbers fit: "twenty thirty people", "maybe
/// twenty thirty".
fn is_plain_year(words: &[Word<'_>], i: usize, year: &Phrase) -> bool {
    let counting = i > 0 && is_number(&words[i - 1]);
    let two_tens = year.value.is_multiple_of(10) && year.value != 2020;
    let next = words
        .get(year.end)
        .filter(|_| words[year.end - 1].trail.is_empty());
    (1900..=2039).contains(&year.value)
        && !counting
        && !two_tens
        && !next
            .is_some_and(|w| is_number(w) || w.is_any(UNITS) || w.is_any(&["vision", "hindsight"]))
        && !(next.is_some() && counts_something(words, year.end))
}

/// Years spoken as two numbers: "in twenty twenty four" is "in 2024" and "June first twenty
/// twenty six" is "June first 2026".
/// Runs before filler removal, which takes "twenty twenty" for a stutter.
pub(super) fn format_spoken_years(text: &str) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        let cued = i > 0
            && words[i - 1].trail.is_empty()
            && (words[i - 1].is_any(YEAR_CUES) || ends_date_day(&words, i));
        let year = parse_year(&words, i)
            .filter(|year| cued && ends_year(&words, year) || is_plain_year(&words, i, year));
        if let Some(year) = year {
            out.gap(words[i].gap);
            out.push(words[i].lead);
            out.push(&year.value.to_string());
            out.push(words[year.end - 1].trail);
            i = year.end;
            changed = true;
        } else {
            out.word(&words[i]);
            i += 1;
        }
    }
    changed.then(|| out.finish())
}

/// Words before a month that make it a date: "on March first", "is june third".
const DATE_CUES: &[&str] = &[
    "on", "by", "until", "till", "before", "after", "since", "from", "of", "is", "was", "for",
    "through", "starting", "next", "this", "last", "every", "early", "late", "mid",
];

/// The month of a date: the recognizer wrote it as a name, capitalized inside a sentence, or a
/// word such as "on" comes before it. "You may first" and "March first to the left" are not.
fn is_month(words: &[Word<'_>], i: usize) -> bool {
    let month = &words[i];
    if !month.is_any(MONTHS) || !month.trail.is_empty() || !month.lead.is_empty() {
        return false;
    }
    let sentence_start = i == 0 || words[i - 1].ends_sentence() || month.starts_line();
    let named = month.starts_upper() && !sentence_start;
    named || (i > 0 && words[i - 1].is_any(DATE_CUES) && words[i - 1].trail.is_empty())
}

/// Word `i` follows the ordinal day of a date: "June first", "March twenty first".
fn ends_date_day(words: &[Word<'_>], i: usize) -> bool {
    (1..=2).any(|len| {
        i.checked_sub(len + 1).is_some_and(|month| {
            is_month(words, month)
                && parse_phrase(words, month + 1)
                    .is_some_and(|day| day.end == i && day.ordinal && (1..=31).contains(&day.value))
        })
    })
}

/// "march twenty first two thousand twenty six" is "March 21, 2026".
fn date_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    if !is_month(words, i) {
        return None;
    }
    let month = &words[i];
    // Spoken dates use the ordinal: "March twenty first". "march one" may be the verb.
    let mut day = parse_phrase(words, i + 1)?;
    if !day.ordinal
        && day.value % 10 == 0
        && words[day.end - 1].trail.is_empty()
        && words.get(day.end).is_some_and(|w| w.is("second"))
    {
        day.value += 2;
        day.ordinal = true;
        day.end += 1;
    }
    if !day.ordinal || !(1..=31).contains(&day.value) || words[i + 1].starts_upper() {
        return None;
    }
    let mut text = if month.starts_upper() {
        month.core.to_owned()
    } else {
        capitalized(month.core)
    };
    text.push(' ');
    text.push_str(&day.value.to_string());
    let mut end = day.end;
    let day_trail = words[end - 1].trail;
    if day_trail.is_empty()
        && let Some(year) = parse_year(words, end)
            .or_else(|| parse_phrase(words, end))
            .or_else(|| digit_year(words, end))
        && (1_000..=2_099).contains(&year.value)
    {
        text.push_str(", ");
        text.push_str(&year.value.to_string());
        end = year.end;
    }
    text.push_str(words[end - 1].trail);
    Some((text, end))
}

/// "3.30pm", "3:30 p.m.", "9am" and "three thirty pm" are "3:30 PM" and "9 AM".
fn time_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let word = &words[i];
    let lower = word.core.to_ascii_lowercase();
    // "3.30pm" and "9am" in one word.
    if let Some(stem) = lower
        .strip_suffix("am")
        .or_else(|| lower.strip_suffix("pm"))
        && let Some((hour, minutes)) = clock(stem)
    {
        let meridiem = if lower.ends_with("am") { "AM" } else { "PM" };
        return Some((clock_text(hour, minutes, meridiem, word.trail), i + 1));
    }
    if let Some(time) = plain_time_at(words, i) {
        return Some(time);
    }
    if !word.trail.is_empty() {
        return None;
    }
    let (hour, minutes, next) = if let Some((hour, minutes)) = clock(&lower) {
        (hour, minutes, i + 1)
    } else {
        let hour = parse_phrase(words, i).filter(|p| p.words == 1 && !p.ordinal)?;
        if words[i].trail.is_empty()
            && let Some(minutes) = parse_phrase(words, i + 1)
            && !minutes.ordinal
            && (1..=59).contains(&minutes.value)
            && minutes.value >= 10
        {
            (hour.value, Some(minutes.value), minutes.end)
        } else if words[i].trail.is_empty()
            && words
                .get(i + 1)
                .is_some_and(|w| w.is("oh") && w.trail.is_empty())
            && let Some(minutes) = words.get(i + 2).and_then(single_digit)
            && minutes != '0'
        {
            // "three oh five pm"
            (hour.value, Some(u64::from(minutes as u8 - b'0')), i + 3)
        } else {
            (hour.value, None, hour.end)
        }
    };
    if !(1..=12).contains(&hour) {
        return None;
    }
    let marker = words.get(next)?;
    let meridiem = match marker.core.to_ascii_lowercase().as_str() {
        "am" | "a.m" => "AM",
        "pm" | "p.m" => "PM",
        _ => return None,
    };
    if !marker.lead.is_empty() || words[next - 1].trail.contains(',') {
        return None;
    }
    // "It is at three thirty. Am I late?"
    if words[next - 1].ends_sentence() && matches!(marker.core, "am" | "Am") {
        return None;
    }
    // The full stop of "p.m." ends a sentence only when nothing follows or a capital does.
    let mut trail = marker.trail;
    if marker.core.contains('.')
        && let Some(rest) = trail.strip_prefix('.')
        && words
            .get(next + 1)
            .is_some_and(|w| !w.starts_upper() || rest.contains(','))
    {
        trail = rest;
    }
    Some((clock_text(hour, minutes, meridiem, trail), next + 1))
}

/// The hour and minutes that number words say, and the index after them: "ten thirty", "six oh
/// five", "nine".
fn spoken_clock(words: &[Word<'_>], i: usize) -> Option<(u64, Option<u64>, usize)> {
    let hour = parse_phrase(words, i).filter(|p| !p.ordinal && p.words == 1)?;
    let hour_end = hour.end;
    if !(1..=12).contains(&hour.value) || words[i].core.contains('-') {
        return None;
    }
    if !words[i].trail.is_empty() {
        return Some((hour.value, None, hour_end));
    }
    if let Some(minutes) = parse_phrase(words, hour_end)
        && !minutes.ordinal
        && (10..=59).contains(&minutes.value)
    {
        return Some((hour.value, Some(minutes.value), minutes.end));
    }
    if words
        .get(hour_end)
        .is_some_and(|w| w.is("oh") && w.trail.is_empty())
        && let Some(digit) = words.get(hour_end + 1).and_then(single_digit)
    {
        return Some((hour.value, digit.to_digit(10).map(u64::from), hour_end + 2));
    }
    Some((hour.value, None, hour_end))
}

/// Words after a time of day: "three thirty tomorrow", "at nine on Monday".
const AFTER_TIME: &[&str] = &["today", "tomorrow", "tonight", "sharp"];

/// What has a time of day in front of it: "the ten thirty call".
const TIMED: &[&str] = &[
    "appointment",
    "bus",
    "call",
    "class",
    "flight",
    "meeting",
    "session",
    "showing",
    "slot",
    "standup",
    "train",
];

/// "At ten thirty" is "at 10:30" and "at three" is "at 3", with no AM or PM said. "The flight is
/// three thirty from Seattle" may be one, and stays.
fn plain_time_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    if i > 0 && is_number(&words[i - 1]) {
        return None;
    }
    let (hour, minutes, end) = spoken_clock(words, i)?;
    let trail = words[end - 1].trail;
    let next = words.get(end).filter(|_| trail.is_empty());
    let day = next.is_some_and(|w| {
        w.is_any(AFTER_TIME)
            || w.is_any(&["on", "this"])
                && words.get(end + 1).is_some_and(|day| {
                    day.is_any(DAYS) || day.is_any(&["morning", "afternoon", "evening"])
                })
            || w.is("in")
                && words.get(end + 1).is_some_and(|w| w.is("the"))
                && words
                    .get(end + 2)
                    .is_some_and(|w| w.is_any(&["morning", "afternoon", "evening"]))
    });
    let before = i
        .checked_sub(1)
        .map(|at| &words[at])
        .filter(|w| w.trail.is_empty());
    let after = |cues: &[&str]| before.is_some_and(|w| w.is_any(cues));
    let ends_time = next.is_none_or(|w| {
        w.is_any(&[
            "again", "already", "each", "every", "instead", "please", "and", "or", "but", "so",
            "because", "if", "to", "until", "till", "with", "for",
        ])
    });
    let is_time = match minutes {
        // AM and PM are for the rule after this one, and an odd minute may be a count.
        _ if next.is_some_and(|w| w.is_any(OF_A_TIME) && !w.is("o'clock")) => false,
        None if next.is_some_and(|w| w.is("o'clock")) => true,
        None => {
            let ended = end_of_a_span(words, i, false);
            (hour > 1 || day)
                && (after(&["at"]) && (day || ends_time) || ended && (day || ends_time))
                || day && after(TIME_CUES)
        }
        Some(minutes) => {
            minutes % 5 == 0
                && !(next.is_some() && counts_something(words, end))
                && !next.is_some_and(|w| w.is_any(SIZES) || is_number(w))
                && (day
                    || after(&["at", "until", "till", "before", "after", "since"])
                    || after(&["by", "around"]) && minutes % 15 == 0
                    || after(&["from"]) && starts_a_span(words, end)
                    || end_of_a_span(words, i, true)
                    || after(&["the", "my", "our", "a"]) && next.is_some_and(|w| w.is_any(TIMED)))
        }
    };
    if !is_time {
        return None;
    }
    let text = match minutes {
        Some(minutes) => format!("{hour}:{minutes:02}{trail}"),
        None => format!("{hour}{trail}"),
    };
    Some((text, end))
}

const DAYS: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "weekdays",
    "weekends",
];

const SPAN_LINKS: &[&str] = &["to", "until", "till", "or", "and"];

/// "To six" follows a time that ends before word `at`: "from nine thirty to six".
fn starts_a_span(words: &[Word<'_>], at: usize) -> bool {
    words[at - 1].trail.is_empty()
        && words
            .get(at)
            .is_some_and(|w| w.is_any(SPAN_LINKS) && w.trail.is_empty())
        && spoken_clock(words, at + 1).is_some_and(|(_, minutes, end)| {
            minutes.is_none_or(|m| m % 5 == 0)
                && !(words[end - 1].trail.is_empty() && counts_something(words, end))
        })
}

/// The time at word `i` ends a span, and one of its ends says that it is one: "from nine thirty to
/// six", "from ten to eleven thirty". `minutes` says the time at word `i` has minutes.
fn end_of_a_span(words: &[Word<'_>], i: usize, minutes: bool) -> bool {
    i > 0
        && words[i - 1].is_any(SPAN_LINKS)
        && (2..=5).any(|back| {
            let Some(from) = i.checked_sub(back + 1) else {
                return false;
            };
            words[from].is_any(&["from", "at"])
                && spoken_clock(words, from + 1).is_some_and(|(_, start, end)| {
                    end == i - 1 && start.map_or(minutes, |m| m % 5 == 0)
                })
        })
}

/// "3", "3.30" or "3:30" as an hour and minutes.
fn clock(text: &str) -> Option<(u64, Option<u64>)> {
    let (hour, minutes) = match text.find(['.', ':']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    if hour.is_empty() || hour.len() > 2 || !hour.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hour: u64 = hour.parse().ok()?;
    let minutes = match minutes {
        Some(m) if m.len() == 2 && m.bytes().all(|b| b.is_ascii_digit()) => {
            Some(m.parse::<u64>().ok().filter(|m| *m < 60)?)
        }
        Some(_) => return None,
        None => None,
    };
    (1..=12).contains(&hour).then_some((hour, minutes))
}

fn clock_text(hour: u64, minutes: Option<u64>, meridiem: &str, trail: &str) -> String {
    match minutes {
        Some(m) => format!("{hour}:{m:02} {meridiem}{trail}"),
        None => format!("{hour} {meridiem}{trail}"),
    }
}

/// "Q three revenue" is "Q3 revenue" and "the M four chip" is "the M4 chip": a letter and a number
/// are one name. "I", "A" and "O" are words, and "press C two times" counts something.
fn name_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let letter = words[i].core;
    if letter.len() != 1
        || !letter
            .bytes()
            .all(|b| b.is_ascii_uppercase() && !b"AIO".contains(&b))
        || !words[i].trail.is_empty()
    {
        return None;
    }
    let number = words.get(i + 1).filter(|w| w.lead.is_empty())?;
    let value = small_cardinal(number).filter(|value| *value > 0)?;
    let more = number.trail.is_empty()
        && (counts_no_name(words, i + 2)
            || words
                .get(i + 2)
                .is_some_and(|w| is_number(w) || w.is_any(&["of", "point", "or"]))
            // "Rooms B two to five", but "from S three to R two".
            || words.get(i + 2).is_some_and(|w| w.is("to"))
                && words.get(i + 3).is_some_and(is_number));
    (!more).then(|| (format!("{letter}{value}{}", number.trail), i + 2))
}

/// What a place in an order is a figure before: "the 5th floor", "in 2nd place".
const PLACES: &[&str] = &["floor", "place", "grade", "quarter", "street", "avenue"];

/// "In second place" is "in 2nd place" and "first and second place" is "1st and 2nd place", but
/// "the second place we saw" and "in the first place" stay. Professional keeps the words.
fn place_at(words: &[Word<'_>], i: usize, figures: Figures) -> Option<(String, usize)> {
    let ordinal = |at: usize| {
        words
            .get(at)
            .filter(|w| w.trail.is_empty() && w.lead.is_empty())
            .and_then(|w| number_word(w.core))
            .filter(|(_, value, _, ordinal)| *ordinal && *value < 10)
            .map(|(_, value, ..)| value)
    };
    let value = ordinal(i)?;
    if figures == Figures::Formal || starts_sentence(words, i) {
        return None;
    }
    let mut noun = i + 1;
    if words.get(noun).is_some_and(|w| w.is_any(&["and", "or"])) && ordinal(noun + 1).is_some() {
        noun += 2;
    }
    let place = words.get(noun).filter(|w| w.is_any(PLACES))?;
    let the = words[i - 1].is_any(&["the", "a", "my", "your", "our"]);
    // "The first quarter" and "the second place we saw".
    (!(the && (value == 1 || place.is("place"))))
        .then(|| (format!("{value}{}", ordinal_suffix(value)), i + 1))
}

/// A number under ten where a figure is right.
fn small_at(
    words: &[Word<'_>],
    i: usize,
    figures: Figures,
    leads_a_list: bool,
) -> Option<(String, usize)> {
    let word = &words[i];
    let value = small_cardinal(word)?;
    if word.starts_upper() && !starts_sentence(words, i)
        || i > 0 && words[i - 1].trail.is_empty() && is_number(&words[i - 1])
        || word.trail.is_empty() && words.get(i + 1).is_some_and(is_number)
        || follows_point(words, i)
    {
        return None;
    }
    is_figure(words, i, value, figures, leads_a_list)
        .then(|| (format!("{value}{}", word.trail), i + 1))
}

/// The digits after "point" belong to the number before it. After a pause they do not: "That was
/// the point. Twenty people came."
fn follows_point(words: &[Word<'_>], i: usize) -> bool {
    i > 0 && words[i - 1].is("point") && words[i - 1].trail.is_empty()
}

/// "zero" to "nine".
pub(super) fn small_cardinal(word: &Word<'_>) -> Option<u64> {
    let (_, value, class, ordinal) = number_word(word.core)?;
    (class == Class::Unit && !ordinal).then_some(value)
}

/// "Point five" with no number before it is "0.5" before a unit, or where a value is set: "set
/// the opacity to point five".
fn leading_point(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    if !words[i].is("point") || !words[i].trail.is_empty() || !words[i].lead.is_empty() || i == 0 {
        return None;
    }
    let mut fraction = String::new();
    let mut end = i + 1;
    while let Some(digit) = words.get(end).and_then(single_digit) {
        fraction.push(digit);
        end += 1;
        if !words[end - 1].trail.is_empty() {
            break;
        }
    }
    if fraction.is_empty()
        || !words[i - 1].is_any(&[
            "from", "to", "by", "at", "of", "is", "about", "around", "roughly", "only", "just",
            "than", "or",
        ])
    {
        return None;
    }
    let digits = format!("0.{fraction}");
    if words[end - 1].trail.is_empty() {
        if let Some(with_unit) = with_unit(words, end, &digits) {
            return Some(with_unit);
        }
        if counts_something(words, end) {
            return Some((digits, end));
        }
    }
    let sets = words[i.saturating_sub(6)..i].iter().any(|w| w.is_any(SETS));
    let ends = !words[end - 1].trail.is_empty() || end == words.len();
    (sets && (ends || words[end].is_any(&["and", "or", "for", "on", "in", "to"])))
        .then(|| (format!("{digits}{}", words[end - 1].trail), end))
}

/// Words near a value that is set or measured.
const SETS: &[&str] = &[
    "set",
    "change",
    "changed",
    "lower",
    "lowered",
    "raise",
    "raised",
    "drop",
    "dropped",
    "bump",
    "increase",
    "increased",
    "decrease",
    "decreased",
    "reduce",
    "reduced",
    "turn",
    "opacity",
    "threshold",
    "scale",
    "weight",
    "ratio",
    "rate",
    "margin",
    "value",
    "score",
    "temperature",
];

/// "Two and a half hours" is "2.5 hours".
fn and_a_half(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let value = small_cardinal(&words[i]).or_else(|| words[i].core.parse().ok())?;
    let half = ["and", "a", "half"].iter().enumerate().all(|(k, part)| {
        words[i + k].trail.is_empty() && words.get(i + k + 1).is_some_and(|w| w.is(part))
    });
    let end = i + 4;
    (half && words[end - 1].trail.is_empty() && words.get(end).is_some_and(|w| w.is_any(HALVED)))
        .then(|| (format!("{value}.5"), end))
}

const HALVED: &[&str] = &[
    "seconds",
    "minutes",
    "hours",
    "days",
    "weeks",
    "months",
    "years",
    "miles",
    "meters",
    "kilometers",
    "inches",
    "feet",
    "pounds",
    "kilos",
    "gigabytes",
    "gigs",
    "percent",
];

/// Number words as digits, with the unit that follows: "twenty five dollars" is "$25", "fifty
/// percent" is "50%". Digits the recognizer wrote get the same units: "50 percent" is "50%".
fn amount_at(words: &[Word<'_>], i: usize, figures: Figures) -> Option<(String, usize)> {
    let word = &words[i];
    let digits_only = word.lead.is_empty()
        && word.trail.is_empty()
        && !word.core.is_empty()
        && word.core.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    // "v two" is "v2".
    if word.core == "v" && word.trail.is_empty() {
        let phrase = parse_phrase(words, i + 1).filter(|p| !p.ordinal && p.value < 100);
        let (digits, end) = match phrase {
            Some(phrase) => decimal(words, phrase, phrase.value.to_string()),
            None => {
                let next = words.get(i + 1)?;
                let number = next.core.bytes().all(|b| b.is_ascii_digit() || b == b'.');
                (number.then(|| next.core.to_owned())?, i + 2)
            }
        };
        return Some((format!("v{digits}{}", words[end - 1].trail), end));
    }
    if let Some((digits, end)) = and_a_half(words, i) {
        return Some(with_unit(words, end, &digits).unwrap_or((digits, end)));
    }
    if let Some(value) = leading_point(words, i) {
        return Some(value);
    }
    if digits_only
        && !word.core.starts_with('0')
        && parse_phrase(words, i).is_none_or(|p| p.words == 1)
    {
        // "3 point 5"
        if let Ok(value) = word.core.parse::<u64>() {
            let phrase = Phrase {
                value,
                end: i + 1,
                ordinal: false,
                words: 1,
                year: false,
            };
            let (digits, end) = decimal(words, phrase, word.core.to_owned());
            if end > i + 1 {
                return Some(if words[end - 1].trail.is_empty() {
                    with_unit(words, end, &digits).unwrap_or((digits, end))
                } else {
                    (format!("{digits}{}", words[end - 1].trail), end)
                });
            }
        }
        // "5 million dollars"
        if let Some(scale) = words
            .get(i + 1)
            .filter(|w| w.is_any(&["million", "billion"]))
            && scale.trail.is_empty()
            && words
                .get(i + 2)
                .is_some_and(|w| w.is_any(&["dollars", "dollar"]))
        {
            return with_unit(words, i + 2, &format!("{} {}", word.core, scale.core));
        }
        return with_unit(words, i + 1, word.core);
    }
    // A capitalized number word inside a sentence is part of a name or title.
    let starts = starts_sentence(words, i);
    if word.starts_upper() && !starts {
        return None;
    }
    if i > 0 && is_number(&words[i - 1]) && words[i - 1].trail.is_empty() {
        return None;
    }
    if follows_point(words, i) {
        return None;
    }
    let after_year_cue = i > 0 && words[i - 1].is_any(YEAR_CUES);
    let a_hundred = a_hundred(words, i);
    let phrase = after_year_cue
        .then(|| parse_year(words, i))
        .flatten()
        .filter(|year| ends_year(words, year))
        .or(a_hundred)
        .or_else(|| parse_phrase(words, i))?;
    // "two or three hundred" is two hundred or three hundred: the number shares its scale with
    // a small number that stays a word.
    if i >= 2
        && words[i - 1].is_any(&["or", "to"])
        && words[i - 1].trail.is_empty()
        && phrase.value >= 100
        && small_cardinal(&words[i - 2]).is_some_and(|value| value > 0)
    {
        return None;
    }
    let last = &words[phrase.end - 1];
    let names_year = phrase.year
        || (1_000..=2_099).contains(&phrase.value)
            && (after_year_cue && !counts_something(words, phrase.end)
                || (2_001..=2_039).contains(&phrase.value)
                    && phrase.words > 2
                    && !counts_something(words, phrase.end));
    let label = follows_label(words, i);
    let digits = if names_year || label {
        phrase.value.to_string()
    } else {
        round_millions(words, phrase).unwrap_or_else(|| grouped(phrase.value))
    };
    // "point five" after the number.
    let (digits, end) = decimal(words, phrase, digits);
    let last = if end == phrase.end {
        last
    } else {
        &words[end - 1]
    };
    // An ordinal takes no unit ("the first dollar"), and neither does a year ("twenty ten
    // dollar bills" is not 2010 dollars).
    if one_unit_each(words, phrase, end) {
        return None;
    }
    if last.trail.is_empty()
        && !phrase.ordinal
        && !phrase.year
        && let Some(with_unit) = with_unit(words, end, &digits)
    {
        return Some(with_unit);
    }
    if phrase.year && words.get(end).is_some_and(|w| w.is_any(UNITS)) {
        return None;
    }
    if end < words.len() && last.trail.is_empty() && is_number(&words[end]) {
        return None;
    }
    if end < words.len() && last.trail.is_empty() && words[end].is_any(PLURAL_NUMBERS) {
        return None;
    }
    let small = phrase.words == 1 && phrase.value < 10 && end == phrase.end;
    if small {
        return None;
    }
    if phrase.ordinal && last.trail.is_empty() && words.get(end).is_some_and(|w| w.is("hour")) {
        return None;
    }
    // "Twelve people came." in Professional.
    let from = range_around(words, i).map_or(i, |range| range.from);
    if figures == Figures::Formal
        && starts_sentence(words, from)
        && !names_year
        && end == phrase.end
    {
        let hyphenated = phrase.words == 2 && phrase.value < 100;
        return hyphenated.then(|| {
            let (tens, unit) = (&words[i], &words[i + 1]);
            (format!("{}-{}{}", tens.core, unit.core, unit.trail), end)
        });
    }
    let mut text = digits;
    if phrase.ordinal {
        text.push_str(ordinal_suffix(phrase.value));
    } else if phrase.value >= 20
        && phrase.value % 10 == 0
        && last.trail.is_empty()
        && i > 0
        && words[i - 1].is("the")
        && words
            .get(end)
            .is_some_and(|w| w.is("second") && (w.ends_clause() || end + 1 == words.len()))
    {
        // "It moved to the twenty second."
        return Some((
            format!("{}nd{}", phrase.value + 2, words[end].trail),
            end + 1,
        ));
    }
    text.push_str(last.trail);
    Some((text, end))
}

/// "A hundred and twenty", "a hundred percent", "about a hundred tickets". "A hundred times" and
/// "a hundred and one reasons" are figures of speech.
fn a_hundred(words: &[Word<'_>], i: usize) -> Option<Phrase> {
    if words[i].is("hundred") {
        return bare_hundred(words, i);
    }
    if !words[i].is("a") || !words[i].trail.is_empty() {
        return None;
    }
    let scale = words.get(i + 1)?;
    if !scale.is_any(&["hundred", "thousand"]) || i > 0 && words[i - 1].is_any(&["half", "many"]) {
        return None;
    }
    let phrase = phrase_from(words, i + 1, Some((1, Class::Unit)))?;
    let exact = phrase.end > i + 2;
    let next = words
        .get(phrase.end)
        .filter(|_| words[phrase.end - 1].trail.is_empty());
    let of_speech = next.is_some_and(|w| w.is_any(OF_SPEECH));
    let counted = next.is_some_and(|w| w.is_any(UNITS))
        || is_per_cent(words, phrase.end)
        || counts_something(words, phrase.end);
    (!of_speech && (exact || next.is_some() && counted)).then_some(Phrase {
        words: phrase.words + 1,
        ..phrase
    })
}

/// "Hundred percent" and "hundred dollars", as people say it and recognizers write it without the
/// "a". "A few hundred percent" is no number.
fn bare_hundred(words: &[Word<'_>], i: usize) -> Option<Phrase> {
    if i > 0 && words[i - 1].trail.is_empty() && words[i - 1].is_any(NOT_ONE_HUNDRED) {
        return None;
    }
    let phrase = phrase_from(words, i, Some((1, Class::Unit)))?;
    let has_unit = !phrase.ordinal
        && words[phrase.end - 1].trail.is_empty()
        && (is_per_cent(words, phrase.end)
            || words
                .get(phrase.end)
                .is_some_and(|w| w.is_any(&["percent", "dollars"])));
    has_unit.then_some(phrase)
}

const NOT_ONE_HUNDRED: &[&str] = &["few", "several", "couple", "many", "of", "half", "some"];

/// "Per cent", as some write it.
fn is_per_cent(words: &[Word<'_>], at: usize) -> bool {
    words
        .get(at)
        .is_some_and(|w| w.is("per") && w.trail.is_empty())
        && words
            .get(at + 1)
            .is_some_and(|w| w.is("cent") && w.lead.is_empty())
}

const OF_SPEECH: &[&str] = &[
    "times",
    "things",
    "reasons",
    "ways",
    "words",
    "pieces",
    "questions",
    "ideas",
    "excuses",
    "miles",
    "deaths",
];

/// "Three million" and "one point five million" keep their word, as people type them.
fn round_millions(words: &[Word<'_>], phrase: Phrase) -> Option<String> {
    let last = &words[phrase.end - 1];
    let scale = match number_word(last.core)? {
        (word, value, Class::Million | Class::Billion, _) => (word, value),
        _ => return None,
    };
    let count = phrase.value / scale.1;
    (phrase.value.is_multiple_of(scale.1) && count < 1_000).then(|| format!("{count} {}", scale.0))
}

const UNITS: &[&str] = &["percent", "dollar", "dollars", "cent", "cents"];

/// "twenty one dollar coins" may be twenty coins of one dollar: a count ending in "one" before
/// a singular unit and a noun reads both ways.
fn one_unit_each(words: &[Word<'_>], phrase: Phrase, end: usize) -> bool {
    phrase.words > 1
        && words[end - 1].is("one")
        && words
            .get(end)
            .is_some_and(|w| w.is("dollar") && w.trail.is_empty())
        && words.get(end + 1).is_some_and(|w| w.core.ends_with('s'))
}

/// "nineties" and "hundreds" after a number: "the nineteen nineties".
const PLURAL_NUMBERS: &[&str] = &[
    "twenties",
    "thirties",
    "forties",
    "fifties",
    "sixties",
    "seventies",
    "eighties",
    "nineties",
    "hundreds",
    "thousands",
    "millions",
];

fn with_unit(words: &[Word<'_>], at: usize, digits: &str) -> Option<(String, usize)> {
    let unit = words.get(at)?;
    if !unit.lead.is_empty() {
        return None;
    }
    if is_per_cent(words, at) {
        return Some((format!("{digits}%{}", words[at + 1].trail), at + 2));
    }
    if unit.is("percent") {
        return Some((format!("{digits}%{}", unit.trail), at + 1));
    }
    if unit.is_any(&["dollars", "dollar"]) {
        // "twenty five dollars and fifty cents"
        if unit.trail.is_empty()
            && let Some(cents) = cents_after(words, at + 1)
        {
            return Some((format!("${digits}.{:02}{}", cents.0, cents.1), cents.2));
        }
        return Some((format!("${digits}{}", unit.trail), at + 1));
    }
    None
}

/// Joins what belongs to one number, whether or not the rest of the numbers are formatted:
/// "$14 50 cents" is "$14.50", "ten x faster" is "10x faster", "two K followers" is "2K
/// followers", "two fifty five" is "255".
pub(super) fn join_units(text: &str) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        if let Some((text, next)) = joined_at(&words, i) {
            out.gap(words[i].gap);
            out.push(words[i].lead);
            out.push(&text);
            i = next;
            changed = true;
        } else {
            out.word(&words[i]);
            i += 1;
        }
    }
    changed.then(|| out.finish())
}

/// "Dinner at 6 30" is at 6:30. "At 5 20 people came" may be two numbers.
fn time_in_two(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let (hour, minutes) = (&words[i], words.get(i + 1)?);
    let after_at = i > 0
        && words[i - 1].is_any(&["at", "by", "until", "till"])
        && words[i - 1].trail.is_empty();
    let is_hour = hour.lead.is_empty() && matches!(hour.core.parse(), Ok(1..=23));
    let is_minutes = minutes.lead.is_empty()
        && minutes.core.len() == 2
        && minutes.core.bytes().all(|b| b.is_ascii_digit())
        && matches!(minutes.core.parse(), Ok(0..=59));
    const GO_ON: &[&str] = &[
        "am", "pm", "a.m", "p.m", "and", "or", "but", "so", "on", "in", "to", "for", "with",
        "today", "tomorrow", "tonight", "because", "if", "when",
    ];
    let ends = minutes.ends_clause()
        || words
            .get(i + 2)
            .is_none_or(|next| next.starts_line() || next.is_any(GO_ON));
    (after_at && is_hour && is_minutes && ends).then(|| {
        (
            format!("{}:{}{}", hour.core, minutes.core, minutes.trail),
            i + 2,
        )
    })
}

fn joined_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let word = &words[i];
    let digits =
        !word.core.is_empty() && word.core.bytes().all(|b| b.is_ascii_digit() || b == b',');
    if digits && word.trail.is_empty() {
        if word.lead == "$"
            && let Some((cents, trail, end)) = cents_after(words, i + 1)
        {
            return Some((format!("{}.{cents:02}{trail}", word.core), end));
        }
        if let Some(time) = time_in_two(words, i) {
            return Some(time);
        }
        return scaled(words, i + 1, word.core);
    }
    if i > 0 && is_number(&words[i - 1]) && words[i - 1].trail.is_empty() {
        return None;
    }
    if follows_point(words, i) {
        return None;
    }
    if let Some(price) = price_at(words, i) {
        return Some(price);
    }
    // A capitalized number word inside a sentence is part of a name or title.
    let named =
        word.starts_upper() && !(i == 0 || words[i - 1].ends_sentence() || word.starts_line());
    if !named
        && let Some(hundreds) = spoken_hundreds(words, i)
        && !may_be_time_or_count(words, i, hundreds)
    {
        let (digits, end) = decimal(words, hundreds, hundreds.value.to_string());
        return Some((format!("{digits}{}", words[end - 1].trail), end));
    }
    let phrase = parse_phrase(words, i).filter(|p| !p.ordinal)?;
    // "One point five x faster" is "1.5x faster".
    let (digits, end) = decimal(words, phrase, grouped(phrase.value));
    if !words[end - 1].trail.is_empty() {
        return None;
    }
    scaled(words, end, &digits)
}

/// "The plan is nine ninety nine a month" is "$9.99 a month".
fn price_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let dollars = parse_phrase(words, i).filter(|p| p.words == 1 && !p.ordinal && p.value < 100)?;
    let cents = parse_phrase(words, dollars.end)
        .filter(|p| !p.ordinal && matches!(p.value, 49 | 95 | 99))?;
    if !words[i].trail.is_empty() || words[i].core.contains('-') {
        return None;
    }
    let trail = words[cents.end - 1].trail;
    let next = words.get(cents.end).filter(|_| trail.is_empty());
    let costs = words[i.saturating_sub(2)..i].iter().any(|w| {
        w.is_any(&[
            "cost", "costs", "price", "priced", "pay", "paid", "charge", "charged",
        ])
    });
    let bought = i > 1
        && words[i - 1].is("for")
        && words[i.saturating_sub(4)..i]
            .iter()
            .any(|w| w.is_any(&["bought", "buy", "got", "sell", "sells", "sold"]));
    let per = next.is_some_and(|w| {
        w.is_any(&["each", "per", "apiece"])
            || w.is("a")
                && words
                    .get(cents.end + 1)
                    .is_some_and(|w| w.is_any(&["month", "year", "week", "day", "piece", "seat"]))
    });
    ((costs || bought) && next.is_none_or(|w| !is_number(w) && !w.is_any(UNITS)) || per).then(
        || {
            (
                format!("${}.{}{trail}", dollars.value, cents.value),
                cents.end,
            )
        },
    )
}

/// The cents that finish a price whose dollars end before word `at`, with or without "and".
/// "$14 50 cents less" may be two amounts.
fn cents_after<'a>(words: &[Word<'a>], at: usize) -> Option<(u64, &'a str, usize)> {
    let and = words.get(at)?;
    if and.is("and") {
        return and.trail.is_empty().then(|| cents_at(words, at + 1))?;
    }
    let cents = cents_at(words, at)?;
    let compares = cents.1.is_empty()
        && words
            .get(cents.2)
            .is_some_and(|w| w.is_any(&["less", "more", "off", "each", "apiece", "cheaper"]));
    (!compares).then_some(cents)
}

/// "Ten x faster" is "10x faster" and "two K followers" is "2K followers". A lone "x" may be a
/// variable and a lone "K" a letter, so the word after must be one that is counted this way.
fn scaled(words: &[Word<'_>], at: usize, digits: &str) -> Option<(String, usize)> {
    let mark = words.get(at)?;
    if !mark.lead.is_empty() {
        return None;
    }
    // "It went up three x."
    let ends = mark.ends_clause() || at + 1 == words.len();
    if mark.is("x") && ends && !words[..at].iter().any(|w| w.is_any(MATHS)) {
        return Some((format!("{digits}x{}", mark.trail), at + 1));
    }
    let counted = words.get(at + 1).filter(|_| mark.trail.is_empty())?;
    if mark.is("x") && counted.is_any(MULTIPLIED) {
        return Some((format!("{digits}x"), at + 1));
    }
    if mark.is("k") && counted.is_any(COUNTED_IN_THOUSANDS) {
        return Some((format!("{digits}K"), at + 1));
    }
    None
}

/// Words of a sum, where "x" is an unknown: "three x plus two".
const MATHS: &[&str] = &["equals", "equation", "minus", "plus", "solve", "variable"];

const MULTIPLIED: &[&str] = &[
    "as",
    "better",
    "bigger",
    "cheaper",
    "easier",
    "engineer",
    "engineers",
    "faster",
    "growth",
    "higher",
    "improvement",
    "increase",
    "larger",
    "less",
    "leverage",
    "lower",
    "more",
    "quicker",
    "return",
    "returns",
    "rule",
    "slower",
    "smaller",
    "speed",
    "speedup",
    "worse",
    "zoom",
];

const COUNTED_IN_THOUSANDS: &[&str] = &[
    "context",
    "customers",
    "display",
    "dollars",
    "downloads",
    "footage",
    "followers",
    "impressions",
    "lines",
    "monitor",
    "people",
    "race",
    "requests",
    "resolution",
    "rows",
    "run",
    "screen",
    "stars",
    "subscribers",
    "tokens",
    "users",
    "video",
    "videos",
    "views",
    "visitors",
    "visits",
    "words",
];

fn cents_at<'a>(words: &[Word<'a>], at: usize) -> Option<(u64, &'a str, usize)> {
    let (value, end) = if let Ok(value) = words.get(at)?.core.parse::<u64>() {
        (value, at + 1)
    } else {
        let phrase = parse_phrase(words, at)?;
        (phrase.value, phrase.end)
    };
    let unit = words.get(end)?;
    (value < 100 && words[end - 1].trail.is_empty() && unit.is_any(&["cents", "cent"])).then_some((
        value,
        unit.trail,
        end + 1,
    ))
}

/// The number with the digits said after "point": "3.2", "3.2.1", "1.5 million".
fn decimal(words: &[Word<'_>], phrase: Phrase, digits: String) -> (String, usize) {
    let mut out = digits;
    let mut end = phrase.end;
    let mut points = 0;
    while !phrase.ordinal
        && words[end - 1].trail.is_empty()
        && words
            .get(end)
            .is_some_and(|w| w.is("point") && w.trail.is_empty())
    {
        let Some((fraction, k)) = fraction_at(words, end + 1) else {
            break;
        };
        out.push('.');
        out.push_str(&fraction);
        end = k;
        points += 1;
    }
    if points != 1 || !words[end - 1].trail.is_empty() {
        return (out, end);
    }
    // "one point five million" is "1.5 million", and "two point five thousand" is 2,500.
    let Some(scale) = words.get(end) else {
        return (out, end);
    };
    if scale.is_any(&["million", "billion"]) {
        return (
            format!("{out} {}", scale.core.to_ascii_lowercase()),
            end + 1,
        );
    }
    if scale.is("thousand")
        && let Some((_, fraction)) = out.rsplit_once('.')
        && fraction.len() <= 3
        && let Ok(value) = fraction.parse::<u64>()
    {
        let value = phrase.value * 1_000 + value * 10_u64.pow(3 - fraction.len() as u32);
        return (grouped(value), end + 1);
    }
    (out, end)
}

/// The digits after "point": "five", "two five", "twenty five", "5".
pub(super) fn fraction_at(words: &[Word<'_>], at: usize) -> Option<(String, usize)> {
    let first = words.get(at)?;
    if !first.lead.is_empty() {
        return None;
    }
    if !first.core.is_empty() && first.core.bytes().all(|b| b.is_ascii_digit()) {
        return Some((first.core.to_owned(), at + 1));
    }
    let mut fraction = String::new();
    let mut k = at;
    while let Some(digit) = words.get(k).and_then(single_digit) {
        fraction.push(digit);
        k += 1;
        if !words[k - 1].trail.is_empty() {
            break;
        }
    }
    if fraction.is_empty() {
        let tens =
            parse_phrase(words, at).filter(|p| !p.ordinal && (10..100).contains(&p.value))?;
        return Some((tens.value.to_string(), tens.end));
    }
    Some((fraction, k))
}

fn single_digit(word: &Word<'_>) -> Option<char> {
    if word.is("oh") {
        return Some('0');
    }
    let (_, value, class, ordinal) = number_word(word.core)?;
    (class == Class::Unit && !ordinal).then(|| char::from(b'0' + value as u8))
}

/// "twenty twenty four" and "nineteen ninety nine" as years.
fn parse_year(words: &[Word<'_>], i: usize) -> Option<Phrase> {
    let first = words.get(i)?;
    let (_, century, _, ordinal) = number_word(first.core)?;
    if ordinal || !first.trail.is_empty() || !(17..=20).contains(&century) {
        return None;
    }
    let second = words.get(i + 1)?;
    let (rest, end) = if second.is("oh") && second.trail.is_empty() {
        let unit = words.get(i + 2)?;
        let (_, value, class, ordinal) = number_word(unit.core)?;
        if class != Class::Unit || ordinal {
            return None;
        }
        (value, i + 3)
    } else {
        let tail = parse_phrase(words, i + 1)?;
        if tail.ordinal || !(10..=99).contains(&tail.value) {
            return None;
        }
        (tail.value, tail.end)
    };
    Some(Phrase {
        value: century * 100 + rest,
        end,
        ordinal: false,
        words: end - i,
        year: true,
    })
}

/// "two fifty five" is 255 and "three oh two" is 302. "Two fifty" is left out: it is as often
/// a time or a price.
fn spoken_hundreds(words: &[Word<'_>], i: usize) -> Option<Phrase> {
    let is_zero = |part: &str| {
        ["oh", "o", "zero"]
            .iter()
            .any(|it| part.eq_ignore_ascii_case(it))
    };
    if i > 0 && words[i - 1].trail.is_empty() && is_zero(words[i - 1].core) {
        return None;
    }
    let mut value = 0;
    let mut parts = 0;
    let mut end = i;
    while parts < 3 {
        let word = words.get(end)?;
        if end > i && (!word.lead.is_empty() || !words[end - 1].trail.is_empty()) {
            return None;
        }
        for part in word.core.split('-') {
            value += match (parts, number_word(part)) {
                (1, _) if is_zero(part) => 0,
                (1, Some((_, tens, Class::Tens, false))) => tens,
                (0, Some((_, unit @ 1.., Class::Unit, false))) => unit * 100,
                (2, Some((_, unit @ 1.., Class::Unit, false))) => unit,
                _ => return None,
            };
            parts += 1;
        }
        end += 1;
    }
    // More digits after it make it a code or a phone number.
    let goes_on = words[end - 1].trail.is_empty()
        && words
            .get(end)
            .is_some_and(|next| is_number(next) || is_zero(next.core));
    (parts == 3 && !goes_on).then_some(Phrase {
        value,
        end,
        ordinal: false,
        words: end - i,
        year: false,
    })
}

/// Words before a time of day: "at two fifty five".
const TIME_CUES: &[&str] = &[
    "at", "by", "until", "till", "around", "before", "after", "since", "from", "past", "it's",
    "its",
];

const OF_A_TIME: &[&str] = &["am", "pm", "a.m", "p.m", "o'clock"];

/// What comes in one size, so the number before it can be a count and a size: "two twenty five
/// pound plates".
const SIZES: &[&str] = &[
    "cent",
    "day",
    "degree",
    "dollar",
    "foot",
    "gallon",
    "gram",
    "hour",
    "inch",
    "kilo",
    "meter",
    "mile",
    "millimeter",
    "minute",
    "month",
    "ounce",
    "page",
    "person",
    "pound",
    "second",
    "watt",
    "week",
    "yard",
    "year",
];

/// "Meet at two fifty five" may be a time, and so may both ends of "from two fifty five to three
/// oh two". "We need three oh one more thing" is no number at all.
fn may_be_time_or_count(words: &[Word<'_>], i: usize, number: Phrase) -> bool {
    let next = words
        .get(number.end)
        .filter(|_| words[number.end - 1].trail.is_empty());
    // "A four oh four page" has no count in it.
    let sized = number.value % 100 >= 10;
    if next.is_some_and(|next| next.is_any(OF_A_TIME) || sized && next.is_any(SIZES)) {
        return true;
    }
    if words[number.end - 1].is("one") && next.is_some_and(|next| next.is_any(&["of", "more"])) {
        return true;
    }
    let Some(before) = i.checked_sub(1).map(|at| &words[at]) else {
        return false;
    };
    if !before.trail.is_empty() {
        return false;
    }
    if before.is_any(TIME_CUES) {
        return true;
    }
    before.is_any(&["to", "and", "or", "through"])
        && (2..=3).any(|len| {
            i.checked_sub(len + 1).is_some_and(|start| {
                spoken_hundreds(words, start).is_some_and(|other| {
                    other.end == i - 1 && may_be_time_or_count(words, start, other)
                })
            })
        })
}

/// A year the rules before filler removal already wrote in digits: "2026".
fn digit_year(words: &[Word<'_>], i: usize) -> Option<Phrase> {
    let word = words.get(i)?;
    if !word.lead.is_empty() || word.core.len() != 4 {
        return None;
    }
    let value: u64 = word.core.parse().ok()?;
    Some(Phrase {
        value,
        end: i + 1,
        ordinal: false,
        words: 1,
        year: true,
    })
}

/// The number that number words from word `i` say, as long as they read as one number. A number
/// the recognizer wrote half in digits is read too: "2 hundred", "twenty 5".
pub(super) fn parse_phrase(words: &[Word<'_>], i: usize) -> Option<Phrase> {
    phrase_from(words, i, None)
}

/// [`parse_phrase`], going on from what was said before word `i`: the "a" of "a hundred" is one.
fn phrase_from(words: &[Word<'_>], i: usize, said: Option<(u64, Class)>) -> Option<Phrase> {
    let mut total = 0;
    let mut current = said.map_or(0, |(value, _)| value);
    let mut last = said.map(|(_, class)| class);
    let mut ordinal = false;
    let mut k = i;
    // After the last word that is a number: an "and" that no number follows is not part of it.
    let mut end = i;
    'words: while let Some(word) = words.get(k) {
        if k > i && !word.lead.is_empty() {
            break;
        }
        if k > i && word.is("and") && word.trail.is_empty() {
            let joins = last.is_some_and(is_scale)
                && words.get(k + 1).is_some_and(|w| {
                    first_number(w.core)
                        .or_else(|| digits_as_number(words, k + 1, last))
                        .is_some_and(|(_, class, _)| !is_scale(class))
                });
            if !joins {
                break;
            }
            k += 1;
            continue;
        }
        // "thirty second" is more often a length of time than the 32nd.
        if k > i && word.is("second") {
            break;
        }
        let digits = digits_as_number(words, k, last);
        // "One hundred five-star reviews": the five counts only when all of its word is a number.
        let before = (total, current, ordinal);
        for part in word.core.split('-') {
            let Some((value, class, is_ordinal)) = digits.or_else(|| {
                number_word(part).map(|(_, value, class, ordinal)| (value, class, ordinal))
            }) else {
                (total, current, ordinal) = before;
                break 'words;
            };
            let fits = match (last, class) {
                (None, Class::Unit | Class::Teen | Class::Tens) => true,
                (Some(Class::Tens), Class::Unit) => current.is_multiple_of(10) && value > 0,
                (Some(prev), Class::Unit | Class::Teen | Class::Tens) => is_scale(prev),
                (Some(Class::Unit | Class::Teen), Class::Hundred) => true,
                (Some(prev), Class::Thousand | Class::Million | Class::Billion) => {
                    !matches!(prev, Class::Thousand | Class::Million | Class::Billion)
                }
                _ => false,
            };
            if !fits {
                (total, current, ordinal) = before;
                break 'words;
            }
            match class {
                Class::Hundred => current *= 100,
                Class::Thousand | Class::Million | Class::Billion => {
                    total += current * value;
                    current = 0;
                }
                _ => current += value,
            }
            last = Some(class);
            ordinal = is_ordinal;
        }
        k += 1;
        end = k;
        if ordinal || !word.trail.is_empty() {
            break;
        }
    }
    (end > i).then_some(Phrase {
        value: total + current,
        end,
        ordinal,
        words: end - i,
        year: false,
    })
}

fn is_scale(class: Class) -> bool {
    matches!(
        class,
        Class::Hundred | Class::Thousand | Class::Million | Class::Billion
    )
}

/// The first number word of a word such as "twenty-five".
fn first_number(core: &str) -> Option<(u64, Class, bool)> {
    let (_, value, class, ordinal) = number_word(core.split('-').next()?)?;
    Some((value, class, ordinal))
}

/// Digits that are part of a number said in words: the "2" of "2 hundred", the "5" of "twenty 5"
/// and the "20" of "1 hundred and 20". "Twenty 5 star hotels" are twenty.
fn digits_as_number(
    words: &[Word<'_>],
    k: usize,
    last: Option<Class>,
) -> Option<(u64, Class, bool)> {
    let word = &words[k];
    let core = word.core;
    if core.is_empty() || core.len() > 3 || !core.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value: u64 = core.parse().ok()?;
    let next = words.get(k + 1).filter(|_| word.trail.is_empty());
    match last {
        None => next
            .is_some_and(|w| w.is_any(&["hundred", "thousand"]))
            .then_some((value, Class::Unit, false)),
        Some(Class::Tens) => ((1..=9).contains(&value)
            && !next.is_some_and(|w| w.is_any(SIZES) || w.is("star")))
        .then_some((value, Class::Unit, false)),
        Some(prev) if is_scale(prev) => {
            (1..=99)
                .contains(&value)
                .then_some((value, Class::Unit, false))
        }
        Some(_) => None,
    }
}

fn number_word(core: &str) -> Option<(&'static str, u64, Class, bool)> {
    NUMBER_WORDS
        .iter()
        .find(|(word, ..)| core.eq_ignore_ascii_case(word))
        .copied()
}

/// A cardinal number, in digits or words. An ordinal before a number ("the first twenty
/// pages") is not one.
pub(super) fn is_number(word: &Word<'_>) -> bool {
    word.core.bytes().all(|b| b.is_ascii_digit()) && !word.core.is_empty()
        || word
            .core
            .split('-')
            .all(|part| number_word(part).is_some_and(|(_, _, _, ordinal)| !ordinal))
}

pub(super) fn grouped(value: u64) -> String {
    let digits = value.to_string();
    if value < 1_000 {
        return digits;
    }
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (k, ch) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub(super) fn ordinal_suffix(value: u64) -> &'static str {
    match (value % 10, value % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    }
}

fn capitalized(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    super::words::push_capitalized(&mut out, &word.to_ascii_lowercase());
    out
}
