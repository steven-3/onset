//! A stretch the speaker gave up and said again another way: "into boxes, into smaller boxes",
//! "are you, do you", "it just they left". No phrase is listed. What shows it is the shape: the
//! first try stops at a word that waits for more, or the second opens as the first did and holds
//! all it said. A first try that says something of its own stays, and so does one that denies,
//! counts or limits something the second does not.

use super::commas::is_auxiliary;
use super::like::names_what_it_takes;
use super::restarts::{in_one_go, is_known_word, opens_a_clause};
use super::{
    IMPERATIVE_STARTERS, INTENSIFIERS, SUBJECTS, Token, is_function_stutter_word, is_ly_adverb,
    is_negated, is_plain_verb, is_sentence_start, is_subject_contraction, opens_with_a_verb,
    subject_root,
};
use crate::accept::word_stem;

/// The longest first try looked at, in words.
const LONGEST: usize = 9;
/// How much later than in the first try a word may come back in the second.
const LATER: usize = 4;

/// Runs on compacted tokens, so the word after another is the next token. Says whether it cut.
pub(super) fn remove_first_tries(tokens: &mut [Token<'_>], arena: &str) -> bool {
    let mut cut_any = false;
    let mut i = 0;
    while i + 1 < tokens.len() {
        let line = Line { tokens, arena };
        let first_try = line
            .first_try(i)
            .filter(|&end| line.may_go(i, end))
            .or_else(|| line.across_a_stop(i));
        match first_try {
            Some(end) => {
                let opens = is_sentence_start(tokens, i)
                    && (tokens[i].starts_uppercase() || tokens[i].transfer_cap);
                tokens[end].transfer_cap |= opens;
                tokens[end].gap_before = tokens[i].gap_before;
                for tok in &mut tokens[i..end] {
                    tok.removed = true;
                }
                cut_any = true;
                i = end;
            }
            None => i += 1,
        }
    }
    cut_any
}

struct Line<'t, 'a> {
    tokens: &'t [Token<'a>],
    arena: &'t str,
}

