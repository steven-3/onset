//! The times people say: "at 5", "tomorrow morning", "in half an hour", "on Friday at noon".
//! English only, like the commands themselves.

use super::super::agenda::AgendaZone;
use super::words::{Words, number};

const MINUTE: u64 = 60 * 1000;
const HOURS: i64 = 60;
/// Nobody asks to be reminded between midnight and this hour without saying so.
const DAY_BEGINS: i64 = 7 * HOURS;
/// Before this hour it is still the night of the day before, and "tomorrow" is after sleeping.
const NIGHT_ENDS: i64 = 3 * HOURS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Am,
    Pm,
    /// 17:00, or noon.
    Known,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Clock {
    hour: i64,
    minute: i64,
    half: Option<Half>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Day {
    Today,
    Tomorrow,
    In(i64),
    /// From Sunday on. `next`: not the one of this week.
    Weekday {
        day: i64,
        next: bool,
    },
    Date {
        month: Option<i64>,
        day: i64,
    },
    NextMonth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Morning,
    Afternoon,
    Evening,
    Night,
}

/// What was said about the time. Its parts can stand apart: "tomorrow remind me at 5".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct When {
    day: Option<Day>,
    part: Option<Part>,
    clock: Option<Clock>,
    after: Option<u64>,
    /// "Later": it says nothing, but it is no part of the title.
    vague: bool,
    /// It can be nothing but a time, also in the middle of a sentence.
    strong: bool,
}

/// When a reminder is due. Without a time, its day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Due {
    pub(super) at: u64,
    pub(super) whole_day: bool,
}

impl When {
    pub(super) fn is_strong(&self) -> bool {
        self.strong
    }

    pub(super) fn has_clock(&self) -> bool {
        self.clock.is_some() || self.after.is_some() || self.part.is_some()
    }

    pub(super) fn is_clear(&self) -> bool {
        self.has_clock() || self.day.is_some()
    }

    /// Both together, unless they say two different things.
    pub(super) fn and(self, other: Self) -> Option<Self> {
        let clash = self.day.is_some() && other.day.is_some()
            || self.clock.is_some() && other.clock.is_some()
            || self.part.is_some() && other.part.is_some()
            || self.after.is_some() && other.is_clear()
            || other.after.is_some() && self.is_clear();
        (!clash).then_some(Self {
            day: self.day.or(other.day),
            part: self.part.or(other.part),
            clock: self.clock.or(other.clock),
            after: self.after.or(other.after),
            vague: self.vague || other.vague,
            strong: self.strong || other.strong || self.day.is_some() && other.clock.is_some(),
        })
    }

    /// The moment it means. A time that is over today, said with "today", is no clear time.
    pub(super) fn due(&self, zone: &AgendaZone, now: u64) -> Due {
        if let Some(after) = self.after {
            let at = (now + after).div_ceil(MINUTE) * MINUTE;
            return Due {
                at,
                whole_day: false,
            };
        }
        let (today, minute) = zone.local(now);
        let day = self.day.map(|day| resolve(day, today, minute));
        let at_minute = match (self.clock, self.part) {
            (Some(clock), part) => clock.minutes(part, matches!(self.day, None | Some(Day::Today))),
            (None, Some(part)) => vec![part.usual()],
            (None, None) => Vec::new(),
        };
        let moments = |day: i64| -> Vec<u64> {
            at_minute
                .iter()
                .map(|minute| zone.at(day + minute / (24 * HOURS), minute % (24 * HOURS)))
                .collect()
        };
        let whole = |day: i64| Due {
            at: zone.at(day, 0),
            whole_day: true,
        };
        let timed = |at: u64| Due {
            at,
            whole_day: false,
        };
        if at_minute.is_empty() {
            return whole(day.unwrap_or(today));
        }
        let said_today = matches!(self.day, Some(Day::Today))
            || self.day.is_none() && matches!(self.part, Some(Part::Night)) && self.clock.is_none();
        match day {
            Some(day) if day != today => timed(moments(day)[0]),
            // This afternoon, said in the afternoon, is soon.
            _ if self.clock.is_none() && said_today => {
                let usual = moments(today)[0];
                timed(if usual > now {
                    usual
                } else {
                    (now + HOURS as u64 * MINUTE).div_ceil(MINUTE) * MINUTE
                })
            }
            Some(day) => moments(day)
                .into_iter()
                .find(|at| *at > now)
                .map_or(whole(day), timed),
            None => {
                let next: Vec<u64> = (0..=1).flat_map(|on| moments(today + on)).collect();
                let awake = |at: &&u64| {
                    self.is_exact() || minute < DAY_BEGINS || zone.local(**at).1 >= DAY_BEGINS
                };
                let found = next.iter().filter(|at| **at > now);
                timed(
                    *found
                        .clone()
                        .find(awake)
                        .or(found.min())
                        .unwrap_or(&next[0]),
                )
            }
        }
    }

