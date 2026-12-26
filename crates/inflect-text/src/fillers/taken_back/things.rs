//! The things a correction swaps: a time for a time, an amount for an amount, a name for a name.

use super::Said;
use crate::fillers::{NUMBER_WORDS, is_function_stutter_word};

/// What a thing is. More than one bit where only the rest of the sentence could tell.
pub(super) type Kinds = u16;
const TIME: Kinds = 1;
const NUMBER: Kinds = 2;
const MONEY: Kinds = 4;
const PERCENT: Kinds = 8;
const DAY: Kinds = 16;
const DATE: Kinds = 32;
/// "The fifth", "13th".
const ORDINAL: Kinds = 64;
/// "Twice", "three times".
const OFTEN: Kinds = 128;
/// "Budget dot pdf", "source slash main dot rs".
const CODE: Kinds = 256;

/// "On next Monday morning", "at three thirty pm", "about twenty dollars".
#[derive(Debug, Clone, Copy)]
pub(super) struct Thing {
    /// Where it starts, its preposition included.
    pub(super) from: usize,
    pub(super) has_preposition: bool,
    /// Where it starts without the preposition: "next", "the", "about".
    pub(super) lead: usize,
    /// "Monday", "three thirty".
    pub(super) core: usize,
    pub(super) core_end: usize,
    /// Its unit or part of the day included: "morning", "pm", "dollars".
    pub(super) end: usize,
    pub(super) kinds: Kinds,
}

impl Thing {
    pub(super) fn has_unit(&self) -> bool {
        self.end > self.core_end
    }

    pub(super) fn has_lead(&self) -> bool {
        self.core > self.lead
    }

    pub(super) fn is_a_day(&self) -> bool {
        self.kinds & DAY != 0
    }

    pub(super) fn is_a_date(&self) -> bool {
        self.kinds & DATE != 0
    }

    pub(super) fn is_a_time(&self) -> bool {
        self.kinds & TIME != 0
    }

    pub(super) fn is_a_plain_number(&self) -> bool {
        self.kinds & NUMBER != 0
    }

    pub(super) fn is_code(&self) -> bool {
        self.kinds & CODE != 0
    }

    /// One can stand where the other stood.
    pub(super) fn fits(&self, other: &Self) -> bool {
        if self.kinds & other.kinds != 0 {
            return true;
        }
        let dates = DATE | ORDINAL;
        let either = |a: Kinds, b: Kinds| {
            (self.kinds & a != 0 && other.kinds & b != 0)
                || (self.kinds & b != 0 && other.kinds & a != 0)
        };
        (self.kinds & dates != 0 && other.kinds & dates != 0)
            // "The twelfth, no, Friday", "tomorrow, no, March third".
            || either(DAY, dates)
            // "2,400, sorry, 2,600 euros".
            || either(NUMBER, MONEY | PERCENT)
    }
}

pub(super) fn is_preposition(word: &str) -> bool {
    matches!(
        word,
        "at" | "on"
            | "in"
            | "by"
            | "to"
            | "from"
            | "for"
            | "with"
            | "of"
            | "about"
            | "into"
            | "onto"
            | "under"
            | "over"
            | "behind"
            | "near"
            | "until"
            | "till"
            | "before"
            | "after"
            | "around"
            | "between"
            | "through"
            | "during"
            | "since"
            | "without"
            | "above"
            | "below"
            | "beside"
            | "inside"
            | "outside"
            | "across"
            | "along"
            | "past"
            | "against"
    )
}

pub(super) fn is_day(word: &str) -> bool {
    matches!(
        word,
        "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday"
    ) || is_relative_day(word)
}

/// A day that takes no "on".
pub(super) fn is_relative_day(word: &str) -> bool {
    matches!(word, "today" | "tomorrow" | "tonight" | "yesterday")
}

pub(super) fn is_month(word: &str) -> bool {
    matches!(
        word,
        "january"
            | "february"
            | "march"
            | "april"
            | "may"
            | "june"
            | "july"
            | "august"
            | "september"
            | "october"
            | "november"
            | "december"
    )
}

pub(super) fn is_part_of_the_day(word: &str) -> bool {
    matches!(
        word,
        "morning" | "afternoon" | "evening" | "night" | "noon" | "midday"
    )
}

/// A sign of a file name or a path, said out loud.
pub(super) fn is_sign(word: &str) -> bool {
    matches!(word, "dot" | "slash" | "dash" | "hyphen" | "underscore")
}

