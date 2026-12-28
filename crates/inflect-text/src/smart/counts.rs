//! When a number under ten is a figure. From two on it nearly always is one: "3 or 4 tests", "the 2
//! designs", "I think it is 3". "The two of us", "my two cents" and "high five" stay words, and so
//! does "one" where it is no count: "the middle one", "one of them". Professional writes fewer
//! figures ([`Figures`]). Numbers from ten on are always figures and are written in `numbers.rs`.

use super::numbers::{Phrase, is_number, parse_phrase, small_cardinal};
use super::words::Word;

/// How far a mode goes towards figures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Figures {
    /// Professional: a lone count of something stays a word ("I wrote five tests"), and so does
    /// a number that starts a sentence.
    Formal,
    /// Every other mode: figures but for what is always said in words.
    Plain,
}

/// What a number counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counts {
    /// "minutes", "pixels", and "minute" in "a five minute break".
    Unit,
    Noun,
    /// "things", "reasons", "people".
    Vague,
}

/// Units, in the singular.
const UNITS: &[&str] = &[
    "second",
    "minute",
    "hour",
    "day",
    "week",
    "month",
    "year",
    "decade",
    "millisecond",
    "pixel",
    "degree",
    "inch",
    "foot",
    "yard",
    "mile",
    "meter",
    "metre",
    "centimeter",
    "millimeter",
    "kilometer",
    "kilo",
    "kilogram",
    "gram",
    "pound",
    "ounce",
    "ton",
    "liter",
    "litre",
    "gallon",
    "cup",
    "tablespoon",
    "teaspoon",
    "gigabyte",
    "megabyte",
    "kilobyte",
    "terabyte",
    "gig",
    "meg",
    "watt",
    "volt",
    "amp",
    "hertz",
    "euro",
    "cent",
    "calorie",
    "acre",
    "dollar",
    "percent",
    "feet",
    "inches",
    "px",
    "ms",
    "gb",
    "mb",
    "kb",
    "tb",
    "km",
    "cm",
    "mm",
    "kg",
    "lbs",
    "mph",
    "fps",
    "hz",
    "bucks",
    "grand",
];

/// Units whose "one" is a measurement, not "one day" or "one second".
const EXACT_UNITS: &[&str] = &[
    "millisecond",
    "pixel",
    "degree",
    "inch",
    "mile",
    "meter",
    "metre",
    "centimeter",
    "millimeter",
    "kilometer",
    "kilogram",
    "gram",
    "pound",
    "ounce",
    "liter",
    "litre",
    "gallon",
    "tablespoon",
    "teaspoon",
    "gigabyte",
    "megabyte",
    "kilobyte",
    "terabyte",
    "gig",
    "watt",
    "volt",
    "amp",
    "euro",
    "px",
    "ms",
    "gb",
    "mb",
    "kb",
    "tb",
    "km",
    "cm",
    "mm",
    "kg",
    "fps",
];

/// What a number and a word after it describe together: "a two bedroom flat", "a five star
/// review".
const COMPOUNDS: &[&str] = &[
    "bedroom",
    "character",
    "column",
    "digit",
    "door",
    "page",
    "person",
    "seat",
    "star",
];

/// Plurals that name no thing one would count: "three things", "two reasons".
const VAGUE: &[&str] = &[
    "approaches",
    "cases",
    "categories",
    "chances",
    "changes",
    "choices",
    "concerns",
    "examples",
    "factors",
    "features",
    "goals",
    "groups",
    "halves",
    "ideas",
    "issues",
    "items",
    "kinds",
    "options",
    "parts",
    "places",
    "points",
    "priorities",
    "problems",
    "questions",
    "reasons",
    "rules",
    "steps",
    "takeaways",
    "tasks",
    "teams",
    "things",
    "thoughts",
    "tips",
    "topics",
    "types",
    "versions",
    "words",
];

const PEOPLE: &[&str] = &[
    "boys",
    "brothers",
    "children",
    "colleagues",
    "cousins",
    "daughters",
    "friends",
    "girls",
    "guys",
    "kids",
    "men",
    "parents",
    "people",
    "persons",
    "sisters",
    "sons",
    "women",
];

/// Plurals that do not end in "s".
const OTHER_PLURALS: &[&str] = &["fish", "mice", "sheep", "teeth", "series"];