    fn is_exact(&self) -> bool {
        self.part.is_some() || self.clock.is_some_and(|clock| clock.half.is_some())
    }
}

impl Clock {
    /// The minutes of the day it can mean, the likelier first, or by time when it is about today.
    /// More than a day: after midnight.
    fn minutes(self, part: Option<Part>, by_time: bool) -> Vec<i64> {
        let Self { hour, minute, half } = self;
        let at = |hour: i64| hour * HOURS + minute;
        let twelve = hour % 12;
        match (half, part) {
            (Some(Half::Am), _) => vec![at(twelve)],
            (Some(Half::Pm), _) => vec![at(twelve + 12)],
            (Some(Half::Known), _) => vec![at(hour)],
            (None, Some(Part::Morning)) => vec![at(twelve)],
            (None, Some(Part::Afternoon | Part::Evening)) if hour != 12 => vec![at(twelve + 12)],
            (None, Some(Part::Evening | Part::Night)) if hour == 12 || twelve < 5 => {
                vec![at(twelve + 24)]
            }
            (None, Some(_)) => vec![at(twelve + 12)],
            (None, None) if by_time => vec![at(twelve), at(twelve + 12)],
            (None, None) if (1..7).contains(&twelve) || hour == 12 => vec![at(twelve + 12)],
            (None, None) => vec![at(twelve)],
        }
    }
}

impl Part {
    fn usual(self) -> i64 {
        match self {
            Self::Morning => 9 * HOURS,
            Self::Afternoon => 15 * HOURS,
            Self::Evening => 19 * HOURS,
            Self::Night => 20 * HOURS,
        }
    }
}

fn resolve(day: Day, today: i64, minute: i64) -> i64 {
    match day {
        Day::Today => today,
        Day::Tomorrow if minute < NIGHT_ENDS => today,
        Day::Tomorrow => today + 1,
        Day::In(days) => today + days,
        Day::Weekday { day, next } => {
            let now = weekday(today);
            let ahead = (day - now - 1).rem_euclid(7) + 1;
            // Weeks begin on Monday here.
            let this_week = (now + 6) % 7 + ahead < 7;
            today + ahead + if next && this_week { 7 } else { 0 }
        }
        Day::Date { month, day } => {
            let (year, this_month, _) = civil(today);
            (0..24)
                .map(|on| {
                    let months = this_month - 1 + on;
                    (year + months / 12, months % 12 + 1)
                })
                .filter(|(_, at)| month.is_none_or(|month| month == *at))
                .map(|(year, month)| (days(year, month, day), month))
                .find(|(at, month)| *at >= today && civil(*at).1 == *month)
                .map_or(today, |(at, _)| at)
        }
        Day::NextMonth => {
            let (year, month, _) = civil(today);
            days(year + month / 12, month % 12 + 1, 1)
        }
    }
}

/// Sunday is 0. Days count from the first of 1970, a Thursday.
pub(super) fn weekday(day: i64) -> i64 {
    (day + 4).rem_euclid(7)
}

/// The days from 1970 to a date, and back (Howard Hinnant's `days_from_civil`).
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

