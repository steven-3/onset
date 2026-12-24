//! What a speaker said and took back: "on Monday, no, Tuesday", "I'll call him, no wait, I'll
//! write to him", "buy a hose, scratch that". Only the right version stays.
//!
//! A few words announce it (`cues.rs`), and they are ordinary words too, so nothing goes on
//! their account alone. What goes is found by its shape: the nearest thing of the same kind
//! (`things.rs`), a phrase that opens with the same word, a clause that starts alike. A sentence
//! that would not read on without it stays as it was said, and so does every cue nothing fits.

mod cues;
mod things;

use super::commas::is_auxiliary;
use super::like::{is_ing_form, is_ly_adverb, is_plain_verb, is_quality};
use super::marks::lower;
use super::restarts::is_known_word;
use super::{
    AMBIGUOUS_VERBS, IMPERATIVE_STARTERS, SUBJECTS, Token, compact, is_function_stutter_word,
    is_hesitation_word, is_negated, is_subject_contraction, looks_english_for_fillers,
    opens_with_a_verb, remove_hesitations, render_tokens, subject_root, tokenize,
};
use crate::accept::word_stem;
use crate::common_words::is_common_english_word;
use cues::{Cue, Erases, Force};
use std::borrow::Cow;
use std::ops::Range;
use things::{Thing, is_day, is_month, is_number, is_preposition, is_relative_day};

/// The longest phrase that is taken back, in words.
const PHRASE: usize = 8;
/// How far before the cue the thing it corrects may stand.
const REACH: usize = 12;

/// `text` without what the speaker took back, and as it was when nothing was.
pub fn without_what_was_taken_back(text: &str) -> Cow<'_, str> {
    let (mut tokens, arena) = tokenize(text);
    if !may_take_back(&tokens, &arena) || !looks_english_for_fillers(&tokens, &arena) {
        return Cow::Borrowed(text);
    }
    if tokens
        .iter()
        .any(|tok| is_hesitation_word(tok.lower_str(&arena)))
    {
        remove_hesitations(&mut tokens, &arena);
        compact(&mut tokens);
    }
    if take_back(&mut tokens, &arena) {
        Cow::Owned(render_tokens(&tokens))
    } else {
        Cow::Borrowed(text)
    }
}

fn may_take_back(tokens: &[Token<'_>], arena: &str) -> bool {
    tokens
        .iter()
        .any(|tok| cues::may_open(tok.lower_str(arena)))
}

/// Runs on compacted tokens and leaves them compacted. Says whether it changed them.
pub(super) fn take_back(tokens: &mut Vec<Token<'_>>, arena: &str) -> bool {
    if !may_take_back(tokens, arena) {
        return false;
    }
    let mut changed = false;
    let mut at = 1;
    while at < tokens.len() {
        let said = Said { tokens, arena };
        let Some(cue) = said.cue(at) else {
            at += 1;
            continue;
        };
        match said.correction(&cue) {
            Some(fix) => {
                // "No, Tuesday, no wait, Wednesday": the next one may correct this one.
                at = fix.old.start + 1;
                apply(tokens, &fix, arena);
                changed = true;
            }
            None => at = cue.end,
        }
    }
    changed
}

/// The words of a dictation, one token each.
pub(super) struct Said<'t, 'a> {
    tokens: &'t [Token<'a>],
    arena: &'t str,
}

/// `old` goes, `new` stands in its place, and what the speaker said between `old` and the cue
/// comes after it.
#[derive(Debug)]
struct Fix {
    old: Range<usize>,
    /// Empty when all of it goes.
    between: Range<usize>,
    new: Range<usize>,
    /// The token of an "it" and the words it stood for, which would go with `old`.
    it: Option<(usize, Range<usize>)>,
}

fn apply(tokens: &mut Vec<Token<'_>>, fix: &Fix, arena: &str) {
    let first = fix.old.start;
    let opens = {
        let said = Said { tokens, arena };
        said.starts_a_sentence(first)
    };
    let capital = opens && (tokens[first].starts_uppercase() || tokens[first].transfer_cap);
    let gap = tokens[first].gap_before;
    let new_opened = Said { tokens, arena }.starts_a_sentence(fix.new.start);

    let mut new: Vec<Token<'_>> = tokens[fix.new.clone()].to_vec();
    let mut between: Vec<Token<'_>> = tokens[fix.between.clone()].to_vec();
    if let (Some(end), Some(last)) = (new.last_mut(), between.last_mut()) {
        // "On Thursday at three, no, Friday." ends after "three" now.
        (last.trailing, last.extra_terminal) = (end.trailing, end.extra_terminal);
        let before = &tokens[fix.between.start - 1];
        (end.trailing, end.extra_terminal) = (before.trailing, before.extra_terminal);
    }
    if let Some((it, name)) = &fix.it {
        let mut name: Vec<Token<'_>> = tokens[name.clone()].to_vec();
        let at = it - fix.new.start;
        let last = name.len() - 1;
        (name[last].trailing, name[last].extra_terminal) =
            (new[at].trailing, new[at].extra_terminal);
        new.splice(at..=at, name);
    }
    // "Can we meet on Monday? Sorry, Tuesday." still asks.
    let asked = !opens
        && tokens[first..fix.new.start]
            .iter()
            .find(|tok| tok.ends_sentence())
            .is_some_and(|tok| tok.terminal_punct() == Some('?'));
    if asked
        && let Some(last) = between.last_mut().or(new.last_mut())
        && last.trailing == "."
    {
        last.trailing = "?";
    }

    if new_opened && !opens && !new.is_empty() {
        let word = new[0].lower_str(arena).to_owned();
        if !is_day(&word) && !is_month(&word) {
            lower(&mut new, 0, arena, false);
        }
    }
    let nothing_new = new.is_empty();
    let mut out: Vec<Token<'_>> = tokens[..first].to_vec();
    out.append(&mut new);
    out.append(&mut between);
    let rest = out.len();
    out.extend_from_slice(&tokens[fix.new.end..]);
    if nothing_new {
        // The sentence before the cue ends where the last word left stands.
        if let Some(end) = tokens[..fix.new.end].last().and_then(Token::terminal_punct)
            && let Some(last) = first.checked_sub(1).map(|at| &mut out[at])
            && !last.ends_sentence()
        {
            last.strip_trailing_comma();
            last.extra_terminal = Some(end);
        }
    }
    if first < out.len() && (rest > first || !nothing_new || opens) {
        out[first].transfer_cap |= capital;
        out[first].lower_first &= !capital;
        out[first].gap_before = gap;
    }
    *tokens = out;
}