/// Words that end in "s" and are no plural.
const NO_PLURALS: &[&str] = &[
    "across",
    "afterwards",
    "always",
    "as",
    "besides",
    "comes",
    "does",
    "else's",
    "equals",
    "feels",
    "gets",
    "gives",
    "goes",
    "has",
    "helps",
    "his",
    "is",
    "its",
    "keeps",
    "less",
    "likes",
    "makes",
    "means",
    "needs",
    "nines",
    "nowadays",
    "others",
    "perhaps",
    "plus",
    "says",
    "seems",
    "sometimes",
    "sounds",
    "takes",
    "this",
    "thus",
    "times'",
    "towards",
    "unless",
    "us",
    "versus",
    "wants",
    "was",
    "works",
    "yes",
];

const SCALES: &[&str] = &["hundred", "thousand", "million", "billion"];

/// Shares of a whole: "two thirds" is no count.
const SHARES: &[&str] = &[
    "thirds", "quarters", "fourths", "fifths", "sixths", "sevenths", "eighths", "ninths", "tenths",
    "halves",
];

/// Words that end the search for what a number counts: "two was better", "one or two of us".
const NO_NOUN: &[&str] = &[
    "a", "about", "after", "am", "an", "and", "are", "as", "at", "be", "because", "been", "before",
    "but", "by", "can", "can't", "could", "did", "didn't", "do", "does", "doesn't", "don't", "for",
    "from", "had", "has", "have", "he", "her", "his", "how", "i", "if", "in", "into", "is",
    "isn't", "it", "its", "just", "like", "may", "might", "must", "my", "never", "no", "not", "of",
    "off", "on", "or", "our", "out", "over", "she", "should", "so", "than", "that", "the", "their",
    "them", "then", "there", "they", "this", "to", "too", "up", "was", "we", "were", "what",
    "when", "where", "which", "while", "who", "why", "will", "with", "won't", "would", "you",
    "your",
];

/// Words before a count of what both speakers know: "the two designs", "my three kids".
const DETERMINERS: &[&str] = &[
    "the", "these", "those", "my", "your", "his", "her", "our", "their", "its", "other", "both",
    "all",
];

const PRONOUNS: &[&str] = &["we", "you", "us", "them", "they"];

/// A number and what comes after it that are no count: "my two cents".
const IDIOMS: &[(&str, &str)] = &[
    ("two", "birds"),
    ("two", "cents"),
    ("two", "faces"),
    ("two", "heads"),
    ("two", "peas"),
    ("two", "sides"),
    ("two", "factor"),
    ("two", "way"),
    ("two", "ways"),
    ("two", "wrongs"),
    ("three", "cheers"),
    ("three", "ways"),
    ("three", "wishes"),
    ("seven", "seas"),
    ("nine", "lives"),
];

/// Words that a number labels: "step 3", "version 2". A number after one is never grouped:
/// "port 3000".
const LABELS: &[&str] = &[
    "act",
    "apartment",
    "appendix",
    "block",
    "case",
    "channel",
    "chapter",
    "code",
    "column",
    "draft",
    "episode",
    "error",
    "exercise",
    "exit",
    "extension",
    "figure",
    "flight",
    "gate",
    "grade",
    "highway",
    "issue",
    "iteration",
    "item",
    "lane",
    "level",
    "line",
    "milestone",
    "option",
    "order",
    "page",
    "part",
    "phase",
    "pin",
    "platform",
    "port",
    "question",
    "release",
    "room",
    "round",
    "route",
    "row",
    "season",
    "section",
    "slide",
    "sprint",
    "stage",
    "step",
    "suite",
    "table",
    "task",
    "ticket",
    "tier",
    "track",
    "unit",
    "version",
    "volume",
    "week",
    "year",
    "zip",
];

/// Words that may follow a label's number: "step one is done", "see page four for the chart".
const AFTER_LABEL: &[&str] = &[
    "again", "also", "and", "are", "at", "because", "but", "by", "can", "didn't", "does",
    "doesn't", "first", "for", "from", "has", "in", "is", "isn't", "looks", "needs", "now", "on",
    "only", "or", "says", "should", "shows", "so", "still", "then", "to", "today", "tomorrow",
    "until", "was", "wasn't", "we", "when", "where", "while", "will", "with", "works",
];