pub(super) fn civil(day: i64) -> (i64, i64, i64) {
    let day = day + 719_468;
    let era = day.div_euclid(146_097);
    let of_era = day.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let date = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month <= 2), month, date)
}

pub(super) const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
pub(super) const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

// MARK: Reading

/// The time that starts at `at`, as long as it goes on, and where it ends.
pub(super) fn read(words: &Words, at: usize) -> Option<(When, usize)> {
    let (mut when, mut end) = piece(words, at)?;
    while let Some((more, next)) = piece(words, end) {
        let Some(both) = when.and(more) else { break };
        (when, end) = (both, next);
    }
    Some((when, end))
}

fn piece(words: &Words, at: usize) -> Option<(When, usize)> {
    let word = words.at(at);
    if word.is_empty() {
        return None;
    }
    vague(words, at)
        .or_else(|| after(words, at))
        .or_else(|| day(words, at))
        .or_else(|| part(words, at))
        .or_else(|| {
            let (from, said) = match word {
                "at" if matches!(words.at(at + 1), "about" | "around" | "exactly") => {
                    (at + 2, true)
                }
                "at" | "by" | "around" | "before" | "@" => (at + 1, true),
                "for" => (at + 1, false),
                _ => (at, false),
            };
            let (clock, end, strong) = clock(words, from, said)?;
            (said || strong).then_some((
                When {
                    clock: Some(clock),
                    strong,
                    ..When::default()
                },
                end,
            ))
        })
}

fn vague(words: &Words, at: usize) -> Option<(When, usize)> {
    const VAGUE: &[&str] = &[
        "later today",
        "later on",
        "later",
        "soon",
        "sometime today",
        "sometime",
        "at some point today",
        "at some point",
        "in a bit",
        "in a little bit",
        "in a while",
        "in a little while",
    ];
    let end = VAGUE.iter().find_map(|it| words.reads(at, it))?;
    let when = When {
        vague: true,
        strong: true,
        ..When::default()
    };
    Some((when, end))
}

/// "in 20 minutes", "in an hour and a half", "two hours from now", "in 3 days".
fn after(words: &Words, at: usize) -> Option<(When, usize)> {
    let said_in = matches!(words.at(at), "in" | "within");
    let from = at + usize::from(said_in);
    let (mut minutes, whole_days, mut end) = duration(words, from)?;
    if !whole_days
        && words.at(end) == "and"
        && let Some((more, false, next)) = duration(words, end + 1)
    {
        (minutes, end) = (minutes + more, next);
    } else if let Some(next) = words.reads(end, "and a half") {
        // "in an hour and a half"
        let unit = if words.at(end - 1).starts_with("hour") {
            60
        } else {
            0
        };
        (minutes, end) = (minutes + unit / 2, next);
    } else if let Some((more, false, next)) = duration(words, end) {
        // "in 1 hour 20 minutes"
        (minutes, end) = (minutes + more, next);
    }
    if let Some(next) = words.reads(end, "from now") {
        end = next;
    } else if !said_in {
        return None;
    } else if words.at(end) == "time" {
        end += 1;
    }
    let mut when = When {
        strong: true,
        ..When::default()
    };
    if whole_days {
        when.day = Some(Day::In(minutes as i64 / (24 * 60)));
    } else {
        when.after = Some(minutes.max(1) * MINUTE);
    }
    Some((when, end))
}