impl<'t> Said<'t, '_> {
    fn word(&self, at: usize) -> &'t str {
        self.tokens
            .get(at)
            .map_or("", |tok| tok.lower_str(self.arena))
    }

    /// A sentence ends after `at`. "Mr." ends none, and "8 a.m. ferry" goes on.
    fn ends(&self, at: usize) -> bool {
        let Some(tok) = self.tokens.get(at) else {
            return true;
        };
        let short = tok.trailing == "."
            && match self.word(at) {
                "mr" | "mrs" | "ms" | "dr" | "st" => true,
                "a.m" | "p.m" => self
                    .tokens
                    .get(at + 1)
                    .is_some_and(|next| next.word.starts_with(char::is_lowercase)),
                _ => false,
            };
        tok.ends_sentence() && !short
    }

    /// The speaker stopped after `at`: a comma, a dash, or the end of a sentence.
    fn stops(&self, at: usize) -> bool {
        let Some(tok) = self.tokens.get(at) else {
            return true;
        };
        self.ends(at)
            || tok.pauses()
            || tok.trailing.contains([',', ';', ':', '—', '–', '…'])
            || self
                .tokens
                .get(at + 1)
                .is_none_or(|next| next.has_newline_before())
    }

    /// A word follows `at` in the same sentence.
    fn goes_on(&self, at: usize) -> bool {
        !self.ends(at)
            && self
                .tokens
                .get(at + 1)
                .is_some_and(|next| !next.has_newline_before())
    }

    /// The word after `at` when no mark stands between them.
    fn next(&self, at: usize) -> &'t str {
        if self.stops(at) {
            ""
        } else {
            self.word(at + 1)
        }
    }

    fn starts_a_sentence(&self, at: usize) -> bool {
        at == 0 || self.ends(at - 1) || self.tokens.get(at).is_none_or(Token::has_newline_before)
    }

    /// The first word of the sentence `at` stands in.
    fn sentence(&self, at: usize) -> usize {
        (0..=at)
            .rev()
            .find(|&k| self.starts_a_sentence(k))
            .unwrap_or(0)
    }

    /// Where the words from `at` on stop: after the word that pauses.
    fn stretch(&self, at: usize) -> usize {
        (at..self.tokens.len())
            .find(|&k| self.stops(k))
            .map_or(self.tokens.len(), |k| k + 1)
    }

    fn is_ordinary(&self, at: usize) -> bool {
        let word = self.word(at);
        is_common_english_word(word) || is_known_word(word) || is_function_stutter_word(word)
    }

    /// A noun, an adjective or a verb: no word that only joins others.
    fn is_content(&self, at: usize) -> bool {
        let word = self.word(at);
        !word.is_empty()
            && !is_function_stutter_word(word)
            && !is_preposition(word)
            && !is_auxiliary(word)
            && !is_negated(word)
            && !joins(word)
            && !points(word)
            && !is_number(word)
            && !is_subject_contraction(word)
            && !matches!(
                word,
                "yes"
                    | "yeah"
                    | "maybe"
                    | "please"
                    | "really"
                    | "seriously"
                    | "thanks"
                    | "okay"
                    | "very"
                    | "too"
                    | "so"
                    | "just"
                    | "also"
                    | "even"
                    | "still"
                    | "not"
                    | "never"
                    | "nothing"
                    | "again"
                    | "there"
                    | "here"
                    | "now"
                    | "then"
                    | "what"
                    | "who"
                    | "why"
                    | "how"
                    | "where"
                    | "which"
                    | "than"
                    | "anything"
                    | "something"
                    | "everything"
                    | "someone"
                    | "anyone"
                    | "everyone"
                    | "oh"
                    | "ah"
                    | "hey"
                    | "well"
                    | "else"
            )
    }

    /// Words that say a thing by itself: a subject with its verb, an order, a question.
    fn opens_a_new_clause(&self, at: usize) -> bool {
        let at = at
            + usize::from(matches!(
                self.word(at),
                "only" | "also" | "just" | "maybe" | "then" | "instead" | "first"
            ));
        let (word, next) = (self.word(at), self.next(at));
        subject_root(word).is_some_and(|_| !next.is_empty())
            || SUBJECTS.contains(&word)
            || matches!(
                word,
                "let's"
                    | "let"
                    | "please"
                    | "just"
                    | "there's"
                    | "that's"
                    | "here's"
                    | "if"
                    | "when"
            )
            || opens_with_a_verb(word, Some(next))
            || (is_plain_verb(word) && !next.is_empty())
            || (is_auxiliary(word) && subject_root(next).is_some())
            || self.says_what_it_does(at)
    }

    /// A verb of its own stands in the words from `at` to the next stop.
    fn says_what_it_does(&self, at: usize) -> bool {
        (at + 1..self.stretch(at)).any(|k| is_auxiliary(self.word(k)) || self.tells(k))
    }

    /// What `cue` takes back, and what it puts there.
    fn correction(&self, cue: &Cue) -> Option<Fix> {
        let last = cue.start - 1;
        let crosses = self.ends(last);
        let start = self.sentence(last).max(cue.start.saturating_sub(3 * REACH));
        let whole = self.sentence(last);
        let asked = crosses && self.tokens[last].terminal_punct() == Some('?');
        // "Is it on Monday? No, Tuesday." answers.
        if asked && cue.only_no {
            return None;
        }
        if (whole..cue.start).any(|k| self.tokens[k].protected) {
            return None;
        }
        // "I don't mean the red one, I mean the blue one".
        if cue.only_i_mean && (whole..cue.start).any(|k| matches!(self.word(k), "mean" | "meant")) {
            return None;
        }
        let new = cue.end;
        let more = new < self.tokens.len() && !self.tokens[new].has_newline_before();
        let place = Place {
            cue,
            start,
            crosses,
        };
        // Nobody stopped around it: "at six no seven", but "it makes no difference".
        let run_on = !cue.paused_before || (cue.only_no && !cue.paused_after);
        if run_on {
            if !more || self.tokens[new].protected || (crosses && cue.only_no) {
                return None;
            }
            return self
                .same_kind(&place, new)
                .or_else(|| self.same_opening(&place, new))
                .or_else(|| self.same_clause(&place, new).filter(|_| !cue.only_no))
                .or_else(|| self.same_name(&place, new).filter(|_| !cue.only_no));
        }
        if more && !self.tokens[new].protected {
            let framed = self
                .after_its_frame(new)
                .filter(|_| cue.force == Force::Strong || !crosses);
            let fix = self
                .named_again(&place, new)
                .or_else(|| self.same_clause(&place, new))
                .or_else(|| self.same_kind(&place, new))
                .or_else(|| self.same_opening(&place, new))
                .or_else(|| {
                    let framed = framed?;
                    self.same_kind(&place, framed)
                        .or_else(|| self.same_opening(&place, framed))
                        .or_else(|| self.same_name(&place, framed))
                })
                .or_else(|| self.same_name(&place, new))
                .or_else(|| self.same_ending(&place, new))
                .or_else(|| self.one_word(&place, new));
            if fix.is_some() {
                return fix;
            }
        }
        self.erased(cue, whole, more)
    }

    /// "It's Tuesday", "make it ten": the words before the new version that only point at it.
    fn after_its_frame(&self, at: usize) -> Option<usize> {
        let frame = match (self.word(at), self.word(at + 1)) {
            ("it's" | "that's" | "its", _) => 1,
            ("it" | "that", "is" | "was") => 2,
            ("make" | "do" | "say", "it" | "that") => 2,
            ("they're" | "i'm" | "we're", _) => return None,
            _ => return None,
        };
        let within = (at..at + frame).all(|k| !self.stops(k));
        within.then_some(at + frame)
    }

    /// The words from `at` on, once they stand where the old ones stood, read on: they are not
    /// the subject of a clause of their own.
    fn reads_on(&self, end: usize, opens: bool) -> bool {
        if self.stops(end - 1) {
            return true;
        }
        let word = self.word(end);
        let verb = is_auxiliary(word) || tells(word);
        if verb {
            return opens;
        }
        subject_root(word).is_none() && !points(word) && !matches!(word, "said" | "yes" | "no")
    }

    /// "No, not Oleg, Olga."
    fn named_again(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        if self.word(at) != "not" || !self.goes_on(at) {
            return None;
        }
        let end = self.stretch(at + 1);
        let len = end - at - 1;
        if len > 4 || !self.goes_on(end - 1) {
            return None;
        }
        let from = (place.start..=place.cue.start.checked_sub(len)?)
            .rev()
            .find(|&k| (0..len).all(|n| self.word(k + n) == self.word(at + 1 + n)))?;
        let stop = self.stretch(end).min(end + 6);
        if self.says_what_it_does(end) || self.word(end) == "but" {
            return None;
        }
        Some(Fix {
            old: from..from + len,
            between: from + len..place.cue.start,
            new: end..stop,
            it: None,
        })
    }

    /// A time for a time, a day for a day, an amount for an amount.
    fn same_kind(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let cue = place.cue;
        let new = self.thing(at)?;
        if let Some(until) = self.range_from(&new) {
            // "January to March, no, January to April".
            let old = (place.start..cue.start)
                .rev()
                .filter_map(|k| self.thing(k).filter(|thing| thing.fits(&new)))
                .find(|thing| self.range_from(thing) == Some(cue.start))?;
            let old = self.with_its_opening(place.start, old);
            let from = if new.has_preposition {
                old.from
            } else {
                old.lead
            };
            return Some(Fix {
                old: from..cue.start,
                between: cue.start..cue.start,
                new: at..until,
                it: None,
            });
        }
        let old = self
            .thing_before(
                place.start.max(cue.start.saturating_sub(REACH)),
                cue.start,
                &new,
            )
            .or_else(|| self.one_of_them(place, &new))?;
        let tight = !cue.paused_before || !cue.paused_after;
        if cue.wants_a_number && !new.is_a_plain_number() && old.kinds != new.kinds {
            return None;
        }
        if self.says_the_same(old.core..old.core_end, new.core..new.core_end)
            && old.has_unit() == new.has_unit()
            && self.word(old.end) == self.word(new.end)
        {
            return None;
        }
        // What the number counts.
        let counts = |thing: &Thing| {
            !thing.has_unit()
                && thing.is_a_plain_number()
                && !self.stops(thing.end - 1)
                && self.is_content(thing.end)
                && !self.tells(thing.end)
        };
        let new_noun = counts(&new);
        let new_end = new.end + usize::from(new_noun);
        let opens = old.from == place.start || self.stops(old.from - 1);
        let mut from = match (new.has_preposition, old.has_preposition) {
            (true, _) => old.from,
            (false, true)
                if is_relative_day(self.word(new.core)) && self.word(old.from) == "on" =>
            {
                old.from
            }
            _ if new.has_lead() || (new.is_a_date() && old.has_lead()) => old.lead,
            _ => old.core,
        };
        // "March 3rd, no, the 13th".
        let mut new_from = at;
        if old.is_a_date() && !new.is_a_date() && !new.is_a_day() && old.core_end > old.core + 1 {
            (from, new_from) = (old.core + 1, new.core);
        }
        let before = from.checked_sub(1).filter(|_| from > place.start);
        if before.is_some_and(|b| matches!(self.word(b), "not" | "never" | "no")) {
            return None;
        }
        // "Three or four days": both go. "Monday and Tuesday": which one is not said.
        if let Some(b) = before.filter(|&b| !self.stops(b) && !self.stops(b - usize::from(b > 0))) {
            let paired = b > place.start
                && self
                    .thing_before(place.start, b, &old)
                    .is_some_and(|other| other.end == b);
            match self.word(b) {
                "or" if paired => from = self.thing_before(place.start, b, &old)?.from,
                "and" if paired => return None,
                _ => {}
            }
        }
        if !self.reads_on(new_end, opens) || self.lists_another(new_end, &new) {
            return None;
        }
        // "At three, no, four people came."
        if new_noun
            && old.has_preposition
            && matches!(self.word(old.from), "at" | "by" | "until" | "till")
            && old.end == cue.start
        {
            return None;
        }
        // "It was five, actually six people came".
        if cue.force == Force::Low && !self.stops(new_end - 1) {
            return None;
        }

        let mut between = old.end..cue.start;
        // "Two hours, no, three": the unit stays. "Two eggs, no, three eggs": it is there twice.
        if old.has_unit() && !new.has_unit() && !new_noun {
            between = old.core_end..cue.start;
        }
        let mut tail = between.clone();
        let old_noun = counts(&old) && old.end < cue.start;
        if new_noun || (new.has_unit() && old_noun) {
            if old_noun {
                let same = word_stem(self.word(old.end)) == word_stem(self.word(new.end));
                let rest = old.end + 1..cue.start;
                let again = !self.stops(new_end - 1) && self.word(rest.start) == self.word(new_end);
                if rest.is_empty() || again {
                    tail = cue.start..cue.start;
                } else if same && self.stops(new_end - 1) {
                    // "Two bags of rice, no, three bags."
                    return self.is_a_tail(rest.clone()).then_some(Fix {
                        old: from..old.end + 1,
                        between: rest,
                        new: new_from..new_end,
                        it: None,
                    });
                } else {
                    return None;
                }
            } else {
                tail = cue.start..cue.start;
                if !between.is_empty() {
                    return None;
                }
            }
        } else if !tail.is_empty() {
            let one = |thing: &Thing| matches!(self.word(thing.core), "one" | "a" | "an" | "1");
            let counted = old.is_a_plain_number() && !is_preposition(self.word(tail.start));
            if counted && one(&old) != one(&new) {
                return None;
            }
            let same = !self.stops(new_end - 1) && self.word(new_end) == self.word(tail.start);
            let part_of_the_day = things::is_part_of_the_day(self.word(tail.start));
            if same || (part_of_the_day && new.has_unit()) {
                tail = cue.start..cue.start;
            } else if (part_of_the_day && self.word(new.core) == "tonight")
                || !self.is_a_tail(tail.clone())
                || !(self.stops(new_end - 1) || counted || part_of_the_day)
            {
                return None;
            }
        }
        // Without a pause only the thing right before the cue is meant.
        if !cue.paused_before && !tail.is_empty() {
            return None;
        }
        // A weak word between two sentences: "We are three. Wait, five have come".
        if place.crosses
            && cue.force < Force::Strong
            && !self.stops(new_end - 1)
            && !tail.is_empty()
        {
            return None;
        }
        if tight && cue.force == Force::Low && !cue.paused_before {
            return None;
        }
        Some(Fix {
            old: from..if tail.is_empty() {
                cue.start
            } else {
                tail.start
            },
            between: tail,
            new: new_from..new_end,
            it: None,
        })
    }

    /// "January to April", "nine to five": where the second one ends.
    fn range_from(&self, thing: &Thing) -> Option<usize> {
        let to = matches!(
            self.next(thing.end - 1),
            "to" | "until" | "till" | "through"
        );
        let last = self
            .thing(thing.end + 1)
            .filter(|last| to && !last.has_preposition)?;
        let clock = matches!(self.word(thing.core), "quarter" | "half");
        (last.fits(thing) && !clock).then_some(last.end)
    }

    /// "A brush, no, two brushes": "a" counts too.
    fn one_of_them(&self, place: &Place<'_>, new: &Thing) -> Option<Thing> {
        let noun = self.word(new.end);
        let at = place
            .cue
            .start
            .checked_sub(2)
            .filter(|&at| at >= place.start)?;
        let counts = matches!(self.word(at), "a" | "an")
            && new.is_a_plain_number()
            && !self.stops(new.end - 1)
            && word_stem(noun) == word_stem(self.word(at + 1));
        counts.then_some(Thing {
            from: at,
            has_preposition: false,
            lead: at,
            core: at,
            core_end: at + 1,
            end: at + 1,
            kinds: new.kinds,
        })
    }

    fn says_the_same(&self, one: Range<usize>, other: Range<usize>) -> bool {
        one.len() == other.len() && one.zip(other).all(|(a, b)| self.word(a) == self.word(b))
    }

    /// Words that may stay after the new version: "at three", "after lunch", "to the dinner".
    fn is_a_tail(&self, words: Range<usize>) -> bool {
        words.len() <= 5
            && (words.start..words.end - 1).all(|k| !self.stops(k))
            && words.clone().all(|k| {
                let word = self.word(k);
                !is_auxiliary(word)
                    && !tells(word)
                    && !joins(word)
                    && subject_root(word).is_none()
                    && !is_negated(word)
            })
    }

    /// "Anna, no, Bob and Carla": two that may both be new, or one new and one more.
    fn lists_another(&self, end: usize, new: &Thing) -> bool {
        !self.stops(end - 1)
            && matches!(self.word(end), "and" | "or")
            && self.thing(end + 1).is_some_and(|more| more.fits(new))
    }

    /// A phrase that opens with the same word: "in the kitchen, no, in the hallway", "the red
    /// cable, no, the blue cable", "milk and butter, no, milk and cheese".
    fn same_opening(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let cue = place.cue;
        if cue.force == Force::Low || cue.wants_a_number {
            return None;
        }
        let first = self.word(at);
        let names = opens_a_name(first);
        let leads = is_preposition(first);
        let thing = cue.force == Force::Strong && cue.paused_before && cue.paused_after;
        if !(names || leads || (thing && self.is_content(at))) {
            return None;
        }
        // The new phrase, up to a stop or to a word that joins.
        let stretch = self.stretch(at);
        let end = (at + 1..stretch)
            .find(|&k| joins(self.word(k)))
            .unwrap_or(stretch);
        let end = if names || leads { end } else { stretch };
        if end == at + 1 || (at..end).any(|k| self.has_a_verb(k)) || end - at > PHRASE + 2 {
            return None;
        }
        if end < stretch
            && !matches!(
                self.word(end),
                "and" | "but" | "so" | "because" | "then" | "or"
            )
        {
            return None;
        }
        // "Bob and Carla", "the red one and the blue one".
        let near = (place.start.max(cue.start.saturating_sub(PHRASE))..cue.start)
            .rev()
            .take_while(|&k| k + 1 == cue.start || !self.stops(k));
        let near: Vec<usize> = near.collect();
        let same = near.iter().copied().find(|&k| self.word(k) == first);
        // "I'm nervous about the trip. I mean, my first flight": it explains.
        let explains = place.crosses && cue.only_i_mean && cue.paused_after;
        let run_on = !cue.paused_before || !cue.paused_after;
        let loose = names && !run_on && !explains;
        let from = same.or_else(|| {
            loose.then(|| near.iter().copied().find(|&k| opens_a_name(self.word(k))))?
        })?;
        if explains && !self.ends(end - 1) {
            return None;
        }
        if from + 1 == cue.start || (from..cue.start).any(|k| self.has_a_verb(k)) {
            return None;
        }
        if self.says_the_same(from..cue.start, at..end) || cue.start - from > end - at + 3 {
            return None;
        }
        let before = from.checked_sub(1).filter(|_| from > place.start);
        if before.is_some_and(|b| matches!(self.word(b), "not" | "never" | "no")) {
            return None;
        }
        // "It's a good plan, I mean, a really good plan".
        if cue.only_i_mean && self.holds(at..end, from..cue.start) {
            return None;
        }
        // Another preposition inside the old phrase says more than the new one takes back.
        let more = |words: Range<usize>| words.filter(|&k| is_preposition(self.word(k))).count();
        if more(from + 1..cue.start) > more(at + 1..end) + usize::from(self.stops(end - 1)) {
            return None;
        }
        Some(Fix {
            old: from..cue.start,
            between: cue.start..cue.start,
            new: at..end,
            it: None,
        })
    }

    /// The word at `at` is a verb with its subject. "The left shelf" holds none.
    fn tells(&self, at: usize) -> bool {
        tells(self.word(at)) && !(at > 0 && points(self.word(at - 1)))
    }

    /// The word at `at` makes a clause of the words around it.
    fn has_a_verb(&self, at: usize) -> bool {
        let word = self.word(at);
        is_auxiliary(word)
            || self.tells(at)
            || is_subject_contraction(word)
            || matches!(
                word,
                "i" | "we" | "he" | "she" | "they" | "that's" | "let's"
            )
    }

    /// Every word of `few` that says something is one of `many`.
    fn holds(&self, many: Range<usize>, few: Range<usize>) -> bool {
        few.filter(|&k| self.is_content(k) || is_number(self.word(k)))
            .all(|k| {
                many.clone()
                    .any(|m| word_stem(self.word(m)) == word_stem(self.word(k)))
            })
    }

    /// A clause that starts as an earlier one did: "I'll call him tonight, no, I'll call him
    /// tomorrow", "close the window, sorry, close the door".
    fn same_clause(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let cue = place.cue;
        if cue.wants_a_number {
            return None;
        }
        let end = self.stretch(at);
        let first = self.word(at);
        let order = self.is_an_order(at);
        let who = subject_root(first).is_some() || first == "let's";
        let from = (place.start..cue.start)
            .rev()
            .filter(|&k| self.word(k) == first)
            .find(|&k| {
                let before = k.checked_sub(1).filter(|_| k > place.start);
                before.is_none_or(|b| {
                    self.stops(b)
                        || joins(self.word(b))
                        || (who && matches!(self.word(b), "that" | "if" | "when"))
                })
            })?;
        let alike = (0..cue.start - from)
            .take_while(|&n| self.word(from + n) == self.word(at + n) && at + n < end)
            .count();
        let (old, new) = (cue.start - from, end - at);
        if new <= alike && old > new {
            return None;
        }
        let spoken = alike + usize::from(is_subject_contraction(first) || first == "let's");
        let next = (self.word(from + alike), self.word(at + alike));
        let same_shape = next.0 == next.1
            || (is_preposition(next.0) && is_preposition(next.1))
            || (opens_a_name(next.0) && opens_a_name(next.1))
            || self
                .thing(from + alike)
                .zip(self.thing(at + alike))
                .is_some_and(|(a, b)| a.fits(&b))
            || word_stem(self.word(cue.start - 1)) == word_stem(self.word(end - 1))
            || are_opposites_or_colors(self.word(cue.start - 1), self.word(end - 1))
            || (self.name(from + alike).is_some() && self.name(at + alike).is_some());
        let enough = match cue.force {
            Force::Strong if order => true,
            Force::Strong => spoken >= 2 && (same_shape || spoken >= 3 || old.abs_diff(new) <= 1),
            Force::Medium if place.crosses => return None,
            Force::Medium if order => same_shape || alike >= 2,
            Force::Medium => alike >= 3 || (alike >= 2 && same_shape),
            Force::Low => order && cue.paused_after && !place.crosses && (same_shape || alike >= 2),
        };
        if !enough || old > 3 * REACH / 2 {
            return None;
        }
        let denies = |words: Range<usize>| words.clone().any(|k| is_negated(self.word(k)));
        if denies(from..cue.start) && !denies(at..end) {
            return None;
        }
        if (cue.only_i_mean || cue.force == Force::Low) && self.holds(at..end, from..cue.start) {
            return None;
        }
        let it = match self.it_stands_for(at, from, cue.start) {
            It::Nothing => None,
            It::Is(it, name) => Some((it, name)),
            It::Unknown if cue.erases > Erases::Nothing => None,
            It::Unknown => return None,
        };
        // "Ask Ben about the keys, no, ask Eva": what Ben was asked about is still meant.
        let swapped = |k: usize| {
            self.thing(k)
                .map(|thing| thing.end)
                .or_else(|| self.name(k))
        };
        let tail = match (swapped(from + alike), swapped(at + alike)) {
            (Some(old), Some(new)) if new == end && old < cue.start => old..cue.start,
            _ => cue.start..cue.start,
        };
        let kept = !tail.is_empty() && self.is_a_tail(tail.clone());
        let tail = if kept { tail } else { cue.start..cue.start };
        Some(Fix {
            old: from..tail.start,
            between: tail,
            new: at..end,
            it,
        })
    }

    /// A sentence that opens with its verb.
    fn is_an_order(&self, at: usize) -> bool {
        let word = self.word(at);
        subject_root(word).is_none()
            && self.is_content(at)
            && !is_ly_adverb(word)
            && !self.next(at).is_empty()
            && (is_plain_verb(word)
                || IMPERATIVE_STARTERS.contains(&word)
                || AMBIGUOUS_VERBS.contains(&word)
                || points(self.next(at))
                || matches!(self.next(at), "it" | "them" | "me" | "us"))
    }

    /// "Paint the fence white, no, paint it green": what the "it" after the first verb of the new
    /// version stood for goes with the old one.
    fn it_stands_for(&self, at: usize, from: usize, to: usize) -> It {
        let end = self.stretch(at);
        let Some(it) = (at + 1..end.min(at + 7)).find(|&k| {
            matches!(self.word(k), "it" | "them")
                && self.is_content(k - 1)
                && !matches!(self.word(k - 1), "that")
        }) else {
            return It::Nothing;
        };
        // An "it" in what goes needs no name: someone gave one before.
        let named = |k: usize| opens_a_name(self.word(k)) && !matches!(self.word(k), "a" | "an");
        let Some(name) =
            (from + 1..to).find(|&k| named(k) && self.is_content(k - 1) && !self.stops(k - 1))
        else {
            return if (from..to).any(|k| self.word(k) == self.word(it)) {
                It::Nothing
            } else {
                It::Unknown
            };
        };
        let same_verb = word_stem(self.word(name - 1)) == word_stem(self.word(it - 1));
        let follows = self.next(it);
        let ends_with_a_quality = same_verb
            && !follows.is_empty()
            && !is_preposition(follows)
            && !is_particle(follows)
            && self.thing(it + 1).is_none();
        let mut stop = (name + 1..to)
            .find(|&k| {
                let word = self.word(k);
                self.stops(k - 1)
                    || is_preposition(word)
                    || is_particle(word)
                    || joins(word)
                    || is_auxiliary(word)
                    || self.thing(k).is_some()
            })
            .unwrap_or(to);
        if ends_with_a_quality && stop == to {
            stop -= 1;
        }
        let words = name + 1..stop;
        let last = self.word(stop - 1);
        let many = last.ends_with('s') && !last.ends_with("ss");
        let fits = (1..=3).contains(&words.len())
            && words.clone().all(|k| self.is_content(k))
            && many == (self.word(it) == "them");
        if fits {
            It::Is(it, name..stop)
        } else {
            It::Unknown
        }
    }

    /// A name for a name.
    fn same_name(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let cue = place.cue;
        if cue.force == Force::Low || (place.crosses && cue.force < Force::Strong) {
            return None;
        }
        let last = cue.start - 1;
        let (end, from) = match self.name(at) {
            Some(end) => (end, self.name_before(place.start, cue.start)?),
            None => {
                self.unmarked_name(cue, last)?;
                (self.unmarked_name(cue, at)?, last)
            }
        };
        if from <= place.start {
            return None;
        }
        if self.says_the_same(from..cue.start, at..end) {
            return None;
        }
        let opens = from == place.start || self.stops(from - 1);
        // "Thanks, Maria. No, Tom, that is mine."
        if place.crosses && self.stops(end - 1) && !self.ends(end - 1) {
            return None;
        }
        if !self.reads_on(end, opens && !place.crosses) {
            return None;
        }
        let another = || {
            self.name(end + 1)
                .or_else(|| self.unmarked_name(cue, end + 1))
        };
        if !self.stops(end - 1) && matches!(self.word(end), "and" | "or") && another().is_some() {
            return None;
        }
        let before = from.checked_sub(1).filter(|_| from > place.start);
        if before.is_some_and(|b| matches!(self.word(b), "not" | "and" | "or") && !self.stops(b)) {
            return None;
        }
        Some(Fix {
            old: from..cue.start,
            between: cue.start..cue.start,
            new: at..end,
            it: None,
        })
    }

    /// "She lives in lisbon i mean porto": without marks and capitals a word no list knows.
    fn unmarked_name(&self, cue: &Cue, at: usize) -> Option<usize> {
        let word = self.word(at);
        (!cue.paused_before
            && !cue.paused_after
            && !self.tokens[at].starts_uppercase()
            && word.len() > 3
            && word.bytes().all(|b| b.is_ascii_lowercase())
            && !self.is_ordinary(at)
            && self.is_content(at))
        .then_some(at + 1)
    }

    /// "Milk, no, oat milk", and "the web first, then Android, no, iPhone first, then Android".
    fn same_ending(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let cue = place.cue;
        if cue.force == Force::Low || cue.only_i_mean || cue.wants_a_number {
            return None;
        }
        let last = cue.start - 1;
        let end = (at..self.stretch(at))
            .find(|&k| is_preposition(self.word(k)) || joins(self.word(k)))
            .unwrap_or(self.stretch(at));
        let plain = (at..end).all(|k| self.is_content(k));
        if plain
            && (2..=3).contains(&(end - at))
            && self.word(end - 1) == self.word(last)
            && self.is_content(last)
            && last > place.start
        {
            let before = last - 1;
            // "Oak table, no, pine table": how much of it goes is not clear.
            if self.stops(before) || !self.is_content(before) || takes_a_thing(self.word(before)) {
                return Some(Fix {
                    old: last..cue.start,
                    between: cue.start..cue.start,
                    new: at..end,
                    it: None,
                });
            }
            return None;
        }
        if cue.force < Force::Strong {
            return None;
        }
        // The end of both is the same, and one word or name before it is not.
        for head in 1..=2 {
            let stop = (at + head..self.tokens.len())
                .find(|&k| self.ends(k))
                .map_or(self.tokens.len(), |k| k + 1);
            let most = stop.saturating_sub(at + head).min(cue.start - place.start);
            let Some(same) = (2..=most).rev().find(|&n| {
                (0..n).all(|k| self.word(cue.start - n + k) == self.word(at + head + k))
            }) else {
                continue;
            };
            let tail = cue.start - same;
            let counts = |k: usize| self.is_content(k) || is_number(self.word(k));
            if tail <= place.start || !(at..at + head).all(counts) {
                continue;
            }
            let mut from = tail - 1;
            if !self.is_content(from) || self.stops(from) {
                return None;
            }
            if from > place.start && opens_a_name(self.word(from - 1)) {
                from -= 1;
            }
            // "On the web first, no, iPhone first": it is not on an iPhone.
            return Some(Fix {
                old: from..cue.start,
                between: cue.start..cue.start,
                new: at..at + head + same,
                it: None,
            });
        }
        None
    }

    /// One word for another: "blue, no, green".
    fn one_word(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let cue = place.cue;
        let last = cue.start - 1;
        let (old, new) = (self.word(last), self.word(at));
        if cue.force == Force::Low
            || cue.wants_a_number
            || place.crosses
            || last == place.start
            || self.stops(last - 1)
            || old == new
        {
            return None;
        }
        let alike = are_opposites_or_colors(old, new);
        // "Salty, I mean sweet" corrects, "good, I mean, great" goes on.
        let sure = match cue.force {
            Force::Strong => cue.paused_after || alike,
            _ => {
                alike
                    || (is_quality(old)
                        && is_quality(new)
                        && !(cue.only_i_mean && cue.paused_after))
            }
        };
        let fits = self.is_content(last)
            && self.is_content(at)
            && is_ly_adverb(old) == is_ly_adverb(new)
            && is_ing_form(old) == is_ing_form(new)
            && (alike || !(self.has_a_verb(last) || self.has_a_verb(at)))
            && self.name(at).is_none();
        let ends = self.stops(at)
            || is_preposition(self.word(at + 1))
            || matches!(self.word(at + 1), "and" | "but" | "so" | "because");
        // "He left, no, stayed" would be fine. "It rained, no, people left" has a subject.
        (sure && fits && ends && !is_particle(old)).then_some(Fix {
            old: last..cue.start,
            between: cue.start..cue.start,
            new: at..at + 1,
            it: None,
        })
    }

    /// "Scratch that" with nothing in its place: the last sentence or clause goes.
    fn erased(&self, cue: &Cue, whole: usize, more: bool) -> Option<Fix> {
        if cue.erases == Erases::Nothing || (cue.rephrases && !more) {
            return None;
        }
        let last = cue.start - 1;
        if !cue.paused_before {
            return None;
        }
        // "Delete that. We should clean it first" opens as the sentence before did.
        if cue.erases == Erases::Perhaps {
            let alike = more && self.starts_alike(whole, cue.end);
            if !alike {
                return None;
            }
        }
        let from = if self.ends(last) {
            whole
        } else {
            self.last_clause(whole, cue.start)?
        };
        // "If the paint is dry, scratch that."
        if matches!(
            self.word(from),
            "if" | "when" | "whenever" | "once" | "where"
        ) && !self.ends(last)
        {
            return None;
        }
        if from == 0 && !more {
            return None;
        }
        // The next sentence stays as it is, and one in the same breath too.
        let new_end = if more { self.stretch(cue.end) } else { cue.end };
        let it = if more {
            match self.it_stands_for(cue.end, from, cue.start) {
                It::Is(it, name) => Some((it, name)),
                _ => None,
            }
        } else {
            None
        };
        // Only words that can stand alone may follow, or none.
        if more && !self.ends(cue.end - 1) && !self.opens_a_new_clause(cue.end) {
            return None;
        }
        Some(Fix {
            old: from..cue.start,
            between: cue.start..cue.start,
            new: cue.end..new_end,
            it,
        })
    }

    /// Both open with the same word, "can we" and "let's" aside.
    fn starts_alike(&self, one: usize, other: usize) -> bool {
        !self.word(one).is_empty() && self.word(one) == self.word(other)
    }

    /// Where the last clause before `end` starts, in the sentence that starts at `whole`.
    fn last_clause(&self, whole: usize, end: usize) -> Option<usize> {
        let mut items = 0;
        let mut to = end;
        while to > whole {
            let from = (whole..to.saturating_sub(1))
                .rev()
                .find(|&k| self.stops(k))
                .map_or(whole, |k| k + 1);
            let opener = from + usize::from(joins(self.word(from)) && from + 1 < to);
            if from == whole || self.opens_a_new_clause(opener) {
                // "Milk, eggs, bread, scratch that": the last one, or all of them?
                return (items < 2).then_some(from);
            }
            items += 1;
            to = from;
        }
        None
    }
}