/// "Login.tsx" and "src/main.rs", as the recognizer may write them. Not "a.m" and "2.5".
fn is_written_code(word: &str) -> bool {
    word.split_once(['.', '/', '_'])
        .is_some_and(|(name, rest)| {
            let letters = |part: &str| part.bytes().filter(u8::is_ascii_alphabetic).count() > 1;
            letters(name) && letters(rest)
        })
}

fn is_ordinal(word: &str) -> bool {
    let digits = word.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0 && matches!(&word[digits..], "st" | "nd" | "rd" | "th"))
        || matches!(
            word,
            "first"
                | "second"
                | "third"
                | "fourth"
                | "fifth"
                | "sixth"
                | "seventh"
                | "eighth"
                | "ninth"
                | "tenth"
                | "eleventh"
                | "twelfth"
                | "thirteenth"
                | "fourteenth"
                | "fifteenth"
                | "sixteenth"
                | "seventeenth"
                | "eighteenth"
                | "nineteenth"
                | "twentieth"
                | "thirtieth"
        )
        || word
            .split_once('-')
            .is_some_and(|(tens, one)| NUMBER_WORDS.contains(&tens) && is_ordinal(one))
}

/// What a written or spoken number may be, or 0 when `word` is none.
fn number_kinds(word: &str) -> Kinds {
    if NUMBER_WORDS.contains(&word)
        || (word.contains('-') && word.split('-').all(|part| NUMBER_WORDS.contains(&part)))
    {
        return NUMBER | TIME;
    }
    let bare = word.trim_start_matches(['$', '€', '£']);
    if !bare.starts_with(|c: char| c.is_ascii_digit()) || is_ordinal(word) {
        return 0;
    }
    if bare.len() < word.len() {
        return MONEY;
    }
    if let Some(number) = word.strip_suffix('%') {
        return if number.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            PERCENT
        } else {
            0
        };
    }
    if ["am", "pm", "a.m", "p.m"]
        .iter()
        .any(|end| word.ends_with(end))
    {
        return TIME;
    }
    // "40k", "16px".
    let digits = word.trim_end_matches(|c: char| c.is_ascii_lowercase());
    if (1..=2).contains(&(word.len() - digits.len()))
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return NUMBER;
    }
    if !word
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b':'))
    {
        return 0;
    }
    if word.contains(':') {
        TIME
    } else {
        NUMBER | TIME
    }
}

pub(super) fn is_number(word: &str) -> bool {
    number_kinds(word) != 0
}

/// What the words right after a number make of it: "pm", "percent", "dollars".
fn unit_kinds(word: &str) -> Kinds {
    match word {
        "am" | "pm" | "a.m" | "p.m" | "o'clock" | "oclock" => TIME,
        "percent" => PERCENT,
        "times" => OFTEN,
        "dollars" | "dollar" | "bucks" | "euros" | "euro" | "pounds" | "cents" | "grand" => MONEY,
        _ => 0,
    }
}

impl Said<'_, '_> {
    /// The thing that starts at `from`, and its preposition when it has one.
    pub(super) fn thing(&self, from: usize) -> Option<Thing> {
        let has_preposition = is_preposition(self.word(from)) && !self.next(from).is_empty();
        let lead = from + usize::from(has_preposition);
        let mut core = lead;
        while matches!(
            self.word(core),
            "the" | "next" | "this" | "last" | "about" | "around" | "only" | "like"
        ) && core < lead + 2
            && !self.next(core).is_empty()
        {
            core += 1;
        }
        // "At a quarter past three".
        core += usize::from(self.word(core) == "a" && self.next(core) == "quarter");
        let (core_end, kinds) = self.core(core)?;
        let word = self.word(core_end);
        let mut thing = Thing {
            from,
            has_preposition,
            lead,
            core,
            core_end,
            end: core_end,
            kinds,
        };
        let goes_on = !self.stops(core_end - 1);
        if goes_on && thing.is_a_day() && is_part_of_the_day(word) {
            thing.end += 1;
        }
        // "3:30 am" is a time with its half of the day, as "3 am" is.
        let units = if kinds & NUMBER != 0 {
            !0
        } else {
            kinds & TIME
        };
        if goes_on && unit_kinds(word) & units != 0 {
            thing.kinds = unit_kinds(word);
            thing.end += 1;
        }
        // "Twice a day": the day is the unit.
        if thing.kinds == OFTEN {
            thing.core_end = thing.end;
            let every = matches!(
                self.next(thing.end - 1),
                "a" | "an" | "per" | "every" | "each"
            );
            if every && !self.next(thing.end).is_empty() {
                thing.end += 2;
            }
        }
        Some(thing)
    }