impl<'t> Line<'t, '_> {
    fn word(&self, at: usize) -> &'t str {
        self.tokens
            .get(at)
            .map_or("", |tok| tok.lower_str(self.arena))
    }

    /// The word after `at` when no mark stands between them.
    fn next(&self, at: usize) -> &'t str {
        match self.tokens.get(at) {
            Some(tok) if !tok.pauses() && !tok.ends_sentence() => self.word(at + 1),
            _ => "",
        }
    }

    /// Where the second try starts, when the words from `i` on are a first one.
    fn first_try(&self, i: usize) -> Option<usize> {
        self.half_a_word(i)
            .or_else(|| self.two_openers(i))
            .or_else(|| self.word_around_an_adverb(i))
            .or_else(|| self.subject_without_a_verb(i))
            .or_else(|| self.order_after_a_subject(i))
            .or_else(|| self.verb_before_its_pronoun(i))
            .or_else(|| self.is_twice(i))
            .or_else(|| self.another_subject(i))
            .or_else(|| self.given_up_opening(i))
            .or_else(|| self.opens_twice(i))
            .or_else(|| self.led_nowhere(i))
            .or_else(|| self.only_pointed(i))
            .or_else(|| {
                let first = self.word(i);
                (is_function_stutter_word(first) || matches!(first, "so" | "that"))
                    .then(|| self.said_again(i))
                    .flatten()
            })
    }

    /// Nothing in the way of a cut: quotes, line and sentence ends, or a word said on purpose.
    fn may_go(&self, from: usize, to: usize) -> bool {
        in_one_go(self.tokens, from, to)
            && !(from..to).any(|k| self.tokens[k].leading.contains('('))
    }

    /// The second try opens as the first did.
    fn said_again(&self, i: usize) -> Option<usize> {
        if self.word(i) == "a" && self.next(i) == "a" && self.is_a_letter(i) {
            return None;
        }
        let last = (i + LONGEST).min(self.tokens.len().saturating_sub(1));
        // The nearest one: "in the, in the box in the hall".
        (i + 1..last).find(|&m| in_one_go(self.tokens, i, m) && self.is_second_try(i, m))
    }

    fn is_second_try(&self, i: usize, m: usize) -> bool {
        let (first, again) = (self.word(i), self.word(m));
        let end = m - 1;
        let paused = self.tokens[end].pauses();
        // "Look at the at sign", "at the at rule".
        if again == "at"
            && matches!(
                self.next(m),
                "sign" | "signs" | "symbol" | "mention" | "mentions" | "rule" | "rules" | "handle"
            )
        {
            return false;
        }
        // A pause inside it: two parts of what was said, not one try.
        if (i..end).any(|k| self.tokens[k].pauses() || !self.tokens[k].trailing.is_empty())
            || !matches!(self.tokens[end].trailing, "" | "," | "—" | "–")
        {
            return false;
        }
        if first == again && self.opens_alike(i, m, paused) {
            return true;
        }
        if !paused {
            return false;
        }
        // "Are you, do you want": the question had its subject and no verb.
        if end == i + 1
            && is_auxiliary(first)
            && is_auxiliary(again)
            && !is_negated(first)
            && subject_root(self.word(end)).is_some()
            && self.word(end) == self.word(m + 1)
            && !self.next(m + 1).is_empty()
            && self.starts_a_clause(i)
        {
            return true;
        }
        // "I'm not sure they, I don't think they have": both tries lead to the same word.
        let same_person = subject_root(first).is_some_and(|who| subject_root(again) == Some(who));
        same_person
            && end > i
            && self.starts_a_clause(i)
            && (self.waits(end) || (self.word(end) == "to" && self.is_someone(end - 1)))
            && (i + 1..end).all(|k| self.is_light(k))
            && self.comes_back(end, m, end - i)
            && self.keeps_the_limits(i, m)
    }

    /// Both tries open with the same word.
    fn opens_alike(&self, i: usize, m: usize, paused: bool) -> bool {
        let first = self.word(i);
        let end = m - 1;
        let len = m - i;
        let same = (0..len)
            .take_while(|&k| self.word(i + k) == self.word(m + k))
            .count();
        // Said twice word for word: `repeats.rs` weighs that.
        if same == len || self.word(m + 1).is_empty() || !self.keeps_the_limits(i, m) {
            return false;
        }
        // "The bigger it is, the harder": and "as good as", "so do I, so do you".
        if matches!(
            first,
            "as" | "than" | "both" | "either" | "neither" | "nor" | "not"
        ) || self.answers(end)
            || self.compares(i)
        {
            return false;
        }
        // "My tools and all I have, and my car" adds one.
        if matches!(first, "and" | "or") && same < 2 && subject_root(self.word(i + 1)).is_none() {
            return false;
        }
        // "I'm not what I do, I am what I can do", "if they take it seriously, it may hurt": the
        // first words end a clause that is whole.
        let inside = self.relates(i)
            || (subject_root(first).is_some() && !self.starts_a_clause(i))
            || (is_auxiliary(self.word(end))
                && (i + 1..end).any(|k| asks_for(self.word(k)) || is_condition(self.word(k))));
        if inside && !opens_a_name(self.word(end)) {
            return false;
        }
        // "Why can't I, why do I": what is asked is whole without its verb.
        let held = self.holds_all(i, m);
        let waits = self.waits(end);
        // "To her and to him", "it stung him and he left": "and" joins two parts. Only a clause
        // that comes back whole was given up there.
        let held = held
            && (!(joins(self.word(end)) || is_condition(self.word(end)))
                || (self.starts_a_clause(i)
                    && subject_root(first).is_some()
                    && (i..end).all(|k| self.is_adverb(k) || self.comes_back(k, m, len))));
        let last = self.word(end);
        let same_shape = same >= 2 && !joins(last);
        // Without a pause only a word that cannot stand before the second try shows it, and only
        // close by: "because the because it's", not "what you mean when you say it".
        let breaks_off = opens_a_name(last)
            || (is_subject_contraction(last)
                && (joins(first) || is_condition(first) || self.is_adverb(i)));
        let heard = paused || (breaks_off && len <= same + 2);
        if waits && heard && len > 1 && (held || same_shape) && !self.is_whole_without(i, end) {
            return true;
        }
        if !paused {
            return false;
        }
        // "It just, it takes forever".
        if subject_root(first).is_some() && len > 1 && (i + 1..m).all(|k| self.is_adverb(k)) {
            return true;
        }
        // "So we can, so I can hang it": a helper verb stands where its verb should. "What it's
        // for, what it costs" is whole: "what" is what it takes.
        let asks = matches!(first, "what" | "where" | "who" | "how" | "which" | "why");
        // "Are you in, are you out?" asks twice.
        let other_way = {
            let last = (m..self.tokens.len())
                .find(|&k| !self.tokens[k].trailing.is_empty())
                .map_or("", |k| self.word(k));
            says_which_way(self.word(end)) && says_which_way(last)
        };
        // "The can" and "his will" are things.
        let is_a_thing = (i..end).next_back().is_some_and(|k| {
            let before = self.word(k);
            opens_a_name(before)
        });
        let left_hanging = !other_way
            && !is_a_thing
            && (is_auxiliary(self.word(end)) || leads_a_phrase(self.word(end)));
        if left_hanging && len > 1 && !asks {
            // "The meeting is over, the meeting notes are out": the verb has what it says.
            let whole = (subject_root(first).is_some()
                || (i + 1..end).any(|k| is_auxiliary(self.word(k))))
                // "It is, it just needs a push" answers.
                && !(i..m)
                    .filter(|&k| !self.is_adverb(k))
                    .all(|k| self.comes_back(k, m, len));
            // "If I can, if you can" are two conditions.
            let condition = is_condition(first);
            if held && !whole && !condition && !self.is_a_splice(i, m) {
                return true;
            }
        }
        // "Into issues, into smaller boxes".
        if leads_a_phrase(first) {
            return self.names_it_better(i, m);
        }
        // "Is the oven, is the big oven free": a question that names its subject only.
        is_auxiliary(first)
            && !is_negated(first)
            && self.starts_a_clause(i)
            && len == 3
            && (points(self.word(i + 1)) || owns(self.word(i + 1)))
            && (points(self.word(m + 1)) || owns(self.word(m + 1)))
            && self.comes_back(end, m, len)
    }

    /// A phrase and the same phrase with more in it. Not when the second opens a clause of its
    /// own: "check the logs, the old logs will tell you".
    fn names_it_better(&self, i: usize, m: usize) -> bool {
        let says_something = (i..m).any(|k| !is_function_stutter_word(self.word(k)));
        // "This is the third one, this third" holds a verb, and so does "at the gate wait for me,
        // at the next gate wait for me again".
        let is_phrase = (i..m).all(|k| {
            let word = self.word(k);
            let orders = k > i + 2 && opens_with_a_verb(word, Some("the"));
            !is_auxiliary(word) && subject_root(word).is_none() && !orders
        });
        let another = (m..(m + m - i + LATER).min(self.tokens.len())).any(|k| {
            let word = self.word(k);
            matches!(word, "next" | "other" | "another" | "second")
        }) && !(i..m)
            .any(|k| matches!(self.word(k), "next" | "other" | "another" | "second"));
        says_something
            && is_phrase
            && !another
            && self.holds_what_it_says(i, m)
            && self.is_named_at_once(i, m)
            && !self.is_an_item(i, m)
            && !self.is_a_splice(i, m)
    }

    /// "The door, the back door, the garage", "a pan, a small pan, and a lid": the second phrase
    /// stops, and another one of the same shape comes after it. Both are items of a list.
    fn is_an_item(&self, i: usize, m: usize) -> bool {
        // "In a week, in a month, in three months".
        let earlier = i > 0
            && self.tokens[i - 1].pauses()
            && (i.saturating_sub(LONGEST)..i)
                .rev()
                .take_while(|&k| !self.tokens[k].ends_sentence())
                .any(|k| self.word(k) == self.word(i));
        let another_count = (m..(m + m - i + 1).min(self.tokens.len()))
            .any(|k| super::NUMBER_WORDS.contains(&self.word(k)) && !self.comes_back_in(k, i, m));
        if earlier || another_count {
            return true;
        }
        let stop = (m..(m + m - i + LATER).min(self.tokens.len()))
            .find(|&k| !self.tokens[k].trailing.is_empty());
        let Some(stop) = stop.filter(|&k| self.tokens[k].trailing == ",") else {
            return false;
        };
        let and = matches!(self.word(stop + 1), "and" | "or");
        let item = stop + 1 + usize::from(and);
        let opens = |word: &str| points(word) || owns(word);
        let word = self.word(item);
        (leads_a_phrase(self.word(m)) && leads_a_phrase(word))
            || (opens(self.word(m)) && opens(word))
    }

    /// The word at `k` stands between `from` and `to`.
    fn comes_back_in(&self, k: usize, from: usize, to: usize) -> bool {
        (from..to).any(|j| self.word(j) == self.word(k))
    }

    /// The last word of the first phrase comes back in the second before another phrase starts:
    /// not in "that name, a function with that name".
    fn is_named_at_once(&self, i: usize, m: usize) -> bool {
        let Some(name) = (i..m)
            .rev()
            .find(|&k| !is_function_stutter_word(self.word(k)))
        else {
            return false;
        };
        let said = word_stem(self.word(name));
        let end = (m + m - i + LATER).min(self.tokens.len());
        (m + 1..end)
            .take_while(|&k| {
                !self.tokens[k - 1].pauses()
                    && !leads_a_phrase(self.word(k))
                    && !joins(self.word(k))
            })
            .any(|k| word_stem(self.word(k)) == said)
    }

    /// Every word of the first phrase but the one that opens it is in the second, before that one
    /// stops: not in "a white candle, a red candle, and one more white candle" nor in "a cut in the
    /// prices, a real cut".
    fn holds_what_it_says(&self, i: usize, m: usize) -> bool {
        let stop = (m..self.tokens.len())
            .find(|&k| !self.tokens[k].trailing.is_empty() || joins(self.next(k)))
            .map_or(self.tokens.len(), |k| k + 1);
        // In the same order: not "the plan to the day, the day to the plan".
        let mut from = m + 1;
        (i + 1..m)
            .filter(|&k| !points(self.word(k)) && !owns(self.word(k)) && !self.is_adverb(k))
            .all(|k| {
                let said = word_stem(self.word(k));
                let found = (from..stop).find(|&j| word_stem(self.word(j)) == said);
                from = found.map_or(stop, |j| j + 1);
                found.is_some()
            })
    }

    /// A finite verb follows the second phrase, so it is the subject of a new clause.
    fn is_a_splice(&self, i: usize, m: usize) -> bool {
        // "The soup was, the soup is still salty" gave the same clause up.
        if is_auxiliary(self.word(m - 1)) || is_sentence_start(self.tokens, i) {
            return false;
        }
        if !(points(self.word(m)) || owns(self.word(m))) {
            return false;
        }
        for k in m + 1..(m + 6).min(self.tokens.len()) {
            let word = self.word(k);
            if is_auxiliary(word) || word.ends_with("'s") || word.ends_with("'ll") {
                return true;
            }
            if k > m + 1 && (word.ends_with("ed") || (word.len() > 3 && word.ends_with('s'))) {
                // "The logs fail" needs no helper; a plural noun does not follow another noun.
                return !self.tokens[k].pauses() && !self.tokens[k].ends_sentence();
            }
            if self.tokens[k].pauses() || self.tokens[k].ends_sentence() {
                break;
            }
        }
        false
    }

    /// Every word of the first try that says something is said again in the second.
    fn holds_all(&self, i: usize, m: usize) -> bool {
        (i..m).all(|k| {
            is_function_stutter_word(self.word(k))
                || self.is_adverb(k)
                || self.is_light(k)
                || self.comes_back(k, m, m - i)
        })
    }

    /// The word at `k` stands in the second try too, not much later than in the first.
    fn comes_back(&self, k: usize, m: usize, len: usize) -> bool {
        let said = word_stem(self.word(k));
        let end = (m + len + LATER).min(self.tokens.len());
        (m..end)
            .take_while(|&j| j == m || !self.tokens[j - 1].ends_sentence())
            .any(|j| word_stem(self.word(j)) == said)
    }

    /// What the first try denies, counts or limits, the second does too.
    fn keeps_the_limits(&self, i: usize, m: usize) -> bool {
        let len = m - i;
        let end = (m + len + LATER).min(self.tokens.len());
        let denies = |from: usize, to: usize| (from..to).any(|k| is_negated(self.word(k)));
        if denies(i, m) && !denies(m, end) {
            return false;
        }
        (i..m).all(|k| {
            let word = self.word(k);
            let limits = self.tokens[k].is_numeric()
                || super::NUMBER_WORDS.contains(&word) && word != "one"
                || matches!(
                    word,
                    "only" | "without" | "unless" | "except" | "until" | "instead"
                )
                || (is_condition(word) && word != "when");
            !limits || self.comes_back(k, m, len)
        })
    }

    /// The word at `at` cannot end what someone says, whatever came before it.
    fn waits(&self, at: usize) -> bool {
        let word = self.word(at);
        // "I like her, I don't like her brother."
        if word == "her" {
            return false;
        }
        if opens_a_name(word) {
            // "From the A to B", "if a is less than b return a".
            return !self.is_a_letter(at);
        }
        if joins(word) || is_condition(word) {
            return word != "so" && word != "then";
        }
        // "It's", "we're": the verb is there and what it says is not. "I", "we": no verb.
        is_subject_contraction(word) || matches!(word, "i" | "we" | "he" | "she" | "they")
    }

    /// "A" stands for something: "from A to B", "if a is less than b", "type a a b".
    fn is_a_letter(&self, at: usize) -> bool {
        let names_one = |k: usize| {
            let next = self.next(k);
            is_auxiliary(next) || matches!(next, "than" | "a" | "b" | "plus" | "equals")
        };
        self.word(at) == "a"
            && (self.tokens[at].word == "A"
                || (0..self.tokens.len()).any(|k| self.word(k) == "a" && names_one(k)))
    }

    /// "The more we have, the more we want", "the sooner the better".
    fn compares(&self, i: usize) -> bool {
        let more = self.word(i + 1);
        self.word(i) == "the" && (matches!(more, "more" | "less" | "worse") || more.ends_with("er"))
    }

    /// The word before `i` ties it to a clause: "what I do", "where there's a will".
    fn relates(&self, i: usize) -> bool {
        let before = i
            .checked_sub(1)
            .filter(|&b| !self.tokens[b].pauses() && !self.tokens[b].ends_sentence())
            .map_or("", |b| self.word(b));
        is_condition(before)
            || asks_for(before)
            || matches!(
                before,
                "that" | "all" | "everything" | "whatever" | "as" | "than"
            )
    }

    /// "Why can't I, do I need one" and "she knew what I meant by the": a question word or a
    /// comparison before the stop lets a sentence end where it would not.
    fn is_whole_without(&self, i: usize, end: usize) -> bool {
        let nominative = matches!(self.word(end), "i" | "we" | "he" | "she" | "they");
        nominative
            && ((end > i && is_auxiliary(self.word(end - 1)))
                || matches!(self.word(end - 1), "than" | "as" | "and" | "or"))
    }

    /// "So do I", "neither can we".
    fn answers(&self, end: usize) -> bool {
        end >= 2
            && is_auxiliary(self.word(end - 1))
            && matches!(self.word(end - 2), "so" | "neither" | "nor")
    }

    fn is_someone(&self, at: usize) -> bool {
        matches!(
            self.word(at),
            "you" | "him" | "her" | "them" | "us" | "me" | "it"
        )
    }

    fn is_adverb(&self, at: usize) -> bool {
        let word = self.word(at);
        (INTENSIFIERS.contains(&word) && !matches!(word, "so" | "way" | "too" | "pretty"))
            || is_ly_adverb(word)
            || matches!(
                word,
                "just" | "also" | "even" | "still" | "maybe" | "always" | "already" | "then"
            )
    }

    /// Words that lead to what is said and say little themselves: "I want", "I'm not sure".
    fn is_light(&self, at: usize) -> bool {
        let word = self.word(at);
        is_function_stutter_word(word)
            || is_auxiliary(word)
            || is_negated(word)
            || self.is_adverb(at)
            || matches!(
                word,
                "want"
                    | "need"
                    | "think"
                    | "know"
                    | "guess"
                    | "feel"
                    | "mean"
                    | "sure"
                    | "going"
                    | "gonna"
                    | "like"
                    | "try"
                    | "trying"
                    | "got"
                    | "get"
                    | "said"
                    | "say"
            )
    }

    fn starts_a_clause(&self, i: usize) -> bool {
        opens_a_clause(self.tokens, i, self.arena)
            || (i > 0 && matches!(self.word(i - 1), "and" | "but" | "so" | "or" | "because"))
    }

    /// "The bo the bottles", "a garden, gardener", "every everyone": the start of a word
    /// before the whole word.
    fn half_a_word(&self, i: usize) -> Option<usize> {
        let half = self.word(i);
        let next = self.word(i + 1);
        let letters = |word: &str| word.bytes().all(|b| b.is_ascii_lowercase());
        let starts =
            |whole: &str, half: &str| whole.len() > half.len() + 1 && whole.starts_with(half);
        if self.tokens[i].starts_uppercase() && !is_sentence_start(self.tokens, i) {
            return None;
        }
        // "Every everyone", "any anything", "some something".
        if matches!(half, "every" | "any" | "some") && starts(next, half) {
            let whole = &next[half.len()..];
            return matches!(whole, "one" | "body" | "thing" | "where").then_some(i + 1);
        }
        // "The bo the bottles", "a wall a wallpaper sample".
        let opener = |at: usize| points(self.word(at)) || owns(self.word(at));
        if opener(i) && opener(i + 2) && !self.tokens[i + 1].starts_uppercase() {
            let whole = self.word(i + 3);
            let part = self.word(i + 1);
            let broke_off = part.len() > 1
                && letters(part)
                && letters(whole)
                && starts(whole, part)
                && !whole.ends_with("ly");
            if broke_off && (!is_known_word(part) || self.word(i) == self.word(i + 2)) {
                return Some(i + 2);
            }
        }
        // "More scre screws".
        let whole = self.next(i);
        ((2..=5).contains(&half.len())
            && letters(half)
            && i > 0
            && !self.tokens[i].starts_uppercase()
            && !is_known_word(half)
            && starts(whole, half)
            && is_known_word(whole))
        .then_some(i + 1)
    }

    /// "A the same key": two words in a row that each open the name of a thing.
    fn two_openers(&self, i: usize) -> Option<usize> {
        let (word, next) = (self.word(i), self.next(i));
        let plain = !self.tokens[i].starts_uppercase() || is_sentence_start(self.tokens, i);
        let opens = |word: &str| matches!(word, "the" | "a" | "an") || owns(word) && word != "her";
        // "The a option" and "the my keyword" name the second word.
        let follows =
            matches!(next, "the" | "this" | "these" | "those") || (word, next) == ("a", "an");
        let named = self
            .tokens
            .get(i + 1)
            .is_some_and(|tok| tok.starts_uppercase());
        // "Its the best": what a recognizer writes for "it's the".
        let is_it = word == "its" && next == "the";
        (plain
            && !is_it
            && opens(word)
            && follows
            && word != next
            && !named
            && !self.next(i + 1).is_empty())
        .then_some(i + 1)
        // "When it the engine starts".
        .or_else(|| {
            let before = i.checked_sub(1).map_or("", |b| self.word(b));
            let after_a_joiner = is_condition(before) || before == "because";
            (word == "it" && after_a_joiner && matches!(next, "the" | "my" | "our" | "your"))
                .then_some(i + 1)
        })
    }

    /// "For specifically for", "only will only": one word on both sides of an adverb or a helper.
    fn word_around_an_adverb(&self, i: usize) -> Option<usize> {
        let word = self.word(i);
        let mid = self.next(i);
        if mid.is_empty() || self.next(i + 1) != word || self.next(i + 2).is_empty() {
            return None;
        }
        let between = self.is_adverb(i + 1);
        let phrase = leads_a_phrase(word) || word == "to";
        let limits = matches!(word, "only" | "just" | "also" | "still" | "even");
        ((phrase && between) || (limits && is_auxiliary(mid) && !is_negated(mid))).then_some(i + 1)
    }

    /// A subject that no verb follows: "it just they left", "we're I'm trying", "but I because".
    fn subject_without_a_verb(&self, i: usize) -> Option<usize> {
        let who = subject_root(self.word(i))?;
        if !self.starts_a_clause(i) || self.tokens[i].protected {
            return None;
        }
        let contracted = is_subject_contraction(self.word(i));
        let mut m = i + 1;
        while !contracted && m < i + 3 && matches!(self.word(m), "just" | "also" | "really") {
            m += 1;
        }
        let unbroken = (i..m).all(|k| !self.tokens[k].pauses() && !self.tokens[k].ends_sentence());
        if !unbroken {
            return None;
        }
        let next = self.word(m);
        let verb = self.next(m);
        let another = subject_root(next).is_some_and(|root| !matches!(root, "it" | "you"));
        let believes = matches!(
            verb,
            "think" | "guess" | "believe" | "suppose" | "mean" | "hope" | "know" | "feel"
        );
        if another
            && !verb.is_empty()
            && !matches!(verb, "who" | "that" | "and" | "or")
            && (contracted || m > i + 1)
        {
            // "It's I think the best": the words between two pauses that were not heard.
            let clause = believes && {
                let then = self.next(m + 1);
                SUBJECTS.contains(&then) || (m > i + 1 && points(then))
            };
            return (!believes || clause).then_some(m);
        }
        // "You instead of waiting outside, you can sit": the same subject comes with its verb.
        if m == i + 1 && !contracted && matches!(next, "instead" | "if" | "when" | "after") {
            let end = (m + 1..(m + LONGEST).min(self.tokens.len()))
                .find(|&k| self.tokens[k].pauses() || self.tokens[k].ends_sentence())?;
            let again = subject_root(self.word(end + 1)) == Some(who);
            return (again && self.tokens[end].pauses()).then_some(m);
        }
        None
    }

    /// "The kids want to, they want to sleep", "the roof isn't, it isn't finished": the verb is
    /// said again after a pronoun for its subject.
    fn verb_before_its_pronoun(&self, i: usize) -> Option<usize> {
        let verb = self.word(i);
        let noun = i.checked_sub(1).map_or("", |b| self.word(b));
        if noun.is_empty()
            || is_function_stutter_word(noun)
            || is_sentence_start(self.tokens, i)
            || self.tokens[i - 1].pauses()
        {
            return None;
        }
        let leads = self.word(i + 1) == "to" && !is_function_stutter_word(verb);
        let end = if leads { i + 1 } else { i };
        if !(leads || is_auxiliary(verb)) || !self.tokens[end].pauses() {
            return None;
        }
        let again = end + 2;
        let who = matches!(self.word(end + 1), "it" | "they" | "he" | "she");
        let same = (0..=end - i).all(|k| self.word(i + k) == self.word(again + k));
        // "I know where the key is, it is gone": whole after a question word.
        let moved = (0..i)
            .rev()
            .take_while(|&k| !self.tokens[k].ends_sentence())
            .any(|k| {
                is_condition(self.word(k))
                    || matches!(
                        self.word(k),
                        "what" | "where" | "how" | "who" | "why" | "that" | "which" | "as" | "than"
                    )
            });
        (who && same && !moved && !self.next(again + end - i).is_empty()).then_some(again)
    }

    /// "The trouble is, is the pump": one of them goes. "What it is, is a leak" needs both, and
    /// "the question is, is it safe" asks.
    fn is_twice(&self, i: usize) -> Option<usize> {
        let verb = self.word(i);
        if !matches!(verb, "is" | "was") || self.word(i + 1) != verb || !self.tokens[i].pauses() {
            return None;
        }
        let before = i
            .checked_sub(1)
            .filter(|_| !is_sentence_start(self.tokens, i))?;
        let subject = self.word(before);
        let whole = subject_root(subject).is_some()
            || matches!(
                subject,
                "this" | "that" | "there" | "what" | "who" | "where" | "how" | "one"
            );
        let next = self.next(i + 1);
        let asks = matches!(
            next,
            "it" | "he" | "she" | "there" | "this" | "anyone" | "anybody"
        ) || (i..self.tokens.len())
            .find(|&k| self.tokens[k].ends_sentence())
            .is_some_and(|k| self.tokens[k].terminal_punct() == Some('?'));
        (!whole && !asks && !next.is_empty()).then_some(i + 1)
    }

    /// "You can we can take the bus": the same helper verb with another subject.
    fn another_subject(&self, i: usize) -> Option<usize> {
        let who = subject_root(self.word(i)).filter(|_| self.starts_a_clause(i))?;
        let verb = self.next(i);
        let other = subject_root(self.next(i + 1))?;
        let plain =
            !is_subject_contraction(self.word(i)) && !is_subject_contraction(self.next(i + 1));
        (plain
            && who != other
            && is_auxiliary(verb)
            && self.next(i + 2) == verb
            && !self.next(i + 3).is_empty())
        .then_some(i + 2)
    }

    /// "I was going to, well, what I wanted to ask is", "can you make the, so there's this chart,
    /// can you make it smaller": the opening stops at a word that waits, another clause starts,
    /// and nothing it said is lost.
    fn given_up_opening(&self, i: usize) -> Option<usize> {
        if !self.starts_a_clause(i) {
            return None;
        }
        let end = (i + 1..(i + 7).min(self.tokens.len()))
            .find(|&k| !self.tokens[k].trailing.is_empty())?;
        let mut next = end + 1;
        while matches!(self.word(next), "well" | "so" | "okay") && self.tokens[next].pauses() {
            next += 1;
        }
        let then = self.word(next + 1);
        let explains = self.word(next) == "what"
            && matches!(then, "i" | "we")
            && matches!(self.word(next + 2), "wanted" | "want" | "meant" | "mean");
        let plans = self.word(end) == "to"
            && subject_root(self.word(i)).is_some()
            && (i..end).all(|k| self.is_light(k) || self.word(k) == "about");
        if explains && plans {
            return Some(next);
        }
        let later = (next..(next + 16).min(self.tokens.len()))
            .take_while(|&k| k == next || !self.tokens[k - 1].ends_sentence());
        let later: Vec<&str> = later.map(|k| self.word(k)).collect();
        let comes_back = (i..end).all(|k| later.contains(&self.word(k)));
        let elsewhere = matches!(
            self.word(next),
            "so" | "well" | "okay" | "there's" | "there"
        ) || subject_root(self.word(next)).is_some();
        (opens_a_name(self.word(end)) && end > i + 1 && comes_back && elsewhere).then_some(next)
    }

    /// "Are you? Are you still there", "I was going to. Well, what I wanted to say is": the
    /// recognizer heard a sentence end where the speaker started again.
    fn across_a_stop(&self, i: usize) -> Option<usize> {
        if !is_sentence_start(self.tokens, i) && !self.starts_a_clause(i) {
            return None;
        }
        let end = (i + 1..(i + 7).min(self.tokens.len()))
            .find(|&k| !self.tokens[k].trailing.is_empty())?;
        let next = end + 1;
        let whole = self.tokens.get(i..(next + 4).min(self.tokens.len()))?;
        let unbroken = whole.iter().all(|tok| !tok.protected)
            && whole[1..].iter().all(|tok| !tok.has_newline_before());
        if !self.tokens[end].ends_sentence() || !unbroken {
            return None;
        }
        let asked = end == i + 1
            && is_auxiliary(self.word(i))
            && subject_root(self.word(end)).is_some()
            && self.word(next) == self.word(i)
            && self.next(next) == self.word(end)
            && !self.next(next + 1).is_empty()
            && !self.next(next + 2).is_empty();
        if asked {
            return Some(next);
        }
        let start = next + usize::from(self.word(next) == "well");
        let explains = self.word(start) == "what"
            && matches!(self.word(start + 1), "i" | "we")
            && matches!(self.word(start + 2), "wanted" | "want" | "meant" | "mean");
        let plans = matches!(self.word(end - 1), "going" | "about" | "trying")
            && self.word(end) == "to"
            && subject_root(self.word(i)).is_some();
        (explains && plans).then_some(start)
    }

    /// "Need to buy, need to buy soil": a clause opens, and opens with the same words again and
    /// goes on. "When you do it, do it well" opens another one.
    fn opens_twice(&self, i: usize) -> Option<usize> {
        let last = (i + 1..(i + 6).min(self.tokens.len()))
            .find(|&k| !self.tokens[k].trailing.is_empty())?;
        let len = last + 1 - i;
        let again = last + 1;
        let same = (0..len).all(|k| self.word(i + k) == self.word(again + k));
        let on = self.next(again + len - 1);
        if !same || on.is_empty() || self.tokens[last].protected {
            return None;
        }
        let hesitated =
            self.tokens[last].had_hesitation_after && subject_root(self.word(i)).is_some();
        let unbroken = (i..last).all(|k| self.tokens[k].trailing.is_empty());
        // "Get one, get one free" and "he said, he said it twice" are whole both times.
        let named = points(on) || owns(on) || super::NUMBER_WORDS.contains(&on);
        // "Dana will, Dana will bring it".
        let helps = is_auxiliary(self.word(last)) && !is_negated(self.word(last));
        let waits = names_what_it_takes(self.word(last)) || ((named || helps) && len > 1);
        (self.tokens[last].trailing == ","
            && unbroken
            && !self.relates(i)
            && waits
            && (self.starts_a_clause(i) || hesitated)
            && !joins(on)
            && !matches!(self.word(i), "how" | "what" | "why" | "who" | "where"))
        .then_some(again)
    }

    /// "What if we just, okay, let's ask them", "maybe we could, I don't know, let's ask them":
    /// an idea that stops before its verb, and one that does not.
    fn led_nowhere(&self, i: usize) -> Option<usize> {
        if !self.starts_a_clause(i) {
            return None;
        }
        let end = (i + 1..(i + 6).min(self.tokens.len()))
            .find(|&k| !self.tokens[k].trailing.is_empty())?;
        let opens =
            matches!(self.word(i), "what" | "maybe") || subject_root(self.word(i)).is_some();
        // "Yes, we can, let's go" and "it is what it is, let's go" say all they mean to.
        let stops = self.tokens[end].pauses()
            && (self.word(end) == "just"
                || (matches!(self.word(i), "what" | "maybe")
                    && is_auxiliary(self.word(end))
                    && !is_negated(self.word(end))));
        let empty =
            (i..=end).all(|k| self.is_light(k) || matches!(self.word(k), "what" | "if" | "maybe"));
        if !(opens && stops && empty) {
            return None;
        }
        let mut next = end + 1;
        if (0..3).all(|k| self.word(next + k) == ["i", "don't", "know"][k])
            && self.tokens[next + 2].pauses()
        {
            next += 3;
        }
        while matches!(self.word(next), "well" | "okay" | "so" | "no") && self.tokens[next].pauses()
        {
            next += 1;
        }
        let new = self.word(next) == "let's"
            || (self.word(next) == "what" && self.word(next + 1) == "if");
        (new && next > i && !self.next(next).is_empty()).then_some(next)
    }

    /// "It was empty, and that's, I mean, nobody reads that": the first one says nothing yet.
    fn only_pointed(&self, i: usize) -> Option<usize> {
        let who = self.word(i + 1);
        let someone = subject_root(who).is_some()
            || matches!(
                who,
                "nobody" | "somebody" | "everybody" | "everyone" | "someone" | "people"
            );
        (matches!(self.word(i), "that's" | "it's" | "there's")
            && self.starts_a_clause(i)
            && self.tokens[i].pauses()
            && someone
            && !self.next(i + 1).is_empty()
            && !self.next(i + 2).is_empty())
        .then_some(i + 1)
    }

    /// "It just make sure the lid is closed": the verb does not go with the subject, and is an
    /// order without it.
    fn order_after_a_subject(&self, i: usize) -> Option<usize> {
        let contracted = matches!(self.word(i), "it's" | "that's");
        if !is_sentence_start(self.tokens, i)
            || !(contracted || matches!(self.word(i), "it" | "that" | "this"))
        {
            return None;
        }
        if self.word(i + 1) != "just" {
            return None;
        }
        let verb = self.word(i + 2);
        // "That just put me off" is in the past.
        let same_in_the_past = matches!(
            verb,
            "let" | "put" | "set" | "cut" | "hit" | "read" | "shut" | "split" | "have"
        );
        let orders = (is_plain_verb(verb) || IMPERATIVE_STARTERS.contains(&verb))
            && !matches!(verb, "have" | "want" | "be" | "know" | "see" | "think")
            && (opens_with_a_verb(verb, Some(self.next(i + 2))) && !self.next(i + 2).is_empty());
        (orders && (contracted || !same_in_the_past)).then_some(i + 2)
    }
}

