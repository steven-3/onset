//! Numbers as a writer puts them: "3:30 PM", "$25", "50%", "2026", "342 emails". The speech
//! models already write most numbers as digits, so this mostly fixes how they write times
//! ("3.30pm", "3:30 p.m.") and converts the number words they leave. Numbers under ten stay
//! words unless a unit follows ("five percent"), and so do idioms: "one of us", "a hundred
//! times", "in her twenties". A number word next to another number ("three thirty" with no
//! "PM") is ambiguous and stays as it is. "Two fifty five" is "255" and "three oh two" is "302",
//! unless a time or a count fits as well.

use super::words::{Out, Word, split};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Unit,
    Teen,
    Tens,
    Hundred,
    Thousand,
    Million,
}

/// Every number word, its value, its class, and whether it is the ordinal form.
const NUMBER_WORDS: &[(&str, u64, Class, bool)] = &[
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
];

const MONTHS: &[&str] = &[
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
struct Phrase {
    value: u64,
    /// The index after the last word of the phrase.
    end: usize,
    ordinal: bool,
    words: usize,
    /// Read as two halves of a year: "nineteen ninety nine".
    year: bool,
}

pub(super) fn format_numbers(text: &str) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        let rewrite = date_at(&words, i)
            .or_else(|| time_at(&words, i))
            .or_else(|| amount_at(&words, i));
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

/// Years spoken as two numbers after a word such as "in", or after the day of a date: "in
/// twenty twenty four" is "in 2024" and "June first twenty twenty six" is "June first 2026".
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
        let year = cued
            .then(|| parse_year(&words, i))
            .flatten()
            .filter(|year| ends_year(&words, year));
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

/// Number words as digits, with the unit that follows: "twenty five dollars" is "$25", "fifty
/// percent" is "50%". Digits the recognizer wrote get the same units: "50 percent" is "50%".
fn amount_at(words: &[Word<'_>], i: usize) -> Option<(String, usize)> {
    let word = &words[i];
    if let Ok(value) = word.core.parse::<u64>()
        && word.lead.is_empty()
        && word.trail.is_empty()
        && !word.core.starts_with('0')
    {
        return with_unit(words, i + 1, &value.to_string());
    }
    // A capitalized number word inside a sentence is part of a name or title.
    let sentence_start = i == 0 || words[i - 1].ends_sentence() || word.starts_line();
    if word.starts_upper() && !sentence_start {
        return None;
    }
    if i > 0 && is_number(&words[i - 1]) && words[i - 1].trail.is_empty() {
        return None;
    }
    // The digits after "point" belong to the number before it.
    if i > 0 && words[i - 1].is("point") {
        return None;
    }
    // "two or three hundred" is two hundred or three hundred: the number shares its scale with
    // a small number that stays a word.
    if i >= 2
        && words[i - 1].is_any(&["or", "to"])
        && words[i - 1].trail.is_empty()
        && number_word(words[i - 2].core).is_some_and(|(_, value, class, ordinal)| {
            class == Class::Unit && !ordinal && value < 10
        })
    {
        return None;
    }
    let after_year_cue = i > 0 && words[i - 1].is_any(YEAR_CUES);
    let phrase = after_year_cue
        .then(|| parse_year(words, i))
        .flatten()
        .filter(|year| ends_year(words, year))
        .or_else(|| parse_phrase(words, i))?;
    let last = &words[phrase.end - 1];
    let digits = if phrase.year || (after_year_cue && (1_000..=2_099).contains(&phrase.value)) {
        phrase.value.to_string()
    } else {
        grouped(phrase.value)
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
    let mut text = digits;
    if phrase.ordinal {
        text.push_str(ordinal_suffix(phrase.value));
    }
    text.push_str(last.trail);
    Some((text, end))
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
        return scaled(words, i + 1, word.core);
    }
    if i > 0 && is_number(&words[i - 1]) && words[i - 1].trail.is_empty() {
        return None;
    }
    // The digits after "point" belong to the number before it.
    if i > 0 && words[i - 1].is("point") {
        return None;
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
    let counted = words.get(at + 1).filter(|_| mark.trail.is_empty())?;
    if !mark.lead.is_empty() {
        return None;
    }
    if mark.is("x") && counted.is_any(MULTIPLIED) {
        return Some((format!("{digits}x"), at + 1));
    }
    if mark.is("k") && counted.is_any(COUNTED_IN_THOUSANDS) {
        return Some((format!("{digits}K"), at + 1));
    }
    None
}

const MULTIPLIED: &[&str] = &[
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
    "requests",
    "resolution",
    "rows",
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

fn decimal(words: &[Word<'_>], phrase: Phrase, digits: String) -> (String, usize) {
    let end = phrase.end;
    if phrase.ordinal
        || !words[end - 1].trail.is_empty()
        || !words
            .get(end)
            .is_some_and(|w| w.is("point") && w.trail.is_empty())
    {
        return (digits, end);
    }
    let mut fraction = String::new();
    let mut k = end + 1;
    while let Some(w) = words.get(k) {
        let Some(digit) = single_digit(w) else {
            break;
        };
        fraction.push(digit);
        k += 1;
        if !w.trail.is_empty() {
            break;
        }
    }
    if fraction.is_empty() {
        return (digits, end);
    }
    // "one point five million" is 1,500,000.
    if words[k - 1].trail.is_empty()
        && let Some(scale) = words
            .get(k)
            .and_then(|w| match w.core.to_ascii_lowercase().as_str() {
                "thousand" => Some(1_000_u64),
                "million" => Some(1_000_000),
                "billion" => Some(1_000_000_000),
                _ => None,
            })
        && let Ok(fraction_value) = fraction.parse::<u64>()
    {
        let denominator = 10_u64.pow(fraction.len() as u32);
        if (fraction_value * scale).is_multiple_of(denominator) {
            let value = phrase.value * scale + fraction_value * scale / denominator;
            return (grouped(value), k + 1);
        }
    }
    (format!("{digits}.{fraction}"), k)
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

/// The number that number words from word `i` say, as long as they read as one number.
fn parse_phrase(words: &[Word<'_>], i: usize) -> Option<Phrase> {
    let mut total = 0;
    let mut current = 0;
    let mut last: Option<Class> = None;
    let mut ordinal = false;
    let mut k = i;
    'words: while let Some(word) = words.get(k) {
        if k > i && !word.lead.is_empty() {
            break;
        }
        if k > i && word.is("and") && word.trail.is_empty() {
            let joins = matches!(
                last,
                Some(Class::Hundred | Class::Thousand | Class::Million)
            ) && words
                .get(k + 1)
                .and_then(|w| number_word(w.core))
                .is_some_and(|(_, _, class, _)| {
                    matches!(class, Class::Unit | Class::Teen | Class::Tens)
                });
            if !joins {
                break;
            }
            k += 1;
            continue;
        }
        let parts: Vec<_> = word.core.split('-').map(number_word).collect();
        if parts.iter().any(Option::is_none) {
            break;
        }
        // "thirty second" is more often a length of time than the 32nd.
        if k > i && word.is("second") {
            break;
        }
        for (_, value, class, is_ordinal) in parts.into_iter().flatten() {
            let fits = match (last, class) {
                (None, Class::Unit | Class::Teen | Class::Tens) => true,
                (Some(Class::Tens), Class::Unit) => current % 10 == 0 && value > 0,
                (
                    Some(Class::Hundred | Class::Thousand | Class::Million),
                    Class::Unit | Class::Teen | Class::Tens,
                ) => true,
                (Some(Class::Unit | Class::Teen), Class::Hundred) => true,
                (Some(Class::Tens), Class::Hundred) => false,
                (Some(prev), Class::Thousand | Class::Million) => {
                    prev != Class::Thousand && prev != Class::Million
                }
                _ => false,
            };
            if !fits {
                break 'words;
            }
            match class {
                Class::Hundred => current *= 100,
                Class::Thousand => {
                    total += current * 1_000;
                    current = 0;
                }
                Class::Million => {
                    total += current * 1_000_000;
                    current = 0;
                }
                _ => current += value,
            }
            last = Some(class);
            ordinal = is_ordinal;
        }
        k += 1;
        if ordinal || !word.trail.is_empty() {
            break;
        }
    }
    (k > i).then_some(Phrase {
        value: total + current,
        end: k,
        ordinal,
        words: k - i,
        year: false,
    })
}

fn number_word(core: &str) -> Option<(&'static str, u64, Class, bool)> {
    NUMBER_WORDS
        .iter()
        .find(|(word, ..)| core.eq_ignore_ascii_case(word))
        .copied()
}

/// A cardinal number, in digits or words. An ordinal before a number ("the first twenty
/// pages") is not one.
fn is_number(word: &Word<'_>) -> bool {
    word.core.bytes().all(|b| b.is_ascii_digit()) && !word.core.is_empty()
        || word
            .core
            .split('-')
            .all(|part| number_word(part).is_some_and(|(_, _, _, ordinal)| !ordinal))
}

fn grouped(value: u64) -> String {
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

fn ordinal_suffix(value: u64) -> &'static str {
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