    fn core(&self, at: usize) -> Option<(usize, Kinds)> {
        let word = self.word(at);
        if self.tokens.get(at)?.protected {
            return None;
        }
        if is_day(word) {
            return Some((at + 1, DAY));
        }
        if matches!(word, "noon" | "midnight" | "midday") {
            return Some((at + 1, TIME));
        }
        if matches!(word, "once" | "twice") {
            return Some((at + 1, OFTEN));
        }
        if is_month(word) {
            let day = self.next(at);
            let dated = is_ordinal(day) || is_number(day);
            let named = !matches!(word, "march" | "may") || self.tokens[at].starts_uppercase();
            let twenty_first =
                dated && !self.stops(at + 1) && is_ordinal(self.word(at + 2)) && is_number(day);
            let end = at + 1 + usize::from(dated) + usize::from(twenty_first);
            return (dated || named).then_some((end, DATE));
        }
        // "Half past two", "quarter to five".
        if matches!(word, "half" | "quarter")
            && matches!(self.next(at), "past" | "to" | "after")
            && is_number(self.next(at + 1))
        {
            return Some((at + 3, TIME));
        }
        if is_ordinal(word) {
            return Some((at + 1, ORDINAL));
        }
        if let Some(end) = self.end_of_code(at) {
            return Some((end, CODE));
        }
        let mut kinds = number_kinds(word);
        if kinds == 0 {
            return None;
        }
        let mut end = at + 1;
        while !self.stops(end - 1) {
            let next = self.word(end);
            let more = number_kinds(next);
            if more != 0 {
                kinds &= more;
                end += 1;
            } else if is_ordinal(next) {
                return Some((end + 1, ORDINAL));
            } else if (next == "and" || next == "point") && is_number(self.next(end)) {
                // "A hundred and five", not "five and six".
                let joins = next == "point"
                    || matches!(self.word(end - 1), "hundred" | "thousand" | "million");
                if !joins {
                    break;
                }
                end += 2;
            } else {
                break;
            }
        }
        // "Seven thirty" stays both a time and a number.
        Some((end, if kinds == 0 { NUMBER } else { kinds }))
    }

    /// Where a file name or a path that starts at `at` ends: "config dot py".
    fn end_of_code(&self, at: usize) -> Option<usize> {
        if is_written_code(self.word(at)) {
            return Some(at + 1);
        }
        // "A red dot on the map" names no file.
        let part = |k: usize| {
            let word = self.word(k);
            !word.is_empty() && !is_sign(word) && !is_function_stutter_word(word)
        };
        let (mut end, mut signed) = (at + 1, false);
        if !part(at) {
            return None;
        }
        while is_sign(self.next(end - 1)) && !self.stops(end) && part(end + 1) {
            signed |= matches!(self.word(end), "dot" | "slash" | "underscore");
            end += 2;
        }
        signed.then_some(end)
    }

    /// Where the last name of a path starts: "routes" in "server slash routes dot ts".
    pub(super) fn last_of_the_path(&self, path: &Thing) -> usize {
        (path.core..path.core_end)
            .rev()
            .find(|&k| self.word(k) == "slash")
            .map_or(path.core, |k| k + 1)
    }