/// In minutes, and whether it counts in days.
fn duration(words: &Words, at: usize) -> Option<(u64, bool, usize)> {
    if let Some(end) = words
        .reads(at, "half an hour")
        .or_else(|| words.reads(at, "half hour"))
        .or_else(|| words.reads(at, "a half hour"))
    {
        return Some((30, false, end));
    }
    if let Some(end) = words
        .reads(at, "a quarter of an hour")
        .or_else(|| words.reads(at, "quarter of an hour"))
    {
        return Some((15, false, end));
    }
    if let Some(end) = words.reads(at, "three quarters of an hour") {
        return Some((45, false, end));
    }
    // In halves, for "2.5 hours".
    let counted = |at: usize| -> Option<(u64, usize)> {
        for (said, count) in [("a couple of", 2), ("a couple", 2), ("couple of", 2)] {
            if let Some(end) = words.reads(at, said) {
                return Some((count * 2, end));
            }
        }
        if let Some(end) = words.reads(at, "a few") {
            // Of minutes it is five, of anything else three.
            let minutes = words.at(end).starts_with("min");
            return Some((if minutes { 10 } else { 6 }, end));
        }
        let word = words.at(at);
        if matches!(word, "a" | "an") {
            return Some((2, at + 1));
        }
        if let Some((whole, "5")) = word.split_once('.') {
            let whole = whole.parse::<u64>().ok()?;
            return Some((whole.saturating_mul(2).saturating_add(1), at + 1));
        }
        let (count, end) = number(words, at)?;
        let count = u64::try_from(count).ok()? * 2;
        Some(match words.reads(end, "and a half") {
            Some(end) => (count + 1, end),
            None => (count, end),
        })
    };
    // "20min" is one word.
    let glued = || {
        let word = words.at(at);
        let digits = word.find(|c: char| !c.is_ascii_digit())?;
        let count = word[..digits].parse::<u64>().ok()?;
        Some((count.saturating_mul(2), &word[digits..], at + 1))
    };
    let (halves, unit, end) = match counted(at) {
        Some((halves, end)) => (halves, words.at(end), end + 1),
        None => glued()?,
    };
    let halves = halves.min(2 * 10_000);
    let (minutes, whole_days) = match unit {
        "minute" | "minutes" | "min" | "mins" | "m" => (1, false),
        "hour" | "hours" | "hr" | "hrs" | "h" => (60, false),
        "second" | "seconds" | "secs" | "sec" => return Some((halves.div_ceil(120), false, end)),
        "day" | "days" => (24 * 60, true),
        "week" | "weeks" => (7 * 24 * 60, true),
        _ => return None,
    };
    Some((halves * minutes / 2, whole_days, end))
}

fn day(words: &Words, at: usize) -> Option<(When, usize)> {
    let mut from = at;
    if matches!(words.at(from), "on" | "by" | "for" | "until") {
        from += 1;
    }
    let said_on = words.at(at) == "on";
    let of = |day: Day, end: usize, strong: bool| {
        let when = When {
            day: Some(day),
            strong,
            ..When::default()
        };
        Some((when, end))
    };
    if let Some(end) = words
        .reads(from, "the day after tomorrow")
        .or_else(|| words.reads(from, "day after tomorrow"))
    {
        return of(Day::In(2), end, true);
    }
    if let Some(end) = words.reads(from, "end of the day").or_else(|| {
        words
            .reads(from, "the end of the day")
            .or_else(|| words.reads(from, "end of day"))
            .or_else(|| words.reads(from, "eod"))
    }) {
        let when = When {
            day: Some(Day::Today),
            clock: Some(Clock {
                hour: 17,
                minute: 0,
                half: Some(Half::Known),
            }),
            strong: true,
            ..When::default()
        };
        return Some((when, end));
    }
    match words.at(from) {
        "today" => return of(Day::Today, from + 1, false),
        "tomorrow" | "tomorrows" | "tmrw" => return of(Day::Tomorrow, from + 1, false),
        "tonight" => {
            let when = When {
                day: Some(Day::Today),
                part: Some(Part::Night),
                ..When::default()
            };
            return Some((when, from + 1));
        }
        _ => {}
    }
    let (next, name) = match words.at(from) {
        "next" => (true, from + 1),
        "this" | "coming" => (false, from + 1),
        _ => (false, from),
    };
    match words.at(name) {
        "week" if next => return of(Day::In(7), name + 1, false),
        "month" if next => return of(Day::NextMonth, name + 1, false),
        "weekend" => return of(Day::Weekday { day: 6, next }, name + 1, false),
        "the" if words.at(name + 1) == "weekend" => {
            return of(Day::Weekday { day: 6, next }, name + 2, false);
        }
        _ => {}
    }
    if let Some(day) = place_in(&WEEKDAYS, words.at(name)) {
        return of(Day::Weekday { day, next }, name + 1, false);
    }
    // "January 5", "January 5th", "the 5th of January", "on the 5th"
    if let Some(month) = month(words.at(from))
        && let Some(day) = date(words.at(from + 1), true)
    {
        let month = Some(month + 1);
        return of(Day::Date { month, day }, from + 2, true);
    }
    let the = usize::from(words.at(from) == "the");
    let day = date(words.at(from + the), true)?;
    let end = from + the + 1;
    let of_month = usize::from(words.at(end) == "of");
    if let Some(month) = month(words.at(end + of_month)) {
        let month = Some(month + 1);
        return of(Day::Date { month, day }, end + of_month + 1, true);
    }
    let day = date(words.at(from + the), false)?;
    (said_on && the == 1)
        .then(|| of(Day::Date { month: None, day }, end, false))
        .flatten()
}