enum It {
    /// The new version names what it is about.
    Nothing,
    Is(usize, Range<usize>),
    /// It points at something that would go.
    Unknown,
}

/// Where a correction is looked for.
struct Place<'c> {
    cue: &'c Cue,
    /// The first word of the sentence the cue corrects.
    start: usize,
    /// The cue starts a sentence of its own.
    crosses: bool,
}

fn joins(word: &str) -> bool {
    matches!(
        word,
        "and"
            | "but"
            | "or"
            | "so"
            | "because"
            | "then"
            | "if"
            | "when"
            | "while"
            | "that"
            | "which"
            | "who"
    )
}

/// Words that point at a thing.
fn points(word: &str) -> bool {
    matches!(
        word,
        "the"
            | "a"
            | "an"
            | "this"
            | "these"
            | "those"
            | "some"
            | "my"
            | "our"
            | "your"
            | "his"
            | "her"
            | "their"
            | "its"
    )
}

fn opens_a_name(word: &str) -> bool {
    points(word)
}

/// The second half of "turn off", "put down".
fn is_particle(word: &str) -> bool {
    matches!(
        word,
        "up" | "down" | "off" | "on" | "out" | "in" | "away" | "back" | "over"
    )
}

/// A verb that says what its subject does.
fn tells(word: &str) -> bool {
    matches!(
        word,
        "works"
            | "said"
            | "says"
            | "came"
            | "comes"
            | "went"
            | "goes"
            | "got"
            | "gets"
            | "left"
            | "took"
            | "takes"
            | "made"
            | "makes"
            | "saw"
            | "gave"
            | "gives"
            | "told"
            | "tells"
            | "sounds"
            | "looks"
            | "seems"
            | "feels"
            | "needs"
            | "wants"
            | "means"
            | "helps"
            | "starts"
            | "lives"
            | "knows"
            | "thinks"
            | "keeps"
            | "fits"
            | "sat"
            | "ran"
            | "stood"
            | "came?"
            | "happened"
            | "called"
            | "asked"
            | "wanted"
            | "needed"
            | "started"
            | "looked"
            | "worked"
            | "has"
            | "will"
            | "would"
    )
}