    /// The nearest thing before `end` that `wanted` could take the place of.
    pub(super) fn thing_before(&self, start: usize, end: usize, wanted: &Thing) -> Option<Thing> {
        let fitting: Vec<Thing> = (start..end)
            .rev()
            .filter_map(|at| {
                let thing = self.thing(at).filter(|thing| thing.end <= end)?;
                // The middle of a longer number.
                let before = at.checked_sub(1).filter(|&b| b >= start && !self.stops(b));
                let inside = !thing.has_preposition
                    && !thing.has_lead()
                    && before.is_some_and(|b| {
                        is_number(self.word(b))
                            || is_sign(self.word(b))
                            // "Ten" in "four hundred and ten", "one" in "two point one".
                            || (start.max(at.saturating_sub(8))..b).any(|k| {
                                is_number(self.word(k))
                                    && self.core(k).is_some_and(|(end, _)| end > at)
                            })
                            || (thing.kinds & (ORDINAL | NUMBER) != 0 && self.is_a_month(b))
                    });
                // "Past two" and "two" are the end of "half past two".
                let past = [1, 2].iter().any(|&back| {
                    at.checked_sub(back)
                        .filter(|&b| b >= start)
                        .is_some_and(|b| {
                            matches!(self.word(b), "half" | "quarter")
                                && self.core(b).is_some_and(|(end, _)| end == thing.end)
                        })
                });
                (!inside && !past).then_some(thing)
            })
            .filter(|thing| thing.fits(wanted))
            .collect();
        // "Five people at eight, no, six people": the one that counts the same. Not across a pause,
        // and not where a number stands right before: "5 seconds in dev, 10, no, 15 seconds".
        let noun = self.next(wanted.end - 1);
        let first = fitting.first()?;
        let right_before = first.end == end
            && (wanted.has_preposition || !self.with_its_opening(start, *first).has_preposition);
        let counts_it = |thing: &Thing| {
            !noun.is_empty()
                // "Two of the small ones": what is counted comes after the "of".
                && (!is_preposition(noun) || noun == "of")
                && self.next(thing.end - 1) == noun
                && (thing.end..end - 1).all(|k| !self.stops(k))
        };
        // "Three of the lamps and five of the chairs, no, four of the lamps": the lamps.
        let in_common = |thing: &Thing| {
            (0..end - thing.end)
                .take_while(|n| {
                    let word = self.word(wanted.end + n);
                    !word.is_empty() && self.word(thing.end + n) == word
                })
                .count()
        };
        // "From ten seconds to thirty, no, twenty seconds": the last number is the one that ends
        // the range, and its unit was said with the first.
        let ends_a_range = first.end == end
            && !first.has_unit()
            && first.is_a_plain_number()
            && !wanted.has_preposition
            && first.core > start + 1
            && self.word(first.core - 1) == "to"
            && fitting.iter().any(|thing| {
                let to = first.core - 1;
                let same_noun = thing.end + 1 == to && self.word(thing.end) == noun;
                thing.core > 0
                    && self.word(thing.core - 1) == "from"
                    && (thing.has_unit() && wanted.has_unit() && thing.end == to || same_noun)
                    && !self.stops(thing.end - 1)
                    && !self.stops(to - 1)
            });
        if ends_a_range {
            return Some(Thing {
                from: first.core,
                has_preposition: false,
                lead: first.core,
                ..*first
            });
        }
        let nearest = fitting
            .iter()
            .rev()
            .filter(|thing| !right_before && counts_it(thing))
            .max_by_key(|thing| in_common(thing))
            .unwrap_or(first);
        Some(self.with_its_opening(start, *nearest))
    }

    fn is_a_month(&self, at: usize) -> bool {
        is_month(self.word(at)) && self.core(at).is_some()
    }

    /// "Monday" is found before "next" and "on" are.
    pub(super) fn with_its_opening(&self, start: usize, thing: Thing) -> Thing {
        (start.max(thing.core.saturating_sub(3))..thing.core)
            .filter_map(|at| self.thing(at))
            .find(|whole| whole.core == thing.core)
            .unwrap_or(thing)
    }

    /// A name starts at `at`: where it ends.
    pub(super) fn name(&self, at: usize) -> Option<usize> {
        // "The Long Road" opens with a word that is part of the name.
        let title = matches!(self.word(at), "the" | "a" | "an") && !self.next(at).is_empty();
        let is_part = |k: usize| {
            let Some(tok) = self.tokens.get(k).filter(|tok| !tok.protected) else {
                return false;
            };
            let word = self.word(k);
            tok.starts_uppercase()
                && word != "i"
                && !word.contains("i'")
                && (!(is_function_stutter_word(word) || matches!(word, "so" | "oh"))
                    || (title && k == at))
                && !is_day(word)
                && !is_month(word)
        };
        if !is_part(at) || (self.starts_a_sentence(at) && self.is_ordinary(at)) {
            return None;
        }
        let mut end = at + 1;
        while !self.stops(end - 1) {
            if is_part(end) {
                end += 1;
            } else if matches!(self.word(end), "of" | "the" | "and" | "de" | "van")
                && self.word(at) == "the"
                && is_part(end + 1)
            {
                end += 2;
            } else {
                break;
            }
        }
        Some(end)
    }

    /// Where the name that ends at `end` starts.
    pub(super) fn name_before(&self, start: usize, end: usize) -> Option<usize> {
        (start..end)
            .filter(|&at| end - at <= 6)
            .find(|&at| self.name(at) == Some(end))
    }
}