fn place_in(names: &[&str], word: &str) -> Option<i64> {
    let at = names.iter().position(|name| {
        let name = name.to_ascii_lowercase();
        word == name || word.strip_suffix('s') == Some(name.as_str())
    })?;
    Some(at as i64)
}

/// "May" is also a word of its own, so it needs its number right behind it, as all of them do.
fn month(word: &str) -> Option<i64> {
    place_in(&MONTHS, word).or_else(|| {
        (word.len() == 3)
            .then(|| {
                MONTHS
                    .iter()
                    .position(|name| name[..3].eq_ignore_ascii_case(word))
            })
            .flatten()
            .map(|at| at as i64)
    })
}

/// `plain`: also "5", and not only "5th".
fn date(word: &str, plain: bool) -> Option<i64> {
    const ORDINALS: [&str; 12] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth", "eleventh", "twelfth",
    ];
    if let Some(at) = ORDINALS.iter().position(|name| *name == word) {
        return Some(at as i64 + 1);
    }
    let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let ending = &word[digits.len()..];
    let fits = matches!(ending, "st" | "nd" | "rd" | "th") || plain && ending.is_empty();
    digits
        .parse()
        .ok()
        .filter(|day| fits && (1..=31).contains(day))
}

fn part(words: &Words, at: usize) -> Option<(When, usize)> {
    let named = |word: &str| match word {
        "morning" | "mornings" => Some(Part::Morning),
        "afternoon" => Some(Part::Afternoon),
        "evening" => Some(Part::Evening),
        "night" => Some(Part::Night),
        _ => None,
    };
    let (this, end) = match (words.at(at), words.at(at + 1)) {
        ("this", _) => (true, at + 1),
        ("in", "the") => (false, at + 2),
        ("at", "night") => (false, at + 1),
        // "tomorrow morning", "Monday evening"
        _ if at > 0 && day(words, at - 1).is_some_and(|(_, end)| end == at) => (false, at),
        _ => return None,
    };
    let when = When {
        day: this.then_some(Day::Today),
        part: Some(named(words.at(end))?),
        ..When::default()
    };
    Some((when, end + 1))
}

