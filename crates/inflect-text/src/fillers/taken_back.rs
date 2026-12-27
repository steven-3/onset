//! What a speaker said and took back: "on Monday, no, Tuesday", "I'll call him, no wait, I'll
//! write to him", "buy a hose, scratch that". Only the right version stays.
//!
//! A few words announce it (`cues.rs`), and they are ordinary words too, so nothing goes on
//! their account alone. What goes is found by its shape: the nearest thing of the same kind
//! (`things.rs`), a phrase that opens with the same word, a clause that starts alike. A sentence
//! that would not read on without it stays as it was said, and so does every cue nothing fits.

mod cues;
mod doubt;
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
fn take_back(tokens: &mut Vec<Token<'_>>, arena: &str) -> bool {
    let mut changed = false;
    let mut at = 1;
    while at < tokens.len() {
        let said = Said { tokens, arena };
        let Some(cue) = said.cue(at) else {
            at += 1;
            continue;
        };
        match said.correction(&cue) {
            Some(mut fix) => {
                fix.takes_both(&said, &cue);
                // "Something more like a list, no, more like a table": one "more" is enough.
                let first = fix.old.start;
                if first > 1
                    && !said.stops(first - 1)
                    && said.word(first - 1) == said.word(fix.new.start)
                    && said.word(first) != said.word(fix.new.start)
                {
                    fix.old.start -= 1;
                }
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

impl Fix {
    /// "Friday or Saturday, no, not Friday, Saturday or Sunday": two take the place of two. The
    /// one that was not named has to come back, for nobody took it back.
    fn takes_both(&mut self, said: &Said<'_, '_>, cue: &Cue) {
        let joiner = said.word(self.between.start);
        let pair = self.between.start == self.old.end
            && self.between.end == cue.start
            && (2..=3).contains(&self.between.len())
            && matches!(joiner, "or" | "and")
            && (self.new.start + 1..self.new.end.saturating_sub(1))
                .any(|at| said.word(at) == joiner)
            && (self.between.start + 1..self.between.end)
                .all(|k| self.new.clone().any(|at| said.word(at) == said.word(k)));
        if pair {
            self.old.end = self.between.end;
            self.between.start = self.between.end;
        }
    }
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

    /// "The third to the ninth of May, no, the fourth to the ninth of May": all of it again, with
    /// one other word. Only for a range, where neither half says enough.
    fn all_but_one_word(&self, place: &Place<'_>, new: usize) -> Option<Fix> {
        let end = self.stretch(new);
        let count = end - new;
        let start = place.cue.start.checked_sub(count)?;
        if count < 5 || start < place.start || place.crosses {
            return None;
        }
        let is_a_range = matches!(self.word(new), "the" | "from" | "between")
            && (new + 1..end).any(|k| matches!(self.word(k), "to" | "until" | "and"));
        if !is_a_range {
            return None;
        }
        let other: Vec<usize> = (0..count)
            .filter(|&k| self.word(start + k) != self.word(new + k))
            .collect();
        let [other] = other[..] else {
            return None;
        };
        let one = self.word(start + other);
        let two = self.word(new + other);
        let names = |word: &str| !is_function_stutter_word(word) && !is_negated(word);
        (other > 0 && names(one) && names(two)).then_some(Fix {
            old: start..place.cue.start,
            between: place.cue.start..place.cue.start,
            new: new..end,
            it: None,
        })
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
        if self.is_in_doubt(cue, whole) {
            return None;
        }
        // "I don't mean the red one, I mean the blue one".
        if cue.only_i_mean && (whole..cue.start).any(|k| matches!(self.word(k), "mean" | "meant")) {
            return None;
        }
        let new = cue.end;
        // "On Monday and, sorry, on Friday too" adds one.
        let adds = self.word(last) == "and"
            || (new..self.stretch(new))
                .any(|k| matches!(self.word(k), "too" | "also") && self.stops(k));
        if adds && cue.erases == Erases::Nothing {
            return None;
        }
        let more = new < self.tokens.len() && !self.tokens[new].has_newline_before();
        let place = Place {
            cue,
            start,
            crosses,
        };
        // Anything less than the sentence once more, and "delete that" may be an order about what
        // it names.
        let doubtful = cue.erases == Erases::Perhaps && crosses;
        if doubtful && !(more && self.is_said_anew(whole, new)) {
            return None;
        }
        // "You're editing the wrong file. I meant the one in the web folder" explains the sentence
        // before it. Only a day for a day, or a number for a number, is sure to correct one.
        if cue.only_i_mean && crosses {
            return self.same_kind(&place, new).filter(|_| more);
        }
        // Nobody stopped around it: "at six no seven", but "it makes no difference".
        let run_on = !cue.paused_before || (cue.only_no && !cue.paused_after);
        // "Yes to the soup, no to the fish" answers twice.
        let answers = |k: usize| matches!(self.word(k), "yes" | "yeah" | "no");
        if run_on && cue.only_no && (whole..cue.start).any(answers) {
            return None;
        }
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
                .filter(|_| cue.force == Force::Strong || !crosses)
                // "The page is, I mean, that's the problem": nothing was said yet to correct.
                .filter(|_| {
                    !matches!(
                        self.word(cue.start - 1),
                        "is" | "was" | "are" | "were" | "be"
                    )
                });
            let stands_in = |fix: &Fix| !self.talks_back(cue, whole, fix.old.start, new);
            let fix = self
                .named_again(&place, new)
                .or_else(|| self.all_but_one_word(&place, new))
                .or_else(|| self.with_a_limit(&place, new))
                .or_else(|| self.same_clause(&place, new).filter(stands_in))
                .or_else(|| self.same_verb(&place, new))
                .or_else(|| self.another_order(&place, new))
                .or_else(|| self.same_kind(&place, new))
                .or_else(|| self.same_opening(&place, new))
                .or_else(|| {
                    let framed = framed?;
                    self.same_kind(&place, framed)
                        .or_else(|| self.same_opening(&place, framed))
                        .or_else(|| self.same_name(&place, framed))
                        .filter(stands_in)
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

    /// "On the server, no, only on the client": the limit goes with the phrase it stands before.
    fn with_a_limit(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let limits = matches!(
            self.word(at),
            "only" | "just" | "maybe" | "probably" | "perhaps" | "mostly" | "mainly"
        );
        if !limits || !is_preposition(self.next(at)) {
            return None;
        }
        let fix = self
            .same_kind(place, at + 1)
            .or_else(|| self.same_opening(place, at + 1))
            .filter(|fix| fix.new.start == at + 1 && is_preposition(self.word(fix.old.start)))?;
        Some(Fix {
            new: at..fix.new.end,
            ..fix
        })
    }

    /// "It's Tuesday", "make it ten": the words before the new version that only point at it.
    fn after_its_frame(&self, at: usize) -> Option<usize> {
        let frame = match (self.word(at), self.word(at + 1)) {
            ("it's" | "that's" | "its", _) => 1,
            ("it" | "that", "is" | "was") => 2,
            ("make" | "do" | "say", "it" | "that") => 2,
            // "No, let's make it sixty", "no, let's say sixty". "No, let's make a list" is a new
            // plan, and says nothing about the old one.
            ("let's", "make" | "do" | "say") => {
                let points = matches!(self.word(at + 2), "it" | "that");
                let only_a_thing = || {
                    self.thing(at + 2)
                        .is_some_and(|thing| self.stops(thing.end - 1))
                };
                if !(points || self.word(at + 1) == "say" || only_a_thing()) {
                    return None;
                }
                2 + usize::from(points)
            }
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
        // "49, no, 59 euros a month".
        let rate = matches!(word, "a" | "an")
            && matches!(
                self.word(end + 1),
                "minute"
                    | "hour"
                    | "day"
                    | "night"
                    | "week"
                    | "month"
                    | "year"
                    | "person"
                    | "piece"
                    | "user"
                    | "seat"
            );
        if rate {
            return true;
        }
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
        if self.is_a_marker_again(at, cue.start) {
            return None;
        }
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
        // "From five to nine, no, from six": the start of the range is not where the cue stands.
        if new.has_preposition && self.word(new.from) == "from" && self.word(old.from) == "to" {
            return None;
        }
        if cue.wants_a_number && !new.is_a_plain_number() && old.kinds != new.kinds {
            return None;
        }
        if self.denies_the_new_one(cue, &old, &new) {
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
        // "I'd say Wednesday, no wait, Thursday works best."
        let opens = old.from == place.start
            || self.stops(old.from - 1)
            // "Version two, no, three is out."
            || (old.from == place.start + 1
                && self.is_content(place.start)
                && !self.is_an_order(place.start))
            || (cue.force == Force::Strong
                && matches!(
                    self.word(old.from - 1),
                    "say" | "think" | "guess" | "hope" | "believe" | "suppose" | "because" | "if"
                ));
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
        // "Server slash routes dot ts, no, index dot ts": the folder is still meant.
        if new.is_code() && from == old.core {
            if self.last_of_the_path(&new) == new.core {
                from = self.last_of_the_path(&old);
            }
            let written = |thing: &Thing| self.word(thing.core).contains('/');
            if written(&old) && !written(&new) {
                return None;
            }
        }
        // "About a hundred, no, two hundred": the "a" is part of the old amount.
        if from == old.core
            && from > place.start
            && self.word(from - 1) == "a"
            && matches!(
                self.word(from),
                "hundred" | "thousand" | "million" | "quarter" | "half" | "dozen"
            )
        {
            from -= 1;
        }
        // "To anna at example dot com, no, anna dot b at example dot com": both are addresses.
        if new.is_code()
            && old.is_code()
            && self.next(new.end - 1) == "at"
            && self.thing(new.end + 1).is_some_and(|host| host.is_code())
            && old.core > place.start + 2
            && self.word(old.core - 1) == "at"
            && is_preposition(self.word(old.core - 3))
        {
            from = old.core - 2;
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

        // "Two of them are broken, no, three of them": what comes after "of them" is still meant.
        if let Some(fix) = self.counts_the_same(place, from..old.end, new_from..new.end) {
            return Some(fix);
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

    /// "Three of the lamps work, no, four of the lamps": both numbers count the same things, and
    /// only the first time it is said what they do.
    fn counts_the_same(
        &self,
        place: &Place<'_>,
        old: Range<usize>,
        new: Range<usize>,
    ) -> Option<Fix> {
        let cue = place.cue.start;
        let stop = self.stretch(new.end - 1);
        let same = stop - new.end;
        let rest = old.end + same..cue;
        let repeats = same > 0
            && rest.start < rest.end
            && self.says_the_same(old.end..rest.start, new.end..stop);
        let whole = (old.start..cue - 1).all(|k| !self.stops(k)) && rest.len() <= PHRASE;
        // "Two of the big ones and four small ones" goes on, "two of the big ones and" breaks off.
        let goes_on = !joins(self.word(rest.start)) || rest.len() > 2;
        (repeats && whole && goes_on).then_some(Fix {
            old: old.start..rest.start,
            between: rest,
            new: new.start..stop,
            it: None,
        })
    }

    /// The word at `at`, right after a noun, says what the noun does or is.
    fn does_something(&self, at: usize) -> bool {
        let word = self.word(at);
        let does = |ending: &str| word.len() > ending.len() + 2 && word.ends_with(ending);
        !points(word)
            && !is_preposition(word)
            && !joins(word)
            && (self.has_a_verb(at)
                || is_plain_verb(word)
                || opens_with_a_verb(word, Some("the"))
                || does("ed")
                || (does("s") && !does("ss")))
    }

    /// "Two, delete line four. Actually, two, delete line five": the number of a list item that is
    /// said anew, which `smart/lists.rs` puts in its place.
    fn is_a_marker_again(&self, at: usize, cue: usize) -> bool {
        self.stops(at)
            && (0..cue).any(|k| {
                self.word(k) == self.word(at) && self.stops(k) && (k == 0 || self.stops(k - 1))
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
        let counts = matches!(first, "every" | "each" | "too" | "very" | "more" | "less");
        let names = opens_a_name(first) || counts;
        let leads = is_preposition(first);
        let thing = cue.force == Force::Strong && cue.paused_before && cue.paused_after;
        // "Platform two, sorry, platform nine".
        let numbered = |k: usize| {
            self.is_content(k)
                && !self.next(k).is_empty()
                && self
                    .thing(k + 1)
                    .filter(|thing| thing.core == k + 1 && thing.is_a_plain_number())
                    .is_some_and(|thing| thing.end == cue.start || k == at)
        };
        // "Dash dash hard, no wait, dash dash soft".
        let option = matches!(first, "dash" | "hyphen");
        if !(names || leads || option || (thing && self.is_content(at)) || numbered(at)) {
            return None;
        }
        // The new phrase, up to a stop or to a word that joins.
        let stretch = self.stretch(at);
        let end = (at + 1..stretch)
            .find(|&k| joins(self.word(k)))
            .unwrap_or(stretch);
        let end = if names || leads { end } else { stretch };
        // "Chapter three, sorry, chapter four is the long one."
        if numbered(at)
            && place.start + 2 == cue.start
            && self.word(place.start) == first
            && numbered(place.start)
        {
            let new = self.thing(at + 1)?.end;
            return self.reads_on(new, true).then_some(Fix {
                old: place.start..cue.start,
                between: cue.start..cue.start,
                new: at..new,
                it: None,
            });
        }
        if end == at + 1 || self.may_be_a_clause(at..end) || end - at > PHRASE + 2 {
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
        // "At the bakery at three, no, at the station": not the hour.
        let when = |k: usize| self.thing(k).is_some_and(|thing| self.says_when(&thing));
        let same = near
            .iter()
            .copied()
            .find(|&k| self.word(k) == first && !(leads && when(k) && !when(at)))
            // "Dash dash" is one sign, and starts with its first word.
            .map(|k| {
                if k > place.start && self.word(k - 1) == first && !self.stops(k - 1) {
                    k - 1
                } else {
                    k
                }
            });
        // "I'm nervous about the trip. I mean, my first flight": it explains.
        // "It's too long, I mean, too boring" goes on.
        if counts && cue.only_i_mean {
            return None;
        }
        let explains = place.crosses && cue.only_i_mean && cue.paused_after;
        let run_on = !cue.paused_before || !cue.paused_after;
        let loose = opens_a_name(first) && !run_on && !explains;
        let from = same
            .filter(|&k| names || leads || option || thing || numbered(k))
            .or_else(|| {
                loose.then(|| near.iter().copied().find(|&k| opens_a_name(self.word(k))))?
            })?;
        if explains && !self.ends(end - 1) {
            return None;
        }
        let from = if opens_a_name(first) && !explains {
            match self.which_phrase(place, at..end, from) {
                Which::This(from) => from,
                Which::Before(fix) => return Some(fix),
                Which::Unclear => return None,
            }
        } else {
            from
        };
        if from + 1 == cue.start || (from..cue.start).any(|k| self.has_a_verb(k)) {
            return None;
        }
        if self.says_the_same(from..cue.start, at..end) {
            // "By mail, no, by mail and in the app": the new version says more.
            let more = end < stretch && self.word(end) == "and" && cue.force == Force::Strong;
            return more.then_some(Fix {
                old: from..cue.start,
                between: cue.start..cue.start,
                new: at..stretch,
                it: None,
            });
        }
        if cue.start - from > end - at + 3 {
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
        let is_more = |k: &usize| is_preposition(self.word(*k));
        let more = |words: Range<usize>| words.filter(is_more).count();
        let mut tail = cue.start;
        if let Some(when) = self.when_of(from + 1..cue.start, at + 1..end) {
            // "To Hanna by Friday, no, to Felix".
            tail = when;
        }
        // "We painted the ceiling white, no, the walls": they are white now.
        let last = cue.start - 1;
        let stays = |k: usize| says_a_state(self.word(k));
        // "Make the first row bold, no, the header": it says what to make of it.
        let made = from > place.start
            && matches!(
                self.word(from - 1),
                "make" | "keep" | "leave" | "turn" | "paint"
            );
        if opens_a_name(first)
            && tail == cue.start
            && (last - from == end - at || made)
            && last > from + 1
            && self.is_content(last - 1)
            && stays(last)
            && !stays(last - 1)
            && !stays(end - 1)
        {
            tail = last;
        }
        if more(from + 1..tail) > more(at + 1..end) {
            let inner = (from + 1..tail).find(is_more)?;
            // "To Hanna about the keys, no, to Felix", "the top of the page, no, the bottom".
            let alike = are_opposites_or_colors(self.word(inner - 1), self.word(end - 1));
            match self.word(inner) {
                "about" => tail = inner,
                "of" if alike => tail = inner,
                "of" => {}
                _ => return None,
            }
        }
        if tail < cue.start && !(self.stops(end - 1) && self.is_a_tail(tail..cue.start)) {
            return None;
        }
        Some(Fix {
            old: from..tail,
            between: tail..cue.start,
            new: at..end,
            it: None,
        })
    }

    /// Which phrase before the cue the phrase `new` corrects, when `from` is where the nearest one
    /// opens.
    fn which_phrase(&self, place: &Place<'_>, new: Range<usize>, from: usize) -> Which {
        let cue = place.cue.start;
        let last = cue - 1;
        let inner = |words: Range<usize>| -> Vec<usize> {
            words.filter(|&k| is_preposition(self.word(k))).collect()
        };
        let opens = |k: usize| {
            opens_a_name(self.word(k)) && !(k > place.start && opens_a_name(self.word(k - 1)))
        };
        // "Half a cup, no, a full cup", "half the cake, no, the whole cake".
        let whole = |k: usize| {
            let part = k > place.start
                && !self.stops(k - 1)
                && matches!(self.word(k - 1), "half" | "double" | "twice" | "triple");
            k - usize::from(part)
        };
        let alike = |a: usize, b: usize| {
            word_stem(self.word(a)) == word_stem(self.word(b))
                || are_opposites_or_colors(self.word(a), self.word(b))
        };
        let earlier: Vec<usize> = (place.start.max(cue.saturating_sub(REACH))..from)
            .rev()
            .take_while(|&k| !self.stops(k))
            .filter(|&k| opens(k))
            .collect();
        let within = inner(new.start + 1..new.end);
        if !within.is_empty() {
            // "The search above the list, no, the filter above the list".
            let same = |k: usize| {
                let old = inner(k + 1..cue);
                old.len() == within.len()
                    && old
                        .iter()
                        .zip(&within)
                        .all(|(&a, &b)| self.word(a) == self.word(b))
            };
            return match earlier.iter().copied().find(|&k| same(k)) {
                Some(k) if !same(from) => Which::This(whole(k)),
                // "On the desk, no, the shelf by the window" or "the lamp by the window"?
                None if !same(from) && self.may_be_another(place, from, &earlier) => Which::Unclear,
                _ => Which::This(whole(from)),
            };
        }
        let head = new.end - 1;
        let goes_on = !self.stops(head);
        if alike(last, head) || goes_on {
            return Which::This(whole(from));
        }
        // "My left ear hurts, no, my right ear", "the red box to the shelf, no, the blue box":
        // what was said about the one is meant of the other.
        for &k in std::iter::once(&from).chain(&earlier) {
            let noun = (k + 1..last)
                .take_while(|&n| !is_preposition(self.word(n)) && !opens(n))
                .find(|&n| self.is_content(n) && alike(n, head));
            let Some(noun) = noun else {
                continue;
            };
            let rest = noun + 1..cue;
            let unbroken = (k..last).all(|n| !self.stops(n));
            // "The left shelf lamp" is one thing.
            let named = self.does_something(rest.start) || is_preposition(self.word(rest.start));
            return if unbroken && named && rest.len() <= PHRASE {
                Which::Before(Fix {
                    old: whole(k)..rest.start,
                    between: rest,
                    new,
                    it: None,
                })
            } else {
                Which::Unclear
            };
        }
        // "The server crashed, no, the database": a sentence that opens with the old phrase and
        // ends with it holds its verb.
        let subject = from == place.start || self.stops(from - 1) || joins(self.word(from - 1));
        if subject && cue - from > 2 {
            let does = cue - from == 3 && self.is_content(from + 1) && self.does_something(last);
            let many = self.word(head).ends_with('s') && !self.word(last).ends_with("ed");
            return if does && !many {
                Which::Before(Fix {
                    old: from..last,
                    between: last..cue,
                    new,
                    it: None,
                })
            } else {
                Which::Unclear
            };
        }
        if self.may_be_another(place, from, &earlier) {
            Which::Unclear
        } else {
            Which::This(whole(from))
        }
    }

    /// "Show the total under the table": the total or the table? One that opens the sentence is
    /// its subject, and what follows the verb is corrected far more often.
    fn may_be_another(&self, place: &Place<'_>, from: usize, earlier: &[usize]) -> bool {
        earlier.iter().any(|&k| {
            let subject = k == place.start || self.stops(k - 1) || joins(self.word(k - 1));
            !subject && !(k..from).any(|n| self.has_a_verb(n))
        })
    }

    /// Where the last words of `old` say when, and `new` does not say it anew: "by Friday".
    fn when_of(&self, old: Range<usize>, new: Range<usize>) -> Option<usize> {
        let when = old.clone().find(|&k| {
            self.thing(k)
                .is_some_and(|thing| self.says_when(&thing) && thing.end == old.end)
        })?;
        let wanted = self.thing(when)?;
        let anew = new.into_iter().any(|k| {
            self.thing(k)
                .is_some_and(|thing| self.says_when(&thing) && thing.fits(&wanted))
        });
        (!anew).then_some(when)
    }

    /// "Friday", "at three", "until ten pm", and not every "one".
    fn says_when(&self, thing: &Thing) -> bool {
        thing.is_a_day()
            || thing.is_a_date()
            || (thing.is_a_time()
                && (thing.has_unit()
                    || matches!(
                        self.word(thing.from),
                        "at" | "by" | "until" | "till" | "before" | "after"
                    )))
    }

    /// The word at `at` is a verb with its subject. "The left shelf" holds none.
    fn tells(&self, at: usize) -> bool {
        let before = if at > 0 { self.word(at - 1) } else { "" };
        // "The top left corner".
        let a_side = self.word(at) == "left"
            && matches!(
                before,
                "top" | "bottom" | "upper" | "lower" | "far" | "to" | "on"
            );
        tells(self.word(at)) && !points(before) && !a_side
    }

    /// The word at `at` says how or where something is. It is the verb in "they left on Monday, no,
    /// right", "we shared a room, no, private" and "we open on Sunday, no, closed", and "wet from
    /// the rain" says why.
    fn describes(&self, at: usize) -> bool {
        let before = self.word(at.saturating_sub(1));
        let went = self.word(at) == "left"
            && self.tells(at)
            && !(is_plain_verb(before)
                || opens_with_a_verb(before, None)
                || is_preposition(before)
                || matches!(before, "go" | "goes" | "went" | "turn" | "turns" | "turned"));
        !went
            && !points(self.word(at + 1))
            && self.word(at + 1) != "from"
            && !matches!(before, "i" | "we" | "they" | "he" | "she")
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

    /// The phrase may hold a verb no list knows: "the window stays closed", "the cook tasted it".
    fn may_be_a_clause(&self, words: Range<usize>) -> bool {
        words.clone().any(|k| {
            let word = self.word(k);
            let last = k + 1 == words.end;
            let does = !last
                && !word.ends_with("ss")
                && word
                    .strip_suffix('s')
                    .is_some_and(|verb| is_plain_verb(verb) || opens_with_a_verb(verb, None));
            let did = word.len() > 4 && word.ends_with("ed");
            self.has_a_verb(k)
                || (k >= words.start + 2 && (does || did))
                || (k > words.start && matches!(word, "it" | "him" | "them" | "me" | "us"))
        })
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
        let greets = matches!(first, "hi" | "hello" | "hey" | "dear");
        let from = (place.start..cue.start)
            .rev()
            .filter(|&k| self.word(k) == first)
            .find(|&k| {
                let before = k.checked_sub(1).filter(|_| k > place.start);
                before.is_none_or(|b| {
                    self.stops(b)
                        || joins(self.word(b))
                        || (order && self.word(b) == "please")
                        || (who && matches!(self.word(b), "that" | "if" | "when"))
                })
            })?;
        // "First update the tests, no, first the docs": the verb was not said again.
        let led = puts_in_order(first) && self.is_an_order(from + 1);
        if led && !self.is_an_order(at + 1) {
            let named = cue.force == Force::Strong
                && from + 2 < cue.start
                && at + 1 < end
                && !self.says_what_it_does(at)
                && (opens_a_name(self.word(at + 1)) || self.stops(at + 1))
                && !is_negated(self.word(at + 1));
            return named.then_some(Fix {
                old: from + 2..cue.start,
                between: cue.start..cue.start,
                new: at + 1..end,
                it: None,
            });
        }
        let order = order || led;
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
            // "We spoke on Monday. Sorry, we spoke on Sunday."
            Force::Medium if place.crosses => {
                let swapped = self
                    .thing(from + alike)
                    .zip(self.thing(at + alike))
                    .is_some_and(|(a, b)| a.fits(&b) && a.end == cue.start && b.end == end);
                alike >= 2 && swapped && self.ends(end - 1)
            }
            // "Hi Jonas, I mean, hi Jonah".
            Force::Medium if greets => same_shape,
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
        let when = self
            .when_of(from + 1..cue.start, at + 1..end)
            .filter(|_| cue.erases == Erases::Nothing);
        let tail = match (swapped(from + alike), swapped(at + alike)) {
            (Some(old), Some(new)) if new == end && old < cue.start => old..cue.start,
            _ => cue.start..cue.start,
        };
        let kept = !tail.is_empty() && self.is_a_tail(tail.clone());
        let tail = match when {
            _ if kept => tail,
            // "Send it to Hanna by Friday, no, send it to Felix" still means Friday.
            Some(when) if self.stops(end - 1) && from + alike < when => when..cue.start,
            // "If they come at two, wait, if they come late".
            Some(when) if from + alike != when => return None,
            _ => cue.start..cue.start,
        };
        Some(Fix {
            old: from..tail.start,
            between: tail,
            new: at..end,
            it,
        })
    }

    /// "The train leaves at seven, no, it leaves at eight": the new clause only points at the
    /// subject, and says the verb again.
    fn same_verb(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let cue = place.cue;
        let points_back = matches!(self.word(at), "it" | "he" | "she" | "they");
        if cue.force < Force::Strong || place.crosses || !points_back || self.stops(at) {
            return None;
        }
        let end = self.stretch(at);
        let verb = self.word(at + 1);
        let from = (place.start + 1..cue.start - 1).find(|&k| self.word(k) == verb)?;
        // Its subject stands right before it, and is no other pronoun.
        let who = subject_root(self.word(from - 1)).is_none() && self.is_content(from - 1);
        let whole = (from..cue.start - 1).all(|k| !self.stops(k));
        let plain = |words: Range<usize>| {
            words
                .clone()
                .all(|k| !is_negated(self.word(k)) && !joins(self.word(k)))
        };
        let says_more = end > at + 2 && end - at <= PHRASE;
        if !(who && whole && says_more && plain(from..cue.start) && plain(at..end)) {
            return None;
        }
        let tail = self
            .when_of(from + 1..cue.start, at + 2..end)
            .filter(|&when| when > from + 1)
            .unwrap_or(cue.start);
        Some(Fix {
            old: from..tail,
            between: tail..cue.start,
            new: at + 1..end,
            it: None,
        })
    }

    /// "Put the lamp above the table, no, leave it on the shelf" and "show the date, no, hide it":
    /// two orders about one thing, and nobody means both. Whatever else the old one says ("for a
    /// year", "in euros") may still be meant or not, so then both stay.
    fn another_order(&self, place: &Place<'_>, at: usize) -> Option<Fix> {
        let cue = place.cue;
        let verb = at + usize::from(self.word(at) == "let's");
        let asked = self.tokens[cue.start - 1].trailing.contains('?');
        if asked || !matches!(self.next(verb), "it" | "them") {
            return None;
        }
        let from = self.order_of(place)?;
        let (it, rest) = match self.it_stands_for(at, from, cue.start) {
            It::Is(it, name) if name.start == from + 1 && self.is_only_a_thing(name.clone()) => {
                (Some((it, name.clone())), name.end..cue.start)
            }
            It::Nothing if matches!(self.word(from + 1), "it" | "them") => {
                (None, from + 2..cue.start)
            }
            _ => return None,
        };
        let (old, new) = (self.word(from), self.word(verb));
        let strong = cue.force == Force::Strong;
        let there = self.next(verb + 1);
        let new_place = is_preposition(there)
            || matches!(there, "where" | "here" | "as" | "inside" | "outside");
        // "Set the alarm for six. No, leave it at five."
        let same_clock = self
            .thing(rest.start)
            .filter(|old| old.has_preposition && old.end == rest.end)
            .zip(self.thing(verb + 2))
            .is_some_and(|(old, new)| old.fits(&new));
        let moved = strong
            && new_place
            && moves(old)
            && stays(new)
            && (self.says_only_where(rest.clone()) || same_clock);
        // "Hide the errors. No, show them to the admin" may still hide them from the others.
        let kept_or_dropped = self.stops(verb + 1)
            && ((keeps(old) && drops(new))
                || (drops(old) && keeps(new))
                || (strong && old != new && drops(old) && drops(new)));
        let it = if moved || (kept_or_dropped && rest.is_empty()) {
            it
        } else if let Some((it, name)) = it
            && matches!(old, "remove" | "delete")
            && keeps(new)
            && self.says_which(rest)
        {
            Some((it, name.start..cue.start))
        } else {
            return None;
        };
        Some(Fix {
            old: from..cue.start,
            between: cue.start..cue.start,
            new: at..self.stretch(at),
            it,
        })
    }

    /// The verb of the order right before the cue, where the speaker gives it: not the one in
    /// "Rosa said, delete the file".
    fn order_of(&self, place: &Place<'_>) -> Option<usize> {
        let (start, end) = (place.start, place.cue.start);
        let known = |k: usize| {
            let word = self.word(k);
            moves(word) || stays(word) || keeps(word) || drops(word)
        };
        let opens = |k: usize| {
            (start..k).all(|n| {
                joins(self.word(n)) || matches!(self.word(n), "please" | "let's" | "okay" | "well")
            })
        };
        let from = (start..end).rev().find(|&k| {
            known(k)
                && (opens(k) || self.stops(k - 1) || matches!(self.word(k - 1), "and" | "then"))
        })?;
        let first = (start..=from).find(|&k| opens(k) && !opens(k + 1))?;
        (from == first || self.is_an_order(first)).then_some(from)
    }

    /// "The date", "the old logo". The last word of "the window open", "the banner daily" and "the
    /// start date" may say how it is, so only a word that describes may stand before the last one.
    fn is_only_a_thing(&self, name: Range<usize>) -> bool {
        let last = name.end - 1;
        !names_no_thing(self.word(last))
            && !says_a_state(self.word(last))
            && (name.start + 1..last).all(|k| says_a_state(self.word(k)))
    }

    /// "On the shelf", "to Thursday": where the old order puts it, and nothing else.
    fn says_only_where(&self, words: Range<usize>) -> bool {
        let Some(first) = words.clone().next() else {
            return true;
        };
        let to = self.word(first) == "to";
        let place = (to
            || matches!(
                self.word(first),
                "in" | "on" | "into" | "onto" | "under" | "above" | "below" | "behind" | "beside"
            ) && points(self.word(first + 1)))
            && words.len() > 1;
        let mut rest = first + 1..words.end;
        place
            && words.len() <= PHRASE
            && rest.all(|k| {
                let word = self.word(k);
                let when = self.thing(k).is_some_and(|thing| self.says_when(&thing))
                    || things::is_part_of_the_day(word);
                (!is_preposition(word) || word == "of")
                    && !joins(word)
                    && !self.has_a_verb(k)
                    && !names_no_thing(word)
                    && !(when && !to)
                    && !(is_relative_day(word) && k > first + 1)
            })
    }

    /// "Under the field": nothing is deleted to there, so the words say which one is meant.
    fn says_which(&self, words: Range<usize>) -> bool {
        matches!(
            self.word(words.start),
            "under" | "above" | "below" | "behind" | "beside"
        ) && self.word(words.start + 1) == "the"
            && self.is_only_a_thing(words.start + 1..words.end)
    }

    /// A sentence that opens with its verb.
    fn is_an_order(&self, at: usize) -> bool {
        let word = self.word(at);
        subject_root(word).is_none()
            && self.is_content(at)
            && !puts_in_order(word)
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
        // "Tell Jorge that I'm late, no, tell him that I'm ill".
        let person = matches!(self.word(at + 1), "him" | "her") && self.word(at) == self.word(from);
        let on = self.next(at + 1);
        let whose =
            self.word(at + 1) == "her" && !on.is_empty() && !joins(on) && !is_preposition(on);
        if person && !whose && self.word(from + 1) != self.word(at + 1) {
            let stop = (from + 2..to).find(|&k| !on.is_empty() && self.word(k) == on);
            let who = self.name(from + 1).or(stop);
            return match who {
                Some(stop) if stop <= to && stop - from <= 4 => It::Is(at + 1, from + 1..stop),
                _ => It::Unknown,
            };
        }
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
        // "My nephew sorry gotta run", "he forgot the umbrella oh wait nevermind".
        let is_no_name =
            is_ly_adverb(word) || is_ing_form(word) || word.ends_with("ed") || names_no_thing(word);
        let placed = if at < cue.start {
            at > 0 && is_preposition(self.word(at - 1)) && !self.stops(at - 1)
        } else {
            let next = self.word(at + 1);
            self.stops(at) || is_preposition(next) || joins(next)
        };
        if is_no_name || !placed {
            return None;
        }
        // "If the option is supplied wait waits for one": a lone "wait" is a name or a verb too.
        let only_wait = cue.end == cue.start + 1 && self.word(cue.start) == "wait";
        (!cue.paused_before
            && !cue.paused_after
            && !only_wait
            // "And" may be the last word, with no name after it.
            && self.tokens.get(at).is_some_and(|tok| !tok.starts_uppercase())
            && word.len() > 3
            && word.bytes().all(|b| b.is_ascii_lowercase())
            && !self.is_ordinary(at)
            && self.is_content(at))
        .then_some(at + 1)
    }

    /// "Behind", "next to", "in front of": how many words it is.
    fn says_where(&self, at: usize) -> Option<usize> {
        match (self.word(at), self.next(at)) {
            ("in", "front") | ("on", "top") if self.next(at + 1) == "of" => Some(3),
            ("next" | "close", "to") => Some(2),
            (word, _) => is_preposition(word).then_some(1),
        }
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
        let two_for_two = (last > place.start).then(|| Fix {
            old: last - 1..cue.start,
            between: cue.start..cue.start,
            new: at..end,
            it: None,
        });
        // "Top left, no, bottom right".
        if end - at == 2
            && last > place.start
            && !self.stops(last - 1)
            && (0..2).all(|n| are_opposites_or_colors(self.word(last - 1 + n), self.word(at + n)))
        {
            return two_for_two;
        }
        if plain
            && (2..=3).contains(&(end - at))
            && self.word(end - 1) == self.word(last)
            && self.is_content(last)
            && last > place.start
        {
            let before = last - 1;
            // "To the top right, no wait, bottom right".
            if end - at == 2 && are_opposites_or_colors(self.word(before), self.word(at)) {
                return two_for_two;
            }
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
        // "In front of the shed, no, behind the shed".
        if let Some(opening) = self.says_where(at) {
            let end = self.stretch(at);
            let same = (cue.start + at + opening)
                .checked_sub(end)
                .filter(|&k| k > place.start && k < cue.start)?;
            let from = (same.saturating_sub(3).max(place.start + 1)..same)
                .find(|&k| self.says_where(k).is_some_and(|len| k + len == same))?;
            let swapped = self.says_the_same(same..cue.start, at + opening..end);
            return swapped.then_some(Fix {
                old: from..cue.start,
                between: cue.start..cue.start,
                new: at..end,
                it: None,
            });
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
        let mut last = cue.start - 1;
        // "They are viewers by default, no, editors": the default is not what is corrected.
        let set = last > place.start + 1
            && !self.stops(last - 1)
            && is_a_set_phrase(self.word(last - 1), self.word(last));
        let new = self.word(at);
        if set {
            last -= 2;
            // "They open on demand, no, request": there is no other thing it could stand for.
            let old = self.word(last);
            let is_a_verb = is_plain_verb(old)
                || AMBIGUOUS_VERBS.contains(&old)
                || (last > 0 && SUBJECTS.contains(&self.word(last - 1)));
            if !are_opposites_or_colors(old, new)
                && (is_a_verb || names_no_thing(new) || is_a_set_phrase(self.word(last + 1), new))
            {
                return None;
            }
        }
        // "It is free on the web, no, paid": the word it is set against stands further back, and
        // the last word is not what is corrected.
        let against: Vec<usize> = (place.start..last)
            .filter(|&k| are_opposites_or_colors(self.word(k), new))
            .collect();
        if !against.is_empty() && !are_opposites_or_colors(self.word(last), new) {
            let [k] = against[..] else {
                return None;
            };
            // "Is it hot in there, no, cold" asks and answers, and "up to the roof" is one.
            let swaps = cue.force == Force::Strong
                && self.stops(at)
                && !place.crosses
                && !is_auxiliary(self.word(place.start))
                && !is_particle(new)
                && !self.stops(k)
                && self.is_a_tail(k + 1..cue.start)
                && self.describes(k)
                && !is_negated(self.word(k.saturating_sub(1)));
            return swaps.then_some(Fix {
                old: k..k + 1,
                between: k + 1..cue.start,
                new: at..at + 1,
                it: None,
            });
        }
        let old = self.word(last);
        let alike = are_opposites_or_colors(old, new);
        // "Make it red. No wait, orange." Of two sentences only a plain swap is sure, and with a
        // lone "no" only after an order: "I heard it is free. No, paid." says that it is not.
        let across = place.crosses
            && !(alike
                && cue.force == Force::Strong
                && self.stops(at)
                && (!cue.only_no || self.is_an_order(place.start)));
        if cue.force == Force::Low
            || cue.wants_a_number
            || across
            || last == place.start
            || self.stops(last - 1)
            || (set && self.stops(last))
            || old == new
        {
            return None;
        }
        // "They get mails about updates by plan, no, invoices": many of something are said in the
        // place of many.
        let many = |k: usize| {
            let word = self.word(k);
            word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") && self.is_content(k)
        };
        // "Rounded corners, no, square" and "a wooden table, no, round": the new word is said for the
        // first of the two, and "rounded square" is neither.
        let describes = |word: &str| {
            is_a_color(word)
                || is_quality(word)
                || says_a_state(word)
                || is_a_shape(word)
                || (word.len() > 4 && word.ends_with("ed"))
        };
        if !alike && describes(self.word(last - 1)) && (describes(new) || (many(last) && !many(at)))
        {
            return None;
        }
        if !alike
            && many(at)
            && !many(last)
            && is_preposition(self.word(last - 1))
            && (place.start..last - 1).any(many)
        {
            return None;
        }
        // "Off, no, on the table" says where. "Turn it off, no, on" does not.
        let the_other_way = alike && is_particle(old) && is_particle(new) && self.stops(at);
        // "Salty, I mean sweet" corrects, "good, I mean, great" goes on.
        if self.says_where(at).is_some() && !the_other_way {
            return None;
        }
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
            && !is_particle(old)
            && is_ly_adverb(old) == is_ly_adverb(new)
            && is_ing_form(old) == is_ing_form(new)
            && (alike || !(self.has_a_verb(last) || self.has_a_verb(at)))
            && self.name(at).is_none();
        // "Go to the shop, no, back to the house" and "no, look in the cellar" say more than one
        // word, so a preposition may follow only where the two are of one small set.
        let ends = self.stops(at)
            || (alike && is_preposition(self.word(at + 1)))
            || matches!(self.word(at + 1), "and" | "but" | "so" | "because");
        // "In the garage, no, upstairs", "take the bus, no, walk".
        let after_an_opener = points(self.word(last - 1)) || is_preposition(self.word(last - 1));
        let no_noun = after_an_opener
            && (names_no_thing(new)
                || is_plain_verb(new)
                || IMPERATIVE_STARTERS.contains(&new)
                // "Free on the web, no, paid".
                || (points(self.word(last - 1))
                    && (is_quality(new) || new.ends_with("ed") || says_a_state(new))));
        if !alike && (no_noun || self.another_may_be_meant(place, last)) {
            return None;
        }
        // "He left, no, stayed" would be fine. "It rained, no, people left" has a subject.
        (sure && (the_other_way || (fits && ends))).then_some(Fix {
            old: last..last + 1,
            between: last + 1..cue.start,
            new: at..at + 1,
            it: None,
        })
    }

    /// "Viewers by default, no, editors", "blue on hover, no, green": what the one new word stands
    /// for may be the last word or the one the last phrase was said about.
    fn another_may_be_meant(&self, place: &Place<'_>, last: usize) -> bool {
        let phrase = last - usize::from(points(self.word(last - 1)));
        let Some(before) = phrase.checked_sub(2).filter(|&k| k >= place.start) else {
            return false;
        };
        let word = self.word(before);
        let is_a_verb =
            self.has_a_verb(before) || is_plain_verb(word) || opens_with_a_verb(word, Some("the"));
        is_preposition(self.word(phrase - 1)) && self.is_content(before) && !is_a_verb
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
        // "We should repaint it, delete that, we should clean it first".
        if cue.erases == Erases::Perhaps && !(more && self.is_said_anew(whole, cue.end)) {
            return None;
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

    /// The sentence at `other` is the one at `one` once more: the same person and verb, or the same
    /// order. "There's an old helper. Delete that. There's a new one" and "you may get a letter.
    /// Ignore that. You have paid" only open with the same word.
    fn is_said_anew(&self, one: usize, other: usize) -> bool {
        let first = self.word(one);
        if first.is_empty() || first != self.word(other) {
            return false;
        }
        let orders = |k: usize| {
            self.is_an_order(k)
                || (self.is_content(k) && !puts_in_order(first) && is_number(self.next(k)))
        };
        if orders(one) && orders(other) {
            return true;
        }
        let who = first.split('\'').next().unwrap_or(first);
        if !matches!(who, "i" | "we" | "he" | "she" | "they" | "let") {
            return false;
        }
        // "I see a warning. Ignore that. I see another one": what is seen is there.
        let finds = |word: &str| {
            matches!(
                word,
                "see"
                    | "saw"
                    | "have"
                    | "had"
                    | "got"
                    | "get"
                    | "find"
                    | "found"
                    | "notice"
                    | "noticed"
                    | "spotted"
                    | "added"
                    | "made"
                    | "wrote"
            )
        };
        let end = |from: usize| self.stretch(from).min(from + PHRASE);
        let verb = |k: usize| {
            let word = self.word(k);
            is_auxiliary(word) || is_plain_verb(word) || opens_with_a_verb(word, Some("the"))
        };
        let verbs = |from: usize| (from + 1..end(from)).filter(move |&k| k == from + 1 || verb(k));
        !verbs(one).any(|k| finds(self.word(k)))
            && (is_subject_contraction(first)
                || verbs(one).any(|k| {
                    verbs(other).any(|m| word_stem(self.word(m)) == word_stem(self.word(k)))
                }))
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
            let order = opener > from && self.is_an_order(opener);
            if from == whole || order || self.opens_a_new_clause(opener) {
                // "Buy milk, eggs, scratch that": the last one, or all of them?
                return (items == 0).then_some(from);
            }
            items += 1;
            to = from;
        }
        None
    }
}

/// The phrase before a cue that the one after it corrects.
enum Which {
    /// The one that opens here and ends at the cue.
    This(usize),
    /// One with words after it that stay.
    Before(Fix),
    Unclear,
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

/// Words before an order that say when it is meant: "first the docs" has no verb.
fn puts_in_order(word: &str) -> bool {
    is_relative_day(word)
        || matches!(
            word,
            "first"
                | "second"
                | "third"
                | "then"
                | "next"
                | "last"
                | "later"
                | "now"
                | "also"
                | "maybe"
                | "perhaps"
                | "finally"
                | "afterwards"
                | "instead"
                | "only"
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

/// Words that say how, when or where, or nothing at all, and never which thing.
fn names_no_thing(word: &str) -> bool {
    matches!(
        word,
        "only"
            | "back"
            | "right"
            | "straight"
            | "ahead"
            | "forward"
            | "away"
            | "home"
            | "upstairs"
            | "downstairs"
            | "outdoors"
            | "indoors"
            | "abroad"
            | "online"
            | "offline"
            | "nowhere"
            | "somewhere"
            | "elsewhere"
            | "everywhere"
            | "anywhere"
            | "later"
            | "sooner"
            | "soon"
            | "early"
            | "late"
            | "already"
            | "always"
            | "sometimes"
            | "often"
            | "usually"
            | "probably"
            | "perhaps"
            | "instead"
            | "together"
            | "alone"
            | "once"
            | "twice"
            | "ago"
            | "better"
            | "rather"
            | "anyway"
            | "whatever"
            | "nevermind"
            | "typo"
            | "gotta"
            | "gonna"
            | "wanna"
            | "gimme"
            | "lemme"
            | "dunno"
            | "lol"
            | "haha"
            | "yep"
            | "yup"
            | "nah"
            | "damn"
            | "cheers"
    )
}

fn is_a_color(word: &str) -> bool {
    PAIRS[0].contains(&word)
}

/// The first set is the colors.
const PAIRS: &[&[&str]] = &[
    &[
        "red", "blue", "green", "yellow", "black", "white", "gray", "grey", "brown", "pink",
        "purple", "orange", "beige", "silver", "gold",
    ],
    &["left", "right", "straight"],
    &["up", "down"],
    &["upstairs", "downstairs"],
    &["inside", "outside"],
    &["early", "late"],
    &["on", "off"],
    &["in", "out"],
    &["top", "bottom"],
    &["front", "back"],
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
    &["free", "paid"],
    &["public", "private", "shared"],
    &["enabled", "disabled"],
    &["visible", "hidden"],
    &["required", "optional"],
];

/// Two words of one small set, of which only one can be meant.
fn are_opposites_or_colors(one: &str, other: &str) -> bool {
    PAIRS
        .iter()
        .any(|set| set.contains(&one) && set.contains(&other))
}

/// An order that brings something to another place.
fn moves(word: &str) -> bool {
    matches!(word, "put" | "move" | "place" | "set")
}

/// An order that leaves it where it is.
fn stays(word: &str) -> bool {
    matches!(word, "leave" | "keep")
}

/// An order by which something is there.
fn keeps(word: &str) -> bool {
    matches!(word, "show" | "keep" | "leave" | "enable" | "include")
}

/// An order by which it is not.
fn drops(word: &str) -> bool {
    matches!(
        word,
        "hide" | "remove" | "delete" | "drop" | "disable" | "skip" | "archive"
    )
}

/// What something can be made: "make the title bigger", "keep the row visible".
fn says_a_state(word: &str) -> bool {
    is_quality(word)
        || is_a_color(word)
        || matches!(
            word,
            "bigger"
                | "smaller"
                | "larger"
                | "higher"
                | "lower"
                | "longer"
                | "shorter"
                | "faster"
                | "slower"
                | "wider"
                | "narrower"
                | "darker"
                | "lighter"
                | "thicker"
                | "thinner"
                | "taller"
                | "brighter"
                | "bolder"
                | "simpler"
                | "easier"
                | "bold"
                | "italic"
                | "visible"
                | "hidden"
                | "public"
                | "private"
                | "optional"
                | "required"
                | "paid"
                | "free"
                | "clickable"
                | "sticky"
                | "round"
                | "transparent"
        )
}

/// What a corner, a table or a button can be, said like a thing.
fn is_a_shape(word: &str) -> bool {
    matches!(
        word,
        "round" | "square" | "oval" | "flat" | "circular" | "rectangular" | "wooden" | "plastic"
    )
}

/// "By default", "for now": it says how the whole sentence is meant, and no other word could take
/// the place of its second one, as "machine" could in "by hand".
fn is_a_set_phrase(one: &str, two: &str) -> bool {
    matches!(
        (one, two),
        ("by", "default")
            | ("for", "now" | "example" | "sure" | "once")
            | ("at", "first" | "least" | "most" | "once" | "all" | "last")
            | ("in", "general" | "particular")
            | ("as", "well" | "usual")
    )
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
