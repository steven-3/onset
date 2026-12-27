//! What a cue says when it takes nothing back. "No" answers, refuses and agrees with a denial,
//! "sorry" excuses, "or" offers a choice. Where one of these fits as well as a correction does,
//! the words stay: a correction left in the text is seen, a word that is gone is not.

use super::cues::{Cue, Erases, Force};
use super::things::{Thing, is_number, is_preposition, is_sign};
use super::{Said, joins, points, puts_in_order};
use crate::fillers::commas::is_auxiliary;
use crate::fillers::{is_negated, is_subject_contraction, subject_root};

/// Words that answer. "No" is one too, and counted apart.
fn agrees(word: &str) -> bool {
    matches!(word, "yes" | "yeah" | "yep" | "yup" | "nope")
}

/// After these the sentence says what someone else said, thought or wanted to know.
fn reports(word: &str) -> bool {
    matches!(
        word,
        "ask"
            | "asks"
            | "asked"
            | "say"
            | "says"
            | "said"
            | "tells"
            | "told"
            | "claims"
            | "claimed"
            | "thinks"
            | "thought"
            | "believes"
            | "wonder"
            | "wonders"
            | "wondered"
            | "wondering"
            | "heard"
            | "wrote"
            | "writes"
            | "mentioned"
            | "reads"
    )
}

impl Said<'_, '_> {
    /// The end of the sentence `at` stands in: after its last word.
    fn end_of_sentence(&self, at: usize) -> usize {
        (at..self.tokens.len())
            .find(|&k| {
                self.ends(k)
                    || self
                        .tokens
                        .get(k + 1)
                        .is_some_and(super::Token::has_newline_before)
            })
            .map_or(self.tokens.len(), |k| k + 1)
    }

    /// The words that belong together before the cue: from the last stop on.
    fn last_chunk(&self, cue: &Cue, whole: usize) -> usize {
        (whole + 1..cue.start)
            .rev()
            .find(|&k| self.stops(k - 1))
            .unwrap_or(whole)
    }

    /// The cue may say something else than "that was wrong", in the sentence that starts at
    /// `whole`.
    pub(super) fn is_in_doubt(&self, cue: &Cue, whole: usize) -> bool {
        if cue.erases > Erases::Nothing {
            return false;
        }
        (cue.only_no && self.no_answers(cue, whole))
            || (cue.alone && self.denied_before(cue, whole))
            || self.leaves_it_open(cue, whole)
            || (cue.only_i_mean && self.explains_a_word(cue, whole))
            || self.orders_to_wait(cue, whole)
            // "It says five of five, make that four of five": an order about what it says.
            || (cue.wants_a_number
                && (whole..cue.start).any(|k| matches!(self.word(k), "says" | "reads" | "shows")))
    }

    /// "For the phone, yes, for the tablet, no, for the desk, later."
    fn no_answers(&self, cue: &Cue, whole: usize) -> bool {
        // "The second one, no. The third one is fine."
        if self.ends(cue.end - 1) {
            return true;
        }
        let end = self.end_of_sentence(cue.end);
        let next = if end < self.tokens.len() {
            self.end_of_sentence(end)
        } else {
            end
        };
        let before = whole
            .checked_sub(1)
            .map_or(whole, |last| self.sentence(last));
        // Someone answers around it. "Yes, let's meet on Monday" only agrees.
        let answered = (before..next).any(|k| {
            let opens = self.starts_a_sentence(k) && k <= cue.start && !self.ends(k);
            (agrees(self.word(k)) && !opens && !(cue.start..cue.end).contains(&k))
                || (self.word(k) == "no" && k > cue.end && self.ends(k))
        });
        if answered {
            return true;
        }
        // A name for what is judged, and the next one with what is said of it: "the menu, no,
        // the footer jumps".
        let chunk = self.last_chunk(cue, whole);
        // "Flights from Oslo to, no, from Bergen" broke off, and nobody judges half a phrase.
        let last = self.word(cue.start - 1);
        let opens = (chunk..cue.start)
            .find(|&k| !(joins(self.word(k)) || matches!(self.word(k), "please" | "just" | "also")))
            .unwrap_or(chunk);
        let says_nothing = !is_sign(self.word(cue.end))
            && !(is_preposition(last) || points(last))
            && !(chunk..cue.start).any(|k| self.has_a_verb(k))
            && !self.is_an_order(opens);
        // What follows "because" and "when" is said of both.
        let stop = (cue.end..end)
            .find(|&k| matches!(self.word(k), "so" | "because" | "if" | "when" | "which"))
            .unwrap_or(end);
        let new = self.stretch(cue.end).min(stop);
        // "The bread, no, the butter tastes odd" says more of the one than of the other.
        let more = new > cue.end + (cue.start - chunk) + 1 && !is_number(self.word(cue.start - 1));
        let goes_on = (says_nothing && more)
            || self.may_be_a_clause(cue.end..new)
            || (cue.end..stop).any(|k| self.has_a_verb(k));
        // Without a pause after it "no" is a word of the sentence: "no Sunday trips", "the second
        // one no the third one is fine".
        goes_on
            && (says_nothing || {
                !cue.paused_after
                    && (cue.end..stop)
                        .take_while(|&k| !matches!(self.word(k), "and" | "but"))
                        .any(|k| self.has_a_verb(k))
            })
    }

