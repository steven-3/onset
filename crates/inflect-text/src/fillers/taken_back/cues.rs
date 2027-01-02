//! The words that take back what was said: "no wait", "I mean", "scratch that". Each of them says
//! something else far more often, so a cue is one only where the speaker stopped before it.

use super::Said;
use super::things::is_sign;
use crate::fillers::MODALS;
use crate::fillers::like::is_ly_adverb;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Force {
    /// "Actually" also stresses, and adds a detail.
    Low,
    /// "Sorry", "wait" and "I mean" also excuse, stop and explain.
    Medium,
    /// "No", "make that", "or rather".
    Strong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Erases {
    Nothing,
    /// "Delete that" may be an order about a file.
    Perhaps,
    Surely,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Cue {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) force: Force,
    pub(super) erases: Erases,
    /// "Let me rephrase": the new version follows.
    pub(super) rephrases: bool,
    /// The speaker stopped before it.
    pub(super) paused_before: bool,
    /// And after it.
    pub(super) paused_after: bool,
    /// "No" and nothing else, which also answers a question.
    pub(super) only_no: bool,
    pub(super) only_i_mean: bool,
    /// "Make that": a number follows.
    pub(super) wants_a_number: bool,
    /// One announcement and no second one: "no", and not "no wait".
    pub(super) alone: bool,
    /// "Or actually", "or rather" may name what else would do.
    pub(super) offers: bool,
}

/// One announcement: how many words, and what they weigh.
struct Atom {
    len: usize,
    force: Force,
    erases: Erases,
    rephrases: bool,
}

const fn atom(len: usize, force: Force) -> Atom {
    Atom {
        len,
        force,
        erases: Erases::Nothing,
        rephrases: false,
    }
}

const fn eraser(len: usize, erases: Erases) -> Atom {
    Atom {
        len,
        force: Force::Strong,
        erases,
        rephrases: false,
    }
}

/// Cheap: whether `word` opens any cue but "or" and "oh", which open one with another word only.
pub(super) fn may_open(word: &str) -> bool {
    matches!(
        word,
        "no" | "nope"
            | "wait"
            | "sorry"
            | "mean"
            | "meant"
            | "actually"
            | "rather"
            | "scratch"
            | "strike"
            | "delete"
            | "forget"
            | "ignore"
            | "disregard"
            | "never"
            | "rephrase"
            | "restate"
            | "correct"
            | "differently"
            | "correction"
            | "hold"
            | "hang"
            | "oops"
            | "whoops"
            | "excuse"
            | "mistake"
            | "bad"
            | "make"
            | "again"
            | "over"
    )
}

impl Said<'_, '_> {
    /// The announcement that starts at `at`.
    pub(super) fn cue(&self, at: usize) -> Option<Cue> {
        let before = at.checked_sub(1)?;
        if self.tokens[at].protected
            || self.tokens[before].protected
            || self.tokens[at].leading.contains('(')
            || self.tokens[at].has_newline_before()
        {
            return None;
        }
        // "Dash dash no dash cache": the name of an option.
        if is_sign(self.word(before)) {
            return None;
        }
        let paused_before = self.stops(before);
        // "He said, no, Tuesday", "the cook was like, scratch that".
        if !self.ends(before)
            && (speaks(self.word(before)) || (!paused_before && waits(self.word(before))))
        {
            return None;
        }
        // "We should probably wait, no rush": what the sentence says, and no cue.
        if !paused_before && self.word(at) == "wait" && self.leads_to_a_verb(before) {
            return None;
        }
        let mut end = at;
        let mut cue: Option<Cue> = None;
        let mut count = 0;
        loop {
            // "Oh", "well" and "or" lead to one.
            let mut from = end;
            while matches!(self.word(from), "oh" | "or" | "well" | "yeah" | "okay")
                && from < end + 2
                && self.goes_on(from)
            {
                from += 1;
            }
            let Some(found) = self.atom(from) else {
                break;
            };
            let stop = from + found.len;
            let within =
                (end..stop - 1).all(|k| !self.ends(k) && !self.tokens[k + 1].has_newline_before());
            if !within || (at..stop).any(|k| self.tokens[k].protected) {
                break;
            }
            // "On Monday or, actually, on Tuesday" names both.
            let both = end == at && !paused_before && self.word(at) == "or" && self.stops(at);
            if both && found.force < Force::Strong {
                return None;
            }
            let or = (end..from).any(|k| self.word(k) == "or") && found.force >= Force::Low;
            let force = if or && self.word(from) != "is" && self.word(from) != "was" {
                found.force.max(Force::Medium)
            } else {
                found.force
            };
            count += 1;
            let last = cue.take();
            cue = Some(Cue {
                start: at,
                end: stop,
                force: last.map_or(force, |cue: Cue| {
                    let both = cue.force.max(force);
                    // "Oh wait, sorry" is no excuse.
                    if both == Force::Medium {
                        Force::Strong
                    } else {
                        both
                    }
                }),
                erases: last.map_or(found.erases, |cue: Cue| {
                    let both = cue.erases.max(found.erases);
                    if both == Erases::Perhaps {
                        Erases::Surely
                    } else {
                        both
                    }
                }),
                rephrases: found.rephrases || last.is_some_and(|cue: Cue| cue.rephrases),
                paused_before,
                paused_after: self.stops(stop - 1),
                // "Or no" and "oh no" answer nothing. "Snow or no snow" does not correct.
                only_no: count == 1
                    && matches!(self.word(from), "no" | "nope")
                    && !((paused_before || self.stops(stop - 1))
                        && (at..from).any(|k| matches!(self.word(k), "or" | "oh"))),
                only_i_mean: count == 1 && self.word(from) == "i",
                wants_a_number: count == 1 && self.word(from) == "make",
                alone: count == 1,
                offers: count == 1
                    && self.word(at) == "or"
                    && matches!(self.word(stop - 1), "actually" | "rather"),
            });
            end = stop;
            if self
                .tokens
                .get(end)
                .is_none_or(|tok| tok.has_newline_before())
            {
                break;
            }
        }
        let mut cue = cue?;
        if self.word(cue.end) == "wait" && self.says_to_wait(cue.end) {
            return None;
        }
        // "No, you know what, show all of it".
        let said = |k: usize, words: &[&str]| {
            words
                .iter()
                .enumerate()
                .all(|(n, w)| self.word(k + n) == *w)
        };
        if cue.paused_after
            && !self.ends(cue.end - 1)
            && said(cue.end, &["you", "know", "what"])
            && self.stops(cue.end + 2)
            && cue.end + 3 < self.tokens.len()
        {
            cue.end += 3;
        }
        // "Oh no, my God, the whole stadium went silent": a shock, and nothing takes the place of anything.
        if self.word(cue.end) == "my"
            && matches!(self.word(cue.end + 1), "god" | "goodness" | "gosh" | "lord")
        {
            return None;
        }
        // "On Monday, or no, better on Tuesday" says which one is right with one word more.
        let sets_apart = matches!(self.word(cue.end), "rather" | "better")
            && self.goes_on(cue.end - 1)
            && !self.stops(cue.end)
            && cue.force == Force::Strong
            && self.thing_or_phrase(cue.end + 1);
        cue.end += usize::from(sets_apart);
        // "He can wait. Never mind that."
        if !cue.paused_before && self.ends(cue.end - 1) {
            return None;
        }
        self.is_meant_as_one(&cue).then_some(cue)
    }

    /// "Should", "can" or "to" stands at `at`, or before the adverbs that end there.
    fn leads_to_a_verb(&self, at: usize) -> bool {
        let adverb = |word: &str| {
            is_ly_adverb(word)
                || matches!(
                    word,
                    "just" | "also" | "still" | "even" | "always" | "maybe" | "rather" | "well"
                )
        };
        let Some(lead) = (0..=at).rev().take(4).find(|&k| !adverb(self.word(k))) else {
            return false;
        };
        let word = self.word(lead);
        (lead..at).all(|k| !self.stops(k))
            && (MODALS.contains(&word)
                || word.ends_with("'ll")
                || matches!(
                    word,
                    "to" | "let's"
                        | "please"
                        | "may"
                        | "i'd"
                        | "we'd"
                        // Not "it" and "you": "I'll call you wait no".
                        | "i"
                        | "we"
                        | "they"
                ))
    }

    /// "On Tuesday", "at four", "nine": what can stand in the place of something said before.
    fn thing_or_phrase(&self, at: usize) -> bool {
        super::things::is_preposition(self.word(at)) || self.thing(at).is_some()
    }

    /// What follows a cue without a pause may be part of it: "sorry about", "wait until", "no one".
    fn is_meant_as_one(&self, cue: &Cue) -> bool {
        if cue.paused_after {
            return true;
        }
        let next = self.word(cue.end);
        match self.word(cue.end - 1) {
            "no" => !matches!(
                next,
                "one"
                    | "matter"
                    | "longer"
                    | "more"
                    | "way"
                    // "It can wait, no rush" denies the rush.
                    | "rush"
                    | "hurry"
                    | "pressure"
                    | "stress"
                    | "worries"
                    | "worry"
                    | "need"
                    | "problem"
                    | "problems"
                    | "trouble"
                    | "doubt"
                    | "idea"
                    | "clue"
                    | "kidding"
                    | "joke"
                    | "offense"
                    | "harm"
                    | "point"
                    | "reason"
                    | "big"
                    | "thanks"
                    | "thank"
            ),
            "sorry" => !matches!(
                next,
                "about" | "for" | "to" | "that" | "if" | "but" | "i" | "i'm" | "we" | "you" | "it"
            ),
            "wait" => !matches!(
                next,
                "until"
                    | "till"
                    | "for"
                    | "to"
                    | "a"
                    | "an"
                    | "and"
                    | "here"
                    | "there"
                    | "while"
                    | "longer"
                    | "in"
                    | "outside"
                    | "inside"
                    | "what"
                    | "is"
                    | "why"
            ),
            "mean" => !matches!(next, "it" | "that" | "to" | "what" | "well" | "business"),
            "correction" | "mistake" | "bad" | "me" | "oops" | "whoops" | "on" | "sec"
            | "second" | "minute" | "moment" => false,
            // "Scratch that itch", "delete that row".
            _ if cue.erases > Erases::Nothing => {
                self.opens_a_new_clause(cue.end) || super::things::is_preposition(next)
            }
            _ => true,
        }
    }

    /// "No, wait at the mill", "no, wait two minutes": an order. A speaker who corrects stops after
    /// the "wait" as well, or says "no wait" in one breath.
    fn says_to_wait(&self, at: usize) -> bool {
        let apart = at > 0 && self.stops(at - 1) && !self.stops(at);
        let a_place = matches!(
            self.word(at + 1),
            "at" | "by" | "near" | "behind" | "beside" | "under" | "with" | "on"
        ) && matches!(
            self.word(at + 2),
            "the"
                | "a"
                | "an"
                | "my"
                | "your"
                | "our"
                | "his"
                | "her"
                | "their"
                | "this"
                | "that"
                | "me"
                | "us"
        );
        let how_long = (at + 2..at + 5)
            .take_while(|&k| !self.stops(k - 1))
            .any(|k| {
                let unit = self.word(k).trim_end_matches('s');
                matches!(
                    unit,
                    "second" | "minute" | "hour" | "day" | "week" | "month" | "year"
                )
            });
        apart && (a_place || how_long)
    }

    /// "I like it, hold on" and the like hold one cue each.
    fn atom(&self, at: usize) -> Option<Atom> {
        use Erases::{Perhaps, Surely};
        let word = |k: usize| self.word(at + k);
        let any = |k: usize, words: &[&str]| words.contains(&word(k));
        Some(match word(0) {
            "no" | "nope" => atom(1, Force::Strong),
            "or" if word(1) == "rather" => atom(2, Force::Strong),
            "rather" if at > 0 && self.word(at - 1) == "or" => atom(1, Force::Strong),
            "is" | "was"
                if at > 0 && self.word(at - 1) == "or" && word(1) == "it" && self.stops(at + 1) =>
            {
                atom(2, Force::Medium)
            }
            "i" if word(1) == "meant" && !any(2, &["to", "it", "that", "what"]) => {
                atom(2, Force::Strong)
            }
            "i" if word(1) == "mean" => atom(2, Force::Medium),
            "make" if word(1) == "that" && at > 0 && self.stops(at - 1) => atom(2, Force::Strong),
            "correction" => atom(1, Force::Strong),
            "wait" if self.says_to_wait(at) => return None,
            "sorry" | "wait" | "oops" | "whoops" => atom(1, Force::Medium),
            "hold" | "hang" if word(1) == "on" => {
                let a_second = matches!(word(2), "a")
                    && matches!(word(3), "sec" | "second" | "minute" | "moment");
                atom(if a_second { 4 } else { 2 }, Force::Medium)
            }
            "excuse" if word(1) == "me" => atom(2, Force::Medium),
            "my" if any(1, &["bad", "mistake"]) => atom(2, Force::Medium),
            "actually" => atom(1, Force::Low),
            "scratch" | "strike" if word(1) == "that" => eraser(2 + self.last_part(at + 2), Surely),
            "delete" | "forget" | "ignore" | "disregard" => {
                let last = self.last_part(at + 2);
                let said = match (word(1), word(2), word(3), word(4)) {
                    ("what", "i", "just", "said") => 5,
                    ("what", "i", "said", _) | ("that", "i", "said", _) => 4,
                    ("i", "said", "that", _) => 4,
                    _ => 0,
                };
                if said > 0 && self.stops(at + said - 1) {
                    eraser(said, Surely)
                } else if word(1) == "that" && last > 0 {
                    eraser(2 + last, Surely)
                } else if word(1) == "that" {
                    eraser(2, Perhaps)
                } else if word(1) == "the" && last > 0 {
                    eraser(2 + last, Surely)
                } else {
                    return None;
                }
            }
            "never" if word(1) == "mind" => {
                let last = self.last_part(at + 3);
                if any(2, &["that", "the"]) && last > 0 {
                    eraser(3 + last, Surely)
                } else if word(2) == "that" {
                    eraser(3, Perhaps)
                } else {
                    // Not "never mind the rain".
                    if !self.stops(at + 1) {
                        return None;
                    }
                    eraser(2, Perhaps)
                }
            }
            "let" if word(1) == "me" => {
                let len = match (word(2), word(3), word(4)) {
                    ("rephrase" | "restate" | "correct", "that" | "this" | "it" | "myself", _) => 4,
                    ("rephrase", _, _) => 3,
                    ("say" | "put", "that" | "it", "differently" | "again") => 5,
                    _ => return None,
                };
                if !self.stops(at + len - 1) {
                    return None;
                }
                Atom {
                    rephrases: true,
                    ..eraser(len, Surely)
                }
            }
            _ => return None,
        })
    }

    /// "Last part", "last sentence", "part" from `at` on.
    fn last_part(&self, at: usize) -> usize {
        if !self.goes_on(at - 1) {
            return 0;
        }
        let names = |k: usize| {
            matches!(
                self.word(k),
                "part" | "bit" | "sentence" | "thing" | "line" | "one" | "point"
            ) && self.stops(k)
        };
        match self.word(at) {
            "last" if names(at + 1) => 2,
            "part" | "bit" if names(at) => 1,
            _ => 0,
        }
    }
}

/// After these the words are someone's, or a plain "no".
fn speaks(word: &str) -> bool {
    matches!(
        word,
        "said"
            | "says"
            | "say"
            | "saying"
            | "like"
            | "goes"
            | "went"
            | "wrote"
            | "writes"
            | "answered"
            | "replied"
            | "shouted"
            | "asks"
            | "asked"
            | "think"
            | "thinks"
            | "told"
    )
}

/// After these a cue is the word the sentence waited for: "I'm sorry", "to wait".
fn waits(word: &str) -> bool {
    matches!(
        word,
        "i'm" | "be" | "don't" | "to" | "was" | "is" | "am" | "a" | "the" | "and" | "can't"
    )
}