const PAIRS: &[&[&str]] = &[
    &[
        "red", "blue", "green", "yellow", "black", "white", "gray", "grey", "brown", "pink",
        "purple", "orange", "beige", "silver", "gold",
    ],
    &["left", "right", "straight"],
    &["up", "down"],
    &["north", "south", "east", "west"],
    &["bigger", "smaller", "larger"],
    &["higher", "lower"],
    &["longer", "shorter"],
    &["faster", "slower"],
    &["open", "closed", "shut"],
    &["full", "empty"],
    &["hot", "cold", "warm"],
    &["sweet", "salty", "sour", "bitter"],
    &["wet", "dry"],
    &["small", "medium", "large", "big"],
    &["morning", "afternoon", "evening"],
    &["spring", "summer", "autumn", "fall", "winter"],
    &["breakfast", "lunch", "dinner"],
    &["brother", "sister"],
    &["mother", "father"],
    &["weekly", "daily", "monthly", "yearly"],
];

/// Two words of one small set, of which only one can be meant.
fn are_opposites_or_colors(one: &str, other: &str) -> bool {
    PAIRS
        .iter()
        .any(|set| set.contains(&one) && set.contains(&other))
}

/// A verb that names what it takes right after: "need milk".
fn takes_a_thing(word: &str) -> bool {
    opens_with_a_verb(word, Some("the"))
        || is_plain_verb(word)
        || matches!(
            word,
            "need"
                | "needs"
                | "wants"
                | "buy"
                | "order"
                | "got"
                | "gets"
                | "eat"
                | "drink"
                | "sell"
                | "bought"
                | "ordered"
                | "had"
                | "used"
                | "like"
                | "likes"
                | "bringing"
        )
}