    /// "No seats for Friday, sorry, only for Sunday", "we don't deliver on Monday, no, on
    /// Tuesday": the new version may be what is so, and not what is not.
    fn denied_before(&self, cue: &Cue, whole: usize) -> bool {
        let denies = |word: &str| {
            is_negated(word)
                || matches!(
                    word,
                    "none" | "nobody" | "nothing" | "nowhere" | "neither" | "nor" | "without"
                )
        };
        (whole..cue.start).any(|k| denies(self.word(k)))
            && !(cue.end..self.stretch(cue.end)).any(|k| denies(self.word(k)))
    }

    /// "By date, or actually by name, whatever is easier", "is it a lamp or rather a light?"
    fn leaves_it_open(&self, cue: &Cue, whole: usize) -> bool {
        let end = self.end_of_sentence(cue.end);
        let either = (whole..cue.start).chain(cue.end..end).any(|k| {
            matches!(
                self.word(k),
                "whatever" | "whichever" | "either" | "whether"
            )
        });
        let asks = self.asks(whole)
            || end
                .checked_sub(1)
                .and_then(|last| self.tokens.get(last))
                .is_some_and(|tok| tok.terminal_punct() == Some('?'));
        // "Ask Jon, or actually, ask Kim" gives another order.
        let doubtful = if cue.force < Force::Strong {
            !self.is_an_order(cue.end)
        } else {
            !cue.paused_before && asks
        };
        either || (cue.offers && doubtful)
    }

    /// "If it rings, wait. If it rings twice, answer": what to do then, and no announcement.
    fn orders_to_wait(&self, cue: &Cue, whole: usize) -> bool {
        let opens = whole + usize::from(matches!(self.word(whole), "and" | "but" | "so"));
        cue.alone
            && self.ends(cue.end - 1)
            && matches!(self.word(cue.start), "wait" | "hold" | "hang")
            && matches!(
                self.word(opens),
                "if" | "when" | "whenever" | "once" | "until" | "unless" | "before" | "after"
            )
    }

    /// "By lunch I mean noon", "with the big one I mean the van": nothing is said yet but the
    /// word that is explained.
    fn explains_a_word(&self, cue: &Cue, whole: usize) -> bool {
        !cue.paused_before
            && is_preposition(self.word(whole))
            && !(whole..cue.start).any(|k| self.has_a_verb(k))
    }

    /// The clause at `at` asks: "is it", "did you", "can the shop".
    pub(super) fn asks(&self, at: usize) -> bool {
        let at = at + usize::from(joins(self.word(at)));
        let next = self.next(at);
        is_auxiliary(self.word(at))
            && (subject_root(next).is_some() || points(next) || next == "that")
    }

    /// The clause at `new` answers the one at `old` or says something against it, and does not
    /// stand in its place.
    pub(super) fn talks_back(&self, cue: &Cue, whole: usize, old: usize, new: usize) -> bool {
        if cue.erases > Erases::Nothing {
            return false;
        }
        // "Is it Monday already, no, it's Sunday."
        let states = is_subject_contraction(self.word(new))
            || matches!(self.word(new), "that's")
            || (subject_root(self.word(new)).is_some() && is_auxiliary(self.next(new)));
        if states && self.asks(whole) {
            return true;
        }
        if !cue.only_no {
            return false;
        }
        // "Did you lock the door, no, did you close the window".
        if self.asks(old) && self.asks(new) {
            return true;
        }
        // "You asked if it's free, no, it's rented", "he says it's his, no, it's mine".
        let wants_to_know =
            |k: usize| self.word(k) == "know" && matches!(self.next(k), "if" | "whether");
        if old > whole && (whole..old).any(|k| reports(self.word(k)) || wants_to_know(k)) {
            return true;
        }
        // "I like the header, the footer, no, I like the menu": which of them?
        !puts_in_order(self.word(new)) && (old..cue.start - 1).any(|k| self.stops(k))
    }

    /// "No" right before a day or a number says that there is none: "no Sunday trips", "no two of
    /// them". Only what the old one could stand in for as well is a correction.
    pub(super) fn denies_the_new_one(&self, cue: &Cue, old: &Thing, new: &Thing) -> bool {
        if !cue.only_no || cue.paused_after || self.stops(new.end - 1) {
            return false;
        }
        let next = self.word(new.end);
        let counted = new.is_a_plain_number()
            && (old.end == cue.start || self.word(old.end) == next)
            && !is_preposition(next);
        let of = next == "of" && self.word(old.end) != "of" && old.end < cue.start;
        !counted && (of || !(is_preposition(next) || joins(next) || is_number(next)))
    }
}