/// Whether the small number at word `i` is a figure in this mode.
/// `leads_a_list` says that the words are the line before a list: "Here are three things:".
pub(super) fn is_figure(
    words: &[Word<'_>],
    i: usize,
    value: u64,
    figures: Figures,
    leads_a_list: bool,
) -> bool {
    let next = words.get(i + 1).filter(|_| words[i].trail.is_empty());
    if next.is_some_and(|n| {
        // "Two or three ways" counts them.
        IDIOMS
            .iter()
            .any(|(number, noun)| words[i].is(number) && n.is(noun))
            && range_around(words, i).is_none()
            || n.is_any(SHARES)
    }) || i > 0 && words[i - 1].is_any(&["square", "cloud", "high"])
        || i > 0 && words[i - 1].is("number") && (value == 1 || figures == Figures::Formal)
        // "A 2- or three-day trip" would write one of them as a word.
        || words[i].trail.starts_with('-')
        // "Two or three hundred" would write one of them as a word.
        || next.is_some_and(|n| n.is_any(&["or", "to"]) && n.trail.is_empty())
            && words.get(i + 2).is_some_and(|w| is_number(w) && w.trail.is_empty())
            && words.get(i + 3).is_some_and(|w| w.is_any(SCALES))
        // "Three oh two" is read digit by digit.
        || next.is_some_and(|n| n.is("oh") && n.trail.is_empty())
        || i > 1 && words[i - 1].is("oh") && words[i - 1].trail.is_empty() && is_number(&words[i - 2])
        // "A day or two" is a few, and so is "one or two".
        || i > 2 && words[i - 1].is("or") && words[i].is("two") && words[i - 3].is_any(&["a", "an"])
        || i > 1 && words[i - 1].is("or") && words[i - 2].is("one") && range_around(words, i).is_none()
    {
        return false;
    }
    if let Some(range) = range_around(words, i) {
        return figures != Figures::Formal || !starts_sentence(words, range.from);
    }
    if is_label(words, i, value) || goes_on_a_label(words, i) {
        return true;
    }
    if starts_item(words, i) {
        return false;
    }
    let before = i.checked_sub(1).map(|at| &words[at]);
    if figures == Figures::Plain && value == 1 && beside_a_figure(words, i) {
        return true;
    }
    if figures == Figures::Plain && value > 1 {
        // "The two of us", "you two" and "between the two" are both, "in two" is apart, and "two
        // and two" is a saying.
        let counted = next.is_some() && what_it_counts(words, i + 1).is_some();
        let same = |at: Option<usize>| {
            at.and_then(|at| words.get(at))
                .is_some_and(|w| w.is(words[i].core))
        };
        let paired = i > 0 && same(i.checked_sub(2)) && words[i - 1].is_any(&["and", "by"])
            || next.is_some_and(|n| n.is_any(&["and", "by"])) && same(Some(i + 2));
        let both = value < 4
            && before.is_some_and(|w| {
                w.trail.is_empty() && (w.is_any(DETERMINERS) || w.is_any(PRONOUNS))
            });
        let apart = value == 2 && next.is_none() && before.is_some_and(|w| w.is("in"));
        return counted || !(both || apart || paired);
    }
    let starts = starts_sentence(words, i);
    if leads_a_list && !words[i..].iter().rev().skip(1).any(Word::ends_sentence)
        || starts && figures == Figures::Formal
    {
        return false;
    }
    if counted_together(words, i, value) {
        return true;
    }
    let Some(next) = next.filter(|_| !starts) else {
        return false;
    };
    if value == 1 {
        return singular_unit(next).is_some_and(|unit| EXACT_UNITS.contains(&unit));
    }
    match what_it_counts(words, i + 1) {
        Some((_, Counts::Unit)) => value > 0 || next.core.ends_with('s'),
        // "Zero errors" is "0 errors", but "zero reasons" stays.
        Some((_, Counts::Noun)) if figures == Figures::Plain => true,
        Some(_) => value > 0 && beside_a_large_count(words, i),
        None => false,
    }
}

/// "One, not two" and "one, two, three": the "one" is a number like those after it.
fn beside_a_figure(words: &[Word<'_>], i: usize) -> bool {
    let at = i
        + 1
        + usize::from(
            words
                .get(i + 1)
                .is_some_and(|w| w.is_any(&["not", "maybe"])),
        );
    words[i].trail == ","
        && words
            .get(at)
            .is_some_and(|w| small_cardinal(w).is_some_and(|value| value > 1))
}

/// The word starts the dictation, a line or a sentence.
pub(super) fn starts_sentence(words: &[Word<'_>], i: usize) -> bool {
    i == 0 || words[i - 1].ends_sentence() || words[i].starts_line()
}

/// The first word of a list's line: "1. Two eggs".
fn starts_item(words: &[Word<'_>], i: usize) -> bool {
    i > 0
        && (is_item_number(words, i - 1)
            || words[i - 1].core == "-" && (i == 1 || words[i - 1].starts_line()))
}

/// The "2." that numbers a line.
fn is_item_number(words: &[Word<'_>], i: usize) -> bool {
    (i == 0 || words[i].starts_line())
        && words[i].trail == "."
        && words[i].core.bytes().all(|b| b.is_ascii_digit())
}

/// The word is a plural noun as far as its letters tell.
pub(super) fn is_plural(word: &Word<'_>) -> bool {
    let core = word.core;
    word.lead.is_empty()
        && (core.len() > 2
            && core.ends_with('s')
            && !core.ends_with("ss")
            && !core.ends_with("'s")
            && !word.is_any(NO_PLURALS)
            || word.is_any(PEOPLE)
            || word.is_any(OTHER_PLURALS))
}

pub(super) fn is_unit(word: &Word<'_>) -> bool {
    unit(word).is_some()
}

/// The unit a word names in the singular or the plural.
fn unit(word: &Word<'_>) -> Option<&'static str> {
    singular_unit(word).or_else(|| {
        let singular = word.core.strip_suffix('s')?;
        UNITS
            .iter()
            .find(|unit| singular.eq_ignore_ascii_case(unit))
            .copied()
    })
}

fn singular_unit(word: &Word<'_>) -> Option<&'static str> {
    UNITS.iter().find(|unit| word.is(unit)).copied()
}

/// What the number before word `at` counts, up to two words later ("two new tests"), and where
/// that word is.
fn what_it_counts(words: &[Word<'_>], at: usize) -> Option<(usize, Counts)> {
    let first = words.get(at)?;
    if !words[at - 1].trail.is_empty() {
        return None;
    }
    let goes_on = first.trail.is_empty() && at + 1 < words.len();
    if first.is_any(COMPOUNDS) && goes_on {
        return Some((at, Counts::Unit));
    }
    for k in at..(at + 3).min(words.len()) {
        let word = &words[k];
        if !word.lead.is_empty() || is_number(word) || word.is_any(NO_NOUN) {
            return None;
        }
        if unit(word).is_some() {
            // "Two second place finishes" counts no seconds.
            let place = word.is("second") && words.get(k + 1).is_some_and(|w| w.is("place"));
            return (!place).then_some((k, Counts::Unit));
        }
        if is_plural(word) {
            let vague = word.is_any(VAGUE) || word.is_any(PEOPLE);
            return Some((k, if vague { Counts::Vague } else { Counts::Noun }));
        }
        if !word.trail.is_empty() {
            return None;
        }
    }
    None
}

/// Whether the number before word `at` counts something: "minutes", "new tests".
pub(super) fn counts_something(words: &[Word<'_>], at: usize) -> bool {
    at < words.len() && what_it_counts(words, at).is_some()
}

/// Whether the number before word `at` counts something that a name such as "Q3" is never put
/// before: "press C two times", "plan B three people". "Q three numbers" is about Q3.
pub(super) fn counts_no_name(words: &[Word<'_>], at: usize) -> bool {
    at < words.len()
        && match what_it_counts(words, at) {
            Some((_, Counts::Unit | Counts::Vague)) => true,
            Some((noun, Counts::Noun)) => words[noun].is("times"),
            None => false,
        }
}

/// "Two changes and three tests", "one designer, two engineers": counts side by side are all
/// figures.
fn counted_together(words: &[Word<'_>], i: usize, value: u64) -> bool {
    let Some(noun) = noun_of_count(words, i, value) else {
        return false;
    };
    let after = {
        let joined = words[noun].trail == ",";
        let mut k = noun + 1;
        let and = (joined || words[noun].trail.is_empty())
            && words
                .get(k)
                .is_some_and(|w| w.is_any(&["and", "or", "plus"]));
        k += usize::from(and);
        (and || joined).then_some(k)
    };
    let counts_at = |k: usize, least: u64| {
        words.get(k).is_some_and(is_number)
            && !tells_them_apart(words, k)
            && count_value(words, k)
                .is_some_and(|other| other >= least && noun_of_count(words, k, other).is_some())
    };
    if tells_them_apart(words, i) {
        return false;
    }
    // One of the two counts is more than one: "one apple and one pear" stays.
    let least = if value == 1 { 2 } else { 1 };
    if after.is_some_and(|k| counts_at(k, least)) {
        return true;
    }
    let Some(mut end) = i.checked_sub(1) else {
        return false;
    };
    if words[end].is_any(&["and", "or", "plus"]) && words[end].trail.is_empty() && end > 0 {
        end -= 1;
        if !matches!(words[end].trail, "" | ",") {
            return false;
        }
    } else if words[end].trail != "," {
        return false;
    }
    (1..=3).any(|back| {
        end.checked_sub(back).is_some_and(|k| {
            counts_at(k, least)
                && !is_item_number(words, k)
                && count_value(words, k).and_then(|other| noun_of_count(words, k, other))
                    == Some(end)
        })
    })
}

/// "One white and one black": the number at word `k` is no count.
fn tells_them_apart(words: &[Word<'_>], k: usize) -> bool {
    words[k].is("one")
        && words[k + 1..(k + 5).min(words.len())]
            .windows(2)
            .any(|pair| pair[0].is_any(&["and", "or"]) && pair[1].is("one"))
}

/// The value of the count at word `k`, in words or in figures.
fn count_value(words: &[Word<'_>], k: usize) -> Option<u64> {
    words[k].core.parse().ok().or_else(|| {
        parse_phrase(words, k)
            .filter(|p| !p.ordinal)
            .map(|p| p.value)
    })
}

/// The noun counted by the number at word `i`. "One" counts a singular, right after it.
fn noun_of_count(words: &[Word<'_>], i: usize, value: u64) -> Option<usize> {
    if !words[i].trail.is_empty() {
        return None;
    }
    if value == 1 {
        let next = words.get(i + 1)?;
        let plain = next.lead.is_empty()
            && !next.is_any(NO_NOUN)
            && !is_number(next)
            && !next.is_any(&[
                "more", "thing", "time", "day", "way", "last", "second", "minute",
            ])
            && next.core.chars().all(char::is_alphabetic);
        return plain.then_some(i + 1);
    }
    let end = parse_phrase(words, i).map_or(i + 1, |p| p.end);
    what_it_counts(words, end).map(|(at, _)| at)
}

/// Another count in the sentence is ten or more, or a figure already: "15 people gave 6 answers".
fn beside_a_large_count(words: &[Word<'_>], i: usize) -> bool {
    const REACH: usize = 12;
    let large = |k: usize| {
        is_number(&words[k])
            && small_cardinal(&words[k]).is_none()
            && !is_item_number(words, k)
            && matches!(
                noun_of_count(words, k, 2).and_then(|at| what_it_counts(words, at)),
                Some((_, Counts::Noun | Counts::Vague))
            )
    };
    let before = (i.saturating_sub(REACH)..i)
        .rev()
        .take_while(|&k| !words[k].ends_sentence())
        .any(large);
    before
        || (i + 1..(i + REACH).min(words.len()))
            .take_while(|&k| !words[k - 1].ends_sentence())
            .any(large)
}

/// "Step three", "version two": the number labels the word before it.
fn is_label(words: &[Word<'_>], i: usize, value: u64) -> bool {
    if !follows_label(words, i) {
        return false;
    }
    // "The round one" is the thing that is round.
    if value == 1 && i > 1 && words[i - 2].is_any(&["the", "a", "an", "this", "that", "other"]) {
        return false;
    }
    let next = words.get(i + 1).filter(|_| words[i].trail.is_empty());
    match next {
        None => true,
        // "Enter the room one at a time."
        Some(next) if value == 1 => next.is_any(AFTER_LABEL) && !next.is_any(&["at", "by"]),
        // "On this page two things are off."
        // "Section two of the contract", but not "the room two of us share".
        Some(next) if next.is("of") => words
            .get(i + 2)
            .is_some_and(|w| w.is_any(&["the", "this", "that", "our", "my", "your", "a"])),
        Some(next) => next.is_any(AFTER_LABEL) || !counts_something(words, i + 1),
    }
}

/// "Step one and two are fine": the second number labels the same word.
fn goes_on_a_label(words: &[Word<'_>], i: usize) -> bool {
    let Some(first) = i.checked_sub(2) else {
        return false;
    };
    let next = words.get(i + 1).filter(|_| words[i].trail.is_empty());
    words[i - 1].is_any(&["and", "or"])
        && words[i - 1].trail.is_empty()
        && is_number(&words[first])
        && follows_label(words, first)
        && words[first].trail.is_empty()
        && next.is_none_or(|next| next.is_any(AFTER_LABEL) && !counts_something(words, i + 1))
}

pub(super) fn follows_label(words: &[Word<'_>], i: usize) -> bool {
    i > 0 && words[i - 1].trail.is_empty() && words[i - 1].is_any(LABELS)
}

/// Two numbers that belong together: "3 or 4", "2 to 3", "9 out of 10".
pub(super) struct Range {
    pub from: usize,
}

/// The range that the number at word `i` starts or ends.
pub(super) fn range_around(words: &[Word<'_>], i: usize) -> Option<Range> {
    range_from(words, i)
        .or_else(|| range_from(words, i.checked_sub(2)?).filter(|_| !words[i - 1].is("of")))
        .or_else(|| range_from(words, i.checked_sub(3)?).filter(|_| words[i - 1].is("of")))
}

fn range_from(words: &[Word<'_>], from: usize) -> Option<Range> {
    let first = &words[from];
    let low = small_cardinal(first)
        .or_else(|| first.core.parse().ok())
        .or_else(|| simple(words, from).map(|p| p.value))?;
    let link = words.get(from + 1)?;
    if !first.trail.is_empty() || !link.trail.is_empty() {
        return None;
    }
    let before = from.checked_sub(1).map(|at| &words[at]);
    // "One, two or three" lists the numbers.
    if before.is_some_and(|w| is_number(w) || w.is("point")) {
        return None;
    }
    let out_of = link.is("out") && words.get(from + 2).is_some_and(|w| w.is("of"));
    let to = from + 2 + usize::from(out_of);
    let second = words.get(to)?;
    let (high, end) = match second.core.parse::<u64>() {
        Ok(high) => (high, to + 1),
        Err(_) => simple(words, to).map(|p| (p.value, p.end))?,
    };
    let next = words.get(end).filter(|_| words[end - 1].trail.is_empty());
    // "Two or three hundred" is two hundred or three hundred.
    if next.is_some_and(|w| w.is_any(SCALES)) {
        return None;
    }
    let measured = matches!(what_it_counts_after(words, end), Some(Counts::Unit));
    let is_range = if out_of {
        true
    } else if link.is("or") {
        // "One or two ideas" is a few.
        high > low && (low > 1 || measured)
    } else if link.is("to") {
        // "One to one", and "give two to one of them".
        low != high && !(high == 1 && next.is_some_and(|w| w.is_any(&["of", "more", "another"])))
    } else if link.is("and") {
        before.is_some_and(|w| w.is("between"))
    } else if link.is("by") {
        // "Eight by ten feet", but "one by one".
        low != high && (measured || low.max(high) >= 10)
    } else if link.is("in") {
        low == 1 && (3..=100).contains(&high)
    } else {
        link.is_any(&["through", "versus", "vs"])
    };
    is_range.then_some(Range { from })
}

fn what_it_counts_after(words: &[Word<'_>], at: usize) -> Option<Counts> {
    what_it_counts(words, at).map(|(_, counts)| counts)
}

/// A number under a hundred, spoken without a scale.
fn simple(words: &[Word<'_>], at: usize) -> Option<Phrase> {
    parse_phrase(words, at).filter(|p| !p.ordinal && p.value < 100)
}