/// Words that open the name of a thing and point at it.
fn points(word: &str) -> bool {
    matches!(
        word,
        "the" | "a" | "an" | "this" | "that" | "these" | "those" | "some"
    )
}

/// A word that only the name of a thing can follow.
fn opens_a_name(word: &str) -> bool {
    owns(word) || matches!(word, "the" | "a" | "an" | "every")
}

fn owns(word: &str) -> bool {
    matches!(
        word,
        "my" | "our" | "your" | "their" | "its" | "his" | "her"
    )
}

fn joins(word: &str) -> bool {
    matches!(word, "and" | "but" | "or" | "so" | "because" | "then")
}

fn is_condition(word: &str) -> bool {
    matches!(
        word,
        "if" | "when" | "unless" | "until" | "while" | "whether" | "although" | "since"
    )
}

/// "What", "where": a question word, which also ties one clause to another.
fn asks_for(word: &str) -> bool {
    matches!(
        word,
        "what" | "where" | "who" | "how" | "which" | "why" | "whom" | "whose"
    )
}

/// "In" or "out", "on" or "off".
fn says_which_way(word: &str) -> bool {
    matches!(word, "in" | "out" | "on" | "off" | "up" | "down")
}

/// A preposition that opens a phrase.
fn leads_a_phrase(word: &str) -> bool {
    matches!(
        word,
        "in" | "on"
            | "at"
            | "for"
            | "of"
            | "with"
            | "from"
            | "into"
            | "through"
            | "about"
            | "by"
            | "under"
            | "over"
            | "between"
            | "around"
            | "near"
    )
}