/// A time of day, where it ends, and whether it can be nothing else. `said_at`: after "at", where a
/// bare number is an hour.
fn clock(words: &Words, at: usize, said_at: bool) -> Option<(Clock, usize, bool)> {
    let known = |hour: i64, end: usize| {
        let half = Some(Half::Known);
        let clock = Clock {
            hour,
            minute: 0,
            half,
        };
        Some((clock, end, true))
    };
    match words.at(at) {
        "noon" | "midday" | "lunchtime" => return known(12, at + 1),
        "lunch" if said_at => return known(12, at + 1),
        "midnight" => return known(24, at + 1),
        _ => {}
    }
    let hour_of = |at: usize| number(words, at).filter(|(hour, _)| (1..=12).contains(hour));
    let past = |hour: i64, minute: i64, end: usize| {
        let (hour, minute) = if minute < 0 {
            ((hour + 10) % 12 + 1, 60 + minute)
        } else {
            (hour, minute)
        };
        with_half(words, hour, minute, end, true)
    };
    if let Some(from) = words.reads(at, "half past") {
        let (hour, end) = hour_of(from)?;
        return past(hour, 30, end);
    }
    let quarter = at + usize::from(words.at(at) == "a");
    let minutes = if words.at(quarter) == "quarter" {
        Some((15, quarter + 1))
    } else {
        number(words, at)
            .map(|(minutes, end)| (minutes, end + usize::from(words.at(end) == "minutes")))
    };
    if let Some((minutes @ 1..=59, end)) = minutes
        && let Some((hour, past_end)) = hour_of(end + 1)
    {
        match words.at(end) {
            "past" | "after" => return past(hour, minutes, past_end),
            "to" | "till" | "before" => return past(hour, -minutes, past_end),
            _ => {}
        }
    }

    let word = words.at(at);
    // "5pm", "5:30pm", "17:00", "5.30", "1730"
    let (digits, glued) = match word.strip_suffix("am").or_else(|| word.strip_suffix("pm")) {
        Some(digits) if digits.starts_with(|c: char| c.is_ascii_digit()) => (digits, true),
        _ => (word, false),
    };
    let split = digits.split_once([':', '.', 'h']);
    if let Some((hour, minute)) = split
        && minute.len() == 2
        && let (Ok(hour), Ok(minute)) = (hour.parse::<i64>(), minute.parse::<i64>())
        && hour <= 24
        && minute < 60
    {
        return if glued {
            glued_half(word, hour, minute, at + 1)
        } else {
            with_half(words, hour, minute, at + 1, true)
        };
    }
    if (3..=4).contains(&digits.len())
        && let Ok(value) = digits.parse::<i64>()
    {
        let (hour, minute) = (value / 100, value % 100);
        if hour > 24 || minute > 59 || !(glued || said_at) {
            return None;
        }
        return if glued {
            glued_half(word, hour, minute, at + 1)
        } else {
            with_half(words, hour, minute, at + 1, false)
        };
    }
    if glued {
        return glued_half(word, digits.parse().ok()?, 0, at + 1);
    }
    let (hour, end) = number(words, at).filter(|(hour, _)| (0..=24).contains(hour))?;
    if let Some(end) = words
        .reads(end, "oclock")
        .or_else(|| words.reads(end, "o clock"))
    {
        return with_half(words, hour, 0, end, true);
    }
    // "five thirty", "5 30", "five oh five"
    let oh = usize::from(matches!(words.at(end), "oh" | "o"));
    if let Some((minute, minute_end)) = number(words, end + oh)
        && (oh == 1 && minute < 10 || oh == 0 && (10..60).contains(&minute))
        && (said_at || half_at(words, minute_end).is_some())
    {
        return with_half(words, hour, minute, minute_end, false);
    }
    with_half(words, hour, 0, end, false)
}

fn glued_half(word: &str, hour: i64, minute: i64, end: usize) -> Option<(Clock, usize, bool)> {
    let half = if word.ends_with("am") {
        Half::Am
    } else {
        Half::Pm
    };
    let half = Some(if hour > 12 { Half::Known } else { half });
    let clock = Clock { hour, minute, half };
    (hour <= 24).then_some((clock, end, true))
}

fn half_at(words: &Words, at: usize) -> Option<(Half, usize)> {
    match (words.at(at), words.at(at + 1)) {
        ("am", _) => Some((Half::Am, at + 1)),
        ("pm", _) => Some((Half::Pm, at + 1)),
        ("a", "m") => Some((Half::Am, at + 2)),
        ("p", "m") => Some((Half::Pm, at + 2)),
        _ => None,
    }
}

fn with_half(
    words: &Words,
    hour: i64,
    minute: i64,
    end: usize,
    strong: bool,
) -> Option<(Clock, usize, bool)> {
    let (half, end, strong) = match half_at(words, end) {
        // "17 pm" is said now and then.
        Some((half, end)) => (Some(if hour > 12 { Half::Known } else { half }), end, true),
        None if hour > 12 || hour == 0 => (Some(Half::Known), end, strong),
        None => (None, end, strong),
    };
    Some((Clock { hour, minute, half }, end, strong))
}
