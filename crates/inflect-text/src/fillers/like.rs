//! Whether a "like" fills a gap or carries meaning. It means something as the verb ("I like it"),
//! a comparison ("looks like rain"), an example ("tools like ripgrep"), a quote ("I was like,
//! wait"), a rough amount ("like 20 minutes") or the word itself. The words on both sides decide:
//! each rule names a place where none of these can stand, and a "like" in no such place stays.

use super::{
    AMBIGUOUS_VERBS, CLAUSE_STARTERS, IMPERATIVE_STARTERS, INTENSIFIERS, MODALS, NUMBER_WORDS,
    PLAIN_VERBS, REPORTED_AFTER_LIKE, SUBJECTS, TalkAboutWords, Token, is_function_stutter_word,
    is_mentioned_like, is_sentence_start, next_active, prev_active, talk_about_words,
};

/// The words around one "like".
struct Place<'t, 'a> {
    tokens: &'t [Token<'a>],
    arena: &'t str,
    like: usize,
}

pub(super) fn is_filler_like(tokens: &[Token<'_>], like: usize, arena: &str) -> bool {
    Place {
        tokens,
        arena,
        like,
    }
    .is_filler()
}

impl<'t> Place<'t, '_> {
    fn word(&self, at: usize) -> &'t str {
        self.tokens[at].lower_str(self.arena)
    }

    /// The word before `at` in the same stretch of speech, with no pause between.
    fn before(&self, at: usize) -> Option<usize> {
        prev_active(self.tokens, at).filter(|&p| {
            !self.tokens[p].ends_sentence()
                && !self.tokens[p].pauses()
                && !self.tokens[at].has_newline_before()
        })
    }

    fn word_before(&self, at: usize) -> &'t str {
        self.before(at).map_or("", |p| self.word(p))
    }

    fn after(&self, at: usize) -> Option<usize> {
        next_active(self.tokens, at).filter(|&n| {
            !self.tokens[at].ends_sentence()
                && !self.tokens[at].pauses()
                && !self.tokens[n].has_newline_before()
        })
    }

    fn word_after(&self, at: usize) -> &'t str {
        self.after(at).map_or("", |n| self.word(n))
    }

    fn is_name(&self, at: usize) -> bool {
        self.tokens[at].starts_uppercase()
            && !self.word(at).starts_with("i'")
            && self.word(at) != "i"
    }

    /// A word with a meaning of its own, not one that joins, points or counts.
    fn is_content(&self, at: usize) -> bool {
        let word = self.word(at);
        word.len() > 1
            && word.starts_with(char::is_alphabetic)
            && !is_function_stutter_word(word)
            && !AFTER_A_COMPARING_LIKE.contains(&word)
            && !MODALS.contains(&word)
            && !SUBJECTS.contains(&word)
            && !self.is_amount(at)
    }

    /// "Like" before an amount says it is rough: "20 minutes", "a hundred", "half the page".
    fn is_amount(&self, at: usize) -> bool {
        let next = self.word_after(at);
        match self.word(at) {
            "one" => UNITS_OF_TIME.contains(&next) || NUMBER_WORDS.contains(&next),
            "a" | "an" | "every" => {
                UNITS_OF_TIME.contains(&next)
                    || matches!(
                        next,
                        "few"
                            | "couple"
                            | "hundred"
                            | "thousand"
                            | "million"
                            | "dozen"
                            | "third"
                            | "quarter"
                            | "half"
                            | "fourth"
                            | "fifth"
                            | "sixth"
                            | "eighth"
                            | "tenth"
                            | "fraction"
                    )
            }
            word => {
                word.bytes().any(|b| b.is_ascii_digit())
                    || word.split('-').all(|part| NUMBER_WORDS.contains(&part))
                    || matches!(
                        word,
                        "half"
                            | "twice"
                            | "several"
                            | "most"
                            | "dozens"
                            | "hundreds"
                            | "thousands"
                            | "millions"
                            | "double"
                            | "triple"
                            | "once"
                            | "around"
                            | "almost"
                            | "noon"
                            | "midnight"
                    )
            }
        }
    }

    /// The word `at` leans on, with the adverbs and "not" between left out: "is" for "is just".
    fn governor(&self, at: usize) -> usize {
        let mut at = at;
        for _ in 0..3 {
            let word = self.word(at);
            let is_adverb = is_ly_adverb(word)
                || matches!(
                    word,
                    "just"
                        | "even"
                        | "still"
                        | "also"
                        | "not"
                        | "maybe"
                        | "now"
                        | "always"
                        | "already"
                        | "never"
                        | "kinda"
                        | "all"
                )
                || (word == "of" && matches!(self.word_before(at), "kind" | "sort"));
            match self.before(at) {
                Some(p) if is_adverb => {
                    at = if word == "of" {
                        self.before(p).unwrap_or(p)
                    } else {
                        p
                    };
                }
                _ => break,
            }
        }
        at
    }

    fn is_filler(&self) -> bool {
        let tokens = self.tokens;
        let tok = &tokens[self.like];
        let prev = prev_active(tokens, self.like);
        let paused_before = prev.is_some_and(|p| tokens[p].pauses());
        let Some(next) = next_active(tokens, self.like) else {
            return paused_before && tok.pauses();
        };
        // 'She was like, "Really?"' and 'a sign like "Closed"': what it leads to is quoted.
        if tokens[next].leading.contains(['"', '“', '‘']) {
            return false;
        }
        // "They'd like to join", but "it is easy, like, to lose it".
        let set_off = paused_before && tok.pauses();
        if tok.ends_sentence()
            || tokens[next].has_newline_before()
            || (self.word(next) == "to" && !set_off)
        {
            return false;
        }
        if self.says_a_thing(next) {
            return true;
        }
        if is_mentioned_like(tokens, self.like, self.arena) {
            return false;
        }
        if self.word(next) == "like" {
            return true;
        }
        if self.is_one_of_the_actions(prev, next) {
            return false;
        }
        if set_off {
            if prev.is_some_and(|p| self.reports(p, next)) {
                return false;
            }
            return !matches!(self.word(next), "boom" | "bam" | "bang" | "wow" | "whoa");
        }
        if is_sentence_start(tokens, self.like) {
            return tok.pauses() || self.opens_a_sentence(next) || self.before_a_stutter(next);
        }
        let Some(p) = prev.filter(|&p| !tokens[p].ends_sentence()) else {
            return false;
        };
        if self.is_amount(next) {
            return false;
        }
        // "I don't want to, like break it": the pause is part of the filler.
        let half_said = matches!(
            self.word(p),
            "to" | "gonna"
                | "wanna"
                | "gotta"
                | "the"
                | "a"
                | "an"
                | "my"
                | "your"
                | "our"
                | "even"
        );
        if paused_before && !half_said {
            return self.after_a_pause(p, next);
        }
        if tok.pauses() && (self.leaves_a_gap(p) || self.starts_over(p, next)) {
            return true;
        }
        self.after_determiner(p, next)
            || self.after_adjective(p, next)
            || self.after_preposition(p, next)
            || self.after_be(p, next)
            || self.before_verb(p, next)
            || self.after_subject(p, next)
            || self.before_object(p, next)
            || self.after_joiner(p, next)
            || self.before_degree(p, next)
            || self.leaves_no_room(p, next)
    }

    /// What stands before waits for a thing, a verb or a clause and gets it right after "like",
    /// so nothing is left for "like" to compare.
    fn leaves_no_room(&self, p: usize, next: usize) -> bool {
        let prev = self.word(p);
        let word = self.word(next);
        let after = self.word_after(next);
        let names = ARTICLES.contains(&word)
            || self.is_name(next)
            || self.is_content(next)
            || matches!(word, "these" | "those" | "this") && !after.is_empty();
        let stands_as_one = matches!(
            word,
            "that" | "it" | "him" | "her" | "them" | "me" | "us" | "crazy" | "hell" | "mad" | "new"
        );
        if AFTER_THE_NOUN_LIKE.contains(&word) || stands_as_one && word != "that" {
            return false;
        }
        // "Make like some variations", "use like warm water". Not "it is used like a brush",
        // and not "tools I use like the saw", where the verb has its thing before it.
        // "Changes" and "uses" are things too, unless somebody does them.
        let someone_does = matches!(
            self.word_before(p),
            "it" | "he" | "she" | "that" | "this" | "which" | "who"
        );
        if TAKES_A_THING.contains(&prev)
            || (someone_does
                && prev
                    .strip_suffix('s')
                    .is_some_and(|base| TAKES_A_THING.contains(&base) || base == "change"))
        {
            return names && !self.is_left_open(p);
        }
        // "Send it", "tell me how like": what is asked follows.
        if matches!(prev, "how" | "why") {
            return !matches!(word, "a" | "an" | "the" | "her" | "his" | "my") || !after.is_empty();
        }
        if matches!(prev, "versus" | "vs" | "than") {
            return names;
        }
        // "Sat in on like the first lesson", "the button on like my jacket", "as in like how tall".
        if matches!(prev, "in" | "on" | "at") {
            let before = self.word_before(p);
            let noun_before = self.before(p).is_some_and(|b| {
                (self.is_name(b) && self.before(b).is_some())
                    || (self.is_content(b)
                        && self.before(b).is_some_and(|d| {
                            BEFORE_A_NOUN.contains(&self.word(d))
                                || ATTRIBUTES.contains(&self.word(d))
                        }))
            });
            return before == "as"
                || (names && (matches!(before, "about" | "up" | "over") || noun_before));
        }
        // "Access to like a garden", "next to like the door".
        if prev == "to" && ARTICLES.contains(&word) {
            return matches!(
                self.word_before(p),
                "access"
                    | "close"
                    | "next"
                    | "similar"
                    | "compared"
                    | "according"
                    | "related"
                    | "connected"
                    | "due"
                    | "back"
                    | "over"
                    | "it"
                    | "them"
            ) && {
                // "I want it to like the photo" holds the verb.
                let mover = self
                    .before(p)
                    .and_then(|b| self.before(b))
                    .map_or("", |m| self.word(m));
                !matches!(self.word_before(p), "it" | "them")
                    || matches!(
                        mover,
                        "turn" | "change" | "transform" | "compare" | "convert"
                    )
            };
        }
        // "It means that like if it rains", "make sure like the oven is off".
        let leads_to_a_clause = (prev == "that" && TELLS_THAT.contains(&self.word_before(p)))
            || (prev == "that" && matches!(self.word_before(p), "mean" | "means" | "realized"))
            || matches!(prev, "sure" | "mean" | "means" | "think");
        // "I think like the customer does" says how.
        if leads_to_a_clause && !(prev == "think" && ARTICLES.contains(&word)) {
            return self.is_a_clause(next)
                || (matches!(word, "if" | "when" | "everything" | "everyone" | "there's")
                    && !after.is_empty())
                || (prev == "that"
                    && matches!(word, "that" | "the" | "this")
                    && !after.is_empty())
                || (SUBJECTS.contains(&word)
                    && matches!(after, "should" | "can" | "will" | "could" | "need" | "have")
                    && !REPORTED_AFTER_LIKE.contains(&after));
        }
        // "Also like where is my hat": a question.
        if prev == "also" {
            return self.asks(next);
        }
        // "It said like wet paint", "you could say like happy birthday".
        if matches!(prev, "say" | "says" | "said" | "saying") {
            return self.is_content(next)
                && !self.names_words()
                && !matches!(
                    self.word_before(p),
                    "people" | "don't" | "never" | "always" | "not"
                );
        }
        // "And this like yellow chair, it wobbles": "this" would like, not "this like".
        let opens = matches!(self.word_before(p), "" | "and" | "but" | "so");
        if matches!(prev, "this" | "that") && opens {
            return ATTRIBUTES.contains(&word) || is_quality(word) || {
                self.is_content(next)
                    && self.after(next).is_some_and(|a| self.is_content(a))
                    && !is_finite_verb(after)
            };
        }
        false
    }

    /// "Follow, like, and share": one verb in a row of them.
    fn is_one_of_the_actions(&self, prev: Option<usize>, next: usize) -> bool {
        let is_action = |at: usize| {
            matches!(
                self.word(at),
                "follow" | "share" | "comment" | "subscribe" | "save" | "repost" | "retweet"
            )
        };
        let after = next_active(self.tokens, next);
        let next_is_one = if matches!(self.word(next), "and" | "or") {
            after.is_some_and(is_action)
        } else {
            // "Like, save it for later" opens with a filler.
            is_action(next)
                && (self.tokens[next].pauses()
                    || self.tokens[next].ends_sentence()
                    || after.is_none_or(|a| matches!(self.word(a), "and" | "or")))
        };
        self.tokens[self.like].pauses()
            && (next_is_one
                || (matches!(self.word(next), "and" | "or")
                    && prev.is_some_and(|p| self.tokens[p].pauses() && is_action(p))))
    }

    /// "But like, move it": a pause right after a word that joins clauses and "like".
    fn leaves_a_gap(&self, p: usize) -> bool {
        matches!(
            self.word(p),
            "and" | "but" | "or" | "so" | "because" | "then" | "if" | "when"
        ) && talk_about_words(self.tokens, self.arena) != TalkAboutWords::Yes
    }

    /// "The lid can be like, the lid can be flat": the clause begins again after "like". After any
    /// other word it may be the verb: "whatever you like, whatever you want".
    fn starts_over(&self, p: usize, next: usize) -> bool {
        let Some(second) = self.after(next).filter(|_| {
            // "What it is like, what it is for".
            BE_FORMS.contains(&self.word(p)) && !matches!(self.word(next), "what" | "how")
        }) else {
            return false;
        };
        (self.like.saturating_sub(8)..self.like.saturating_sub(1)).any(|k| {
            self.word(k) == self.word(next)
                && self.word(k + 1) == self.word(second)
                && (is_sentence_start(self.tokens, k)
                    || self.before(k).is_none()
                    || matches!(self.word_before(k), "and" | "but" | "so" | "or" | "because"))
                && (k..self.like).all(|k| !self.tokens[k].ends_sentence())
        })
    }

    /// "She says like a name": something is said. "People say like a lot" names the word.
    fn says_a_thing(&self, next: usize) -> bool {
        let Some(p) = self.before(self.like) else {
            return false;
        };
        if self.word(p) == "called" {
            return BE_FORMS.contains(&self.word_before(p)) && self.is_name(next);
        }
        // "It says like, no results": what a page says, not the word.
        if self.word(p) == "says" && self.tokens[self.like].pauses() {
            return self.word_before(p) == "it";
        }
        // "We can say like that the door is open": what is said is a clause.
        if matches!(self.word(p), "say" | "says" | "said" | "saying") && self.word(next) == "that" {
            let clause = self.after(next).map(|n| {
                (self.word(n) == "like")
                    .then(|| self.after(n))
                    .flatten()
                    .unwrap_or(n)
            });
            return clause.is_some_and(|c| self.is_a_clause(c)) && !self.names_words();
        }
        // "He said like, close the door" and "she keeps saying like we never call".
        if matches!(self.word(p), "said" | "saying") && !self.names_words() {
            let clause = SUBJECTS.contains(&self.word(next))
                && !REPORTED_AFTER_LIKE.contains(&self.word_after(next));
            if self.tokens[self.like].pauses() || clause {
                return true;
            }
        }
        matches!(self.word(p), "say" | "says" | "said")
            && matches!(self.word(next), "a" | "an")
            && !matches!(self.word_after(next), "lot" | "bit" | "ton" | "bunch")
            && !self.is_amount(next)
            && !matches!(
                self.word_before(p),
                "people" | "don't" | "never" | "always" | "not"
            )
    }

    /// The dictation talks about a word, so "saying like" may name this one.
    fn names_words(&self) -> bool {
        self.tokens.iter().any(|tok| {
            matches!(
                tok.lower_str(self.arena),
                "word" | "words" | "filler" | "fillers"
            )
        })
    }

    /// "To me it's, like, okay, rent could go up" and "he was, like, no, we are not": what was
    /// thought or said follows, and "like" sets it off.
    fn reports(&self, p: usize, next: usize) -> bool {
        let be = self.word(p);
        let of_someone = matches!(
            be,
            "it's" | "i'm" | "he's" | "she's" | "we're" | "they're" | "you're"
        ) || (matches!(be, "is" | "was" | "were" | "am" | "are")
            && SUBJECTS.contains(&self.word_before(p)));
        let word = self.word(next);
        of_someone
            && (SUBJECTS.contains(&word)
                || (self.tokens[next].pauses()
                    && matches!(
                        word,
                        "okay" | "ok" | "oh" | "no" | "yes" | "yeah" | "hey" | "wait" | "well"
                    )))
    }

    /// "Like" before a full clause. "Like I said" and "Like a glove" compare, and "Like it's my
    /// fault" says the opposite, so only a few subjects and verbs count.
    fn opens_a_sentence(&self, next: usize) -> bool {
        self.asks(next)
            || self.opens_a_clause(next)
            || self.is_verb(next)
            || (matches!(self.word(next), "i" | "we")
                && (CLAUSE_VERBS.contains(&self.word_after(next))
                    || matches!(self.word_after(next), "also" | "still" | "are" | "am")))
    }

    /// "Like he, he keeps ringing": the subject said twice opens a clause of its own.
    fn before_a_stutter(&self, next: usize) -> bool {
        let word = self.word(next);
        let again = next_active(self.tokens, next)
            .filter(|&a| self.tokens[next].pauses() && self.word(a) == word);
        // "Like you, you know him" compares.
        matches!(word, "i" | "we" | "he" | "she" | "they")
            && again.is_some_and(|a| {
                let verb = self.word_after(a);
                !verb.is_empty() && !REPORTED_AFTER_LIKE.contains(&verb)
            })
    }

    /// A word that starts a clause and that "like" cannot take: "but like please wait".
    fn opens_a_clause(&self, next: usize) -> bool {
        OPENS_AFTER_LIKE.contains(&self.word(next))
            // "Like there's no tomorrow" compares.
            || (self.word(next) == "there's" && self.word_after(next) != "no")
    }

    /// A question or a request opens right after "like": "like why is it empty".
    fn asks(&self, next: usize) -> bool {
        let after = self.word_after(next);
        matches!(
            self.word(next),
            "what" | "why" | "how" | "where" | "who" | "when" | "which"
        ) && (matches!(
            after,
            "is" | "are"
                | "do"
                | "does"
                | "did"
                | "am"
                | "was"
                | "were"
                | "can"
                | "could"
                | "should"
                | "would"
                | "will"
                | "about"
                | "if"
                | "come"
                | "isn't"
                | "aren't"
                | "don't"
                | "doesn't"
                | "didn't"
                | "can't"
        ) && !(self.word(next) == "when" && after == "if"))
            || (matches!(
                self.word(next),
                "can" | "could" | "should" | "would" | "do" | "does" | "did" | "are" | "is"
            ) && matches!(
                after,
                "i" | "we" | "you" | "it" | "they" | "he" | "she" | "there" | "this"
            ) && (self.word(next), after) != ("do", "it"))
    }

    /// ", like": an example or a comparison mostly, but not before a clause of its own.
    fn after_a_pause(&self, p: usize, next: usize) -> bool {
        let word = self.word(next);
        let after = self.word_after(next);
        if self.asks(next) || self.opens_a_clause(next) {
            return true;
        }
        if matches!(word, "i" | "we") && CLAUSE_VERBS.contains(&after) {
            return true;
        }
        if INTENSIFIERS.contains(&word) {
            return !matches!(word, "so" | "way" | "too");
        }
        INTRODUCTIONS.contains(&self.word(p))
            && SUBJECTS.contains(&word)
            && !REPORTED_AFTER_LIKE.contains(&after)
            && !matches!(after, "was" | "were")
    }

    /// Between a determiner and its noun: "the like main one", "this like odd color".
    fn after_determiner(&self, p: usize, next: usize) -> bool {
        let prev = self.word(p);
        let before = self.word_before(p);
        if BEFORE_A_NOUN.contains(&prev) {
            // "Leave a like below", "give it a like if you agree".
            if prev == "a"
                && (matches!(before, "leave" | "drop" | "give" | "gave" | "it")
                    || matches!(
                        self.word(next),
                        "below" | "here" | "there" | "please" | "if" | "when"
                    ))
            {
                return false;
            }
            // "And the like," is an idiom.
            if self.tokens[self.like].pauses() {
                return if prev == "the" {
                    !matches!(before, "and" | "or")
                        && !matches!(self.word(next), "and" | "or" | "but" | "so")
                } else {
                    self.is_content(next)
                };
            }
            return self.is_content(next) && !AFTER_THE_NOUN_LIKE.contains(&self.word(next));
        }
        if !self.is_content(next) || self.is_name(next) {
            return false;
        }
        match prev {
            // "We need some like glue", but "I know some like coffee" has a subject and a verb.
            "some" => {
                NEEDS_AN_OBJECT.contains(&before)
                    || TAKES_AN_OBJECT.contains(&before)
                    || BE_FORMS.contains(&before)
            }
            "any" | "no" => !before.is_empty(),
            // "Treat this like garbage" compares, "create this like timer" does not.
            "this" | "that" | "these" | "those" => BEFORE_A_POINTED_NOUN.contains(&before),
            _ => false,
        }
    }

    /// Between an adjective and its noun: "an odd like green", "the same like button row".
    fn after_adjective(&self, p: usize, next: usize) -> bool {
        if !ATTRIBUTES.contains(&self.word(p))
            || !self.is_content(next)
            || AFTER_THE_NOUN_LIKE.contains(&self.word(next))
        {
            return false;
        }
        let mut at = p;
        for _ in 0..2 {
            // "This, um, odd like green": the hesitation was cut, not the phrase.
            let Some(before) = prev_active(self.tokens, at).filter(|&b| {
                !self.tokens[b].ends_sentence()
                    && (!self.tokens[b].ends_comma() || self.tokens[b].had_hesitation_after)
            }) else {
                return false;
            };
            let word = self.word(before);
            if BEFORE_A_NOUN.contains(&word)
                || matches!(
                    word,
                    "this" | "that" | "these" | "those" | "some" | "any" | "no"
                )
            {
                return true;
            }
            if !ATTRIBUTES.contains(&word) && !INTENSIFIERS.contains(&word) {
                return false;
            }
            at = before;
        }
        false
    }

    /// Between a preposition and what it takes: "with like a linker error", "about like one page".
    fn after_preposition(&self, p: usize, next: usize) -> bool {
        let prev = self.word(p);
        if prev == "as" {
            return !matches!(self.word(next), "that" | "him" | "me" | "them" | "us")
                && (super::LIKE_AFTER_AS.contains(&self.word(next)) || self.is_content(next));
        }
        // "Send it to like the whole team", but "I want it to like the photo".
        if prev == "to" && ARTICLES.contains(&self.word(next)) {
            return self.before(p).is_some_and(|b| {
                let moves = |at: usize| MOVES_TO.contains(&self.word(at));
                moves(b) || self.before(b).is_some_and(moves)
            });
        }
        if prev == "about"
            && matches!(
                self.word(next),
                "how" | "what" | "when" | "where" | "why" | "who"
            )
        {
            return self.after(next).is_some();
        }
        if !TAKES_AN_OBJECT.contains(&prev)
            || AFTER_THE_NOUN_LIKE.contains(&self.word(next))
            || self.is_name(next)
            || self.is_left_open(p)
        {
            return false;
        }
        if prev == "of" && matches!(self.word_before(p), "kind" | "sort") {
            return false;
        }
        let one = self.word(next) == "one";
        let article = ARTICLES.contains(&self.word(next))
            && !matches!(prev, "from" | "at" | "by" | "through");
        one || article || self.is_content(next) || (prev == "for" && is_ly_adverb(self.word(next)))
    }

    /// The word at `p` closes a relative clause, so its object came before it: "tools we have",
    /// "things to look for", "the page it came from".
    fn is_left_open(&self, p: usize) -> bool {
        let mut at = p;
        if TAKES_AN_OBJECT.contains(&self.word(p)) {
            let Some(verb) = self.before(p) else {
                return false;
            };
            at = verb;
        }
        let Some(subject) = self.before(at) else {
            return false;
        };
        let subject_word = self.word(subject);
        if !(matches!(subject_word, "to" | "people" | "who" | "that" | "which")
            || SUBJECTS.contains(&subject_word))
        {
            return false;
        }
        let Some(head) = self.before(subject) else {
            return false;
        };
        let head_word = self.word(head);
        // "I want you to make": the one who does it, unless it is "a thing for you to make".
        if subject_word == "to" && SUBJECTS.contains(&head_word) {
            return self.word_before(head) == "for";
        }
        matches!(
            head_word,
            "what" | "that" | "which" | "whatever" | "ones" | "one"
        ) || (self.is_content(head) && !BEFORE_AN_INFINITIVE.contains(&head_word))
            || matches!(
                head_word,
                "something" | "anything" | "nothing" | "everything" | "someone"
            )
    }

    /// After a form of "be", where an adjective, an adverb or a verb form cannot be compared to.
    fn after_be(&self, p: usize, next: usize) -> bool {
        let mut be = self.governor(p);
        // "Are you like serious": the subject stands after its verb.
        let mut asked = "";
        if matches!(
            self.word(p),
            "you" | "they" | "we" | "he" | "she" | "it" | "this" | "that"
        ) && let Some(verb) = self.before(p)
            && matches!(
                self.word(verb),
                "are" | "is" | "was" | "were" | "aren't" | "isn't"
            )
        {
            asked = self.word(p);
            be = verb;
        }
        let be_word = self.word(be);
        if self.word(p) == "there" && BE_FORMS.contains(&self.word_before(p)) {
            return matches!(self.word(next), "a" | "an" | "some" | "any");
        }
        if matches!(be_word, "where's" | "how's") {
            return ARTICLES.contains(&self.word(next));
        }
        if !BE_FORMS.contains(&be_word) {
            return false;
        }
        let subject = if asked.is_empty() {
            // "There must be like a good way."
            let helped = self
                .before(be)
                .filter(|&m| be_word == "be" && MODALS.contains(&self.word(m)))
                .filter(|&m| self.word_before(m) == "there");
            if helped.is_some() {
                return matches!(self.word(next), "a" | "an" | "some" | "any");
            }
            self.word_before(be)
        } else {
            asked
        };
        let word = self.word(next);
        let after = self.after(next);
        let after_word = self.word_after(next);
        if INTENSIFIERS.contains(&word) {
            return !(word == "so" && matches!(after_word, "many" | "much" | "what"))
                && !(word == "way"
                    && matches!(after_word, "back" | "the" | "they" | "we" | "you"));
        }
        // "There is like a gap" introduces its noun.
        if subject == "there" || be_word == "there's" {
            return matches!(word, "a" | "an" | "some" | "any" | "no")
                || self.is_content(next)
                || (matches!(word, "this" | "these")
                    && self.after(next).is_some_and(|a| self.is_content(a)));
        }
        if LABELS.contains(&subject) {
            return matches!(word, "if" | "when" | "how" | "why" | "what" | "where")
                || (SUBJECTS.contains(&word)
                    && after.is_some()
                    && (self.tokens[self.like].pauses() || !matches!(after_word, "was" | "were")))
                || (self.tokens[self.like].pauses() && is_ing_form(word));
        }
        if self.tokens[self.like].pauses() {
            return false;
        }
        // "It's like trying to read in the dark" compares, "she's like trying to read" does not.
        let acts = matches!(
            be_word,
            "i'm" | "we're" | "you're" | "they're" | "he's" | "she's"
        ) || matches!(
            subject,
            "i" | "we" | "you" | "they" | "he" | "she" | "i've" | "we've" | "you've" | "they've"
        );
        if is_ing_form(word) {
            // "He's not like helping anyone": "any" goes with "not", so the verb is "is helping".
            let denies = self.word_before(self.like) == "not"
                && matches!(after_word, "any" | "anything" | "anyone" | "much");
            return acts || denies;
        }
        if is_ly_adverb(word) {
            return acts || !is_ing_form(after_word);
        }
        if acts
            && matches!(
                word,
                "in" | "on" | "at" | "near" | "still" | "already" | "always" | "never" | "about"
            )
        {
            return true;
        }
        let stands_alone = after.is_none_or(|a| {
            let word = self.word(a);
            !self.is_content(a) && !self.is_amount(a) && !matches!(word, "one" | "ones")
        });
        stands_alone
            && (is_quality(word)
                || (word.len() > 5 && word.ends_with("ed") && !after_word.is_empty()))
    }

    /// Before the verb of a subject, a helper verb or a request: "we can like move it".
    fn before_verb(&self, p: usize, next: usize) -> bool {
        let prev = self.word(p);
        let helper = self.word(self.governor(p));
        let asks = matches!(
            prev,
            "please" | "maybe" | "even" | "only" | "then" | "or" | "and" | "but"
        );
        let helps = MODALS.contains(&helper)
            || matches!(
                helper,
                "to" | "gonna"
                    | "wanna"
                    | "gotta"
                    | "may"
                    | "do"
                    | "does"
                    | "did"
                    | "let's"
                    | "please"
            )
            || helper.ends_with("'ll")
            || prev == "just";
        if !asks && !helps {
            return false;
        }
        let word = self.word(next);
        // "I don't like text that jumps around", "I paint and like work that pays": the noun, not
        // a verb with its object.
        let needs_a_verb = MODALS.contains(&helper)
            || HELPS_A_VERB.contains(&helper)
            || helper == "may"
            || helper.ends_with("'ll");
        if matches!(
            helper,
            "don't" | "didn't" | "doesn't" | "would" | "wouldn't" | "do" | "does" | "did"
        ) || (!needs_a_verb && self.may_be_a_second_verb(p))
        {
            return self.is_surely_a_verb(next);
        }
        if INTENSIFIERS.contains(&word) && matches!(prev, "can" | "could" | "can't" | "won't") {
            return true;
        }
        self.is_verb(next) || (HELPS_A_VERB.contains(&prev) && self.acts_on_it(next))
    }

    /// Any word with "it" or "them" right behind it and nothing said of those: "break it". Only
    /// after a word that a verb must follow, as "I like coffee, it wakes me" holds a noun.
    fn acts_on_it(&self, at: usize) -> bool {
        let Some(object) = self.after(at) else {
            return false;
        };
        let after = self.word_after(object);
        // "To like borrow a tent": a noun has no article right behind it.
        let takes_a_thing = ARTICLES.contains(&self.word(object))
            && !matches!(
                after,
                "" | "lot" | "bit" | "little" | "ton" | "most" | "best" | "least" | "more"
            );
        if takes_a_thing {
            return self.is_content(at)
                && self.word(at).len() > 2
                && !self.word(at).ends_with('s')
                && !is_ing_form(self.word(at))
                && !is_quality(self.word(at));
        }
        self.is_content(at)
            && !self.word(at).ends_with('s')
            && matches!(self.word(object), "it" | "them" | "him" | "me" | "us")
            && !is_finite_verb(after)
            && !(after.len() > 3 && (after.ends_with('s') || after.ends_with("ed")))
            && !is_ing_form(self.word(at))
    }

    /// The word at `at` is a verb in its plain form. One that is also a noun counts only with
    /// its object ("push the", not "push notifications").
    fn is_verb(&self, at: usize) -> bool {
        let word = self.word(at);
        if INTENSIFIERS.contains(&word)
            || is_ly_adverb(word)
            || matches!(
                word,
                "just" | "maybe" | "also" | "never" | "always" | "even"
            )
        {
            return self.after(at).is_some_and(|verb| {
                !INTENSIFIERS.contains(&self.word(verb))
                    && !is_ly_adverb(self.word(verb))
                    && self.is_verb(verb)
            });
        }
        // "It doesn't like close", not "she doesn't like close friends".
        if matches!(
            word,
            "close" | "open" | "fit" | "load" | "respond" | "appear" | "stay"
        ) && matches!(
            self.word_after(at),
            "" | "anymore" | "again" | "yet" | "properly" | "right" | "when" | "if" | "until"
        ) {
            return true;
        }
        if is_plain_verb(word) {
            return true;
        }
        let Some(object) = self.after(at) else {
            return false;
        };
        let object_word = self.word(object);
        if matches!(object_word, "on" | "in" | "off")
            && matches!(
                word,
                "click" | "tap" | "focus" | "hover" | "land" | "log" | "sign" | "work"
            )
        {
            return true;
        }
        let takes = ARTICLES.contains(&object_word)
            || matches!(
                object_word,
                "it" | "me"
                    | "him"
                    | "her"
                    | "them"
                    | "us"
                    | "all"
                    | "both"
                    | "every"
                    | "everything"
                    | "something"
                    | "anything"
                    | "up"
                    | "out"
                    | "back"
                    | "rid"
                    | "into"
                    | "through"
                    | "if"
                    | "whether"
            )
            || (matches!(object_word, "this" | "that" | "these" | "those")
                && !is_finite_verb(self.word_after(object)))
            || self.is_name(object)
            || object_word.starts_with(|c: char| c.is_ascii_digit())
            || matches!(
                object_word,
                "what" | "how" | "off" | "away" | "down" | "along"
            )
            || (matches!(word, "start" | "stop" | "keep" | "try") && is_ing_form(object_word))
            || (word == "go" && matches!(object_word, "to" | "on" | "through"));
        takes
            && (IMPERATIVE_STARTERS.contains(&word)
                || AMBIGUOUS_VERBS.contains(&word)
                || MORE_AMBIGUOUS_VERBS.contains(&word))
    }

    /// `is_verb` where "like" may be the verb itself and the next word a noun with more behind it:
    /// "I like work that matters", "I like email the most". Only a pronoun or a particle shows
    /// that such a word is a verb.
    fn is_surely_a_verb(&self, at: usize) -> bool {
        let word = self.word(at);
        let is_noun_too = IMPERATIVE_STARTERS.contains(&word)
            || AMBIGUOUS_VERBS.contains(&word)
            || MORE_AMBIGUOUS_VERBS.contains(&word);
        self.is_verb(at)
            && (!is_noun_too
                || PLAIN_VERBS.contains(&word)
                || MORE_PLAIN_VERBS.contains(&word)
                || !(ARTICLES.contains(&self.word_after(at))
                    || matches!(
                        self.word_after(at),
                        "this" | "that" | "these" | "those" | "if" | "whether"
                    )))
    }

    /// Between a subject and its verb: "it like needs", "the menu like keeps closing".
    fn after_subject(&self, p: usize, next: usize) -> bool {
        // "I then like opened it": the subject stands before "then".
        let p = match (self.word(p), self.before(p)) {
            ("then" | "just" | "also" | "still", Some(b)) if SUBJECTS.contains(&self.word(b)) => b,
            _ => p,
        };
        let prev = self.word(p);
        let word = self.word(next);
        let after = self.word_after(next);
        let opener = self.word_before(p);
        // "She thinks that like the lid is loose."
        if prev == "that" && TELLS_THAT.contains(&opener) && self.is_a_clause(next) {
            return true;
        }
        if matches!(prev, "that" | "which" | "that's" | "it's")
            && is_finite_verb(word)
            && !SUBJECTS.contains(&after)
        {
            return true;
        }
        if matches!(prev, "he" | "she" | "it" | "this") {
            let opens = matches!(
                opener,
                "" | "and" | "but" | "so" | "because" | "then" | "if" | "when"
            );
            // "It like sits there", "she like asked": no thing is named after "like".
            let acts = opens
                && !self.tokens[self.like].pauses()
                && self.is_content(next)
                && ((word.len() > 3 && word.ends_with('s') && !word.ends_with("ss"))
                    || (word.len() > 4 && word.ends_with("ed")));
            if acts && !after.is_empty() {
                return true;
            }
            return !matches!(
                opener,
                "make"
                    | "makes"
                    | "made"
                    | "do"
                    | "does"
                    | "did"
                    | "doesn't"
                    | "didn't"
                    | "would"
                    | "will"
                    | "might"
                    | "could"
                    | "can"
                    | "should"
                    | "won't"
                    | "let"
                    | "help"
            ) && !SUBJECTS.contains(&after)
                && ((is_finite_verb(word) && (opens || !after.is_empty()) && opener != "leave")
                    || (opens && matches!(word, "just" | "never" | "always" | "says" | "takes"))
                    || self.is_past_verb(next)
                    || (is_ly_adverb(word)
                        && (is_finite_verb(after)
                            || after.ends_with('s')
                            || after.ends_with("ed"))));
        }
        if matches!(prev, "i've" | "we've" | "you've" | "they've") {
            return matches!(
                word,
                "been"
                    | "never"
                    | "already"
                    | "always"
                    | "just"
                    | "got"
                    | "done"
                    | "seen"
                    | "tried"
                    | "had"
                    | "lost"
                    | "gone"
            ) || (word.len() > 4 && word.ends_with("ed"));
        }
        if matches!(prev, "i" | "we" | "you" | "they") {
            // "If you like keep the old one" is "if you like, keep it".
            let opens = matches!(
                opener,
                "" | "and" | "but" | "so" | "because" | "then" | "or" | "also" | "now" | "maybe"
            ) || (matches!(
                opener,
                "if" | "when" | "while" | "where" | "until" | "since"
            ) && prev != "you");
            // "Can you like move it", but "can you like my post".
            let asked = MODALS.contains(&opener) || opener == "did";
            if asked
                && !matches!(
                    opener,
                    "do" | "don't" | "did" | "didn't" | "would" | "wouldn't"
                )
            {
                return self.is_verb(next);
            }
            if asked || matches!(opener, "before" | "after" | "once" | "unless") {
                return self.is_surely_a_verb(next);
            }
            return opens
                && !SUBJECTS.contains(&after)
                && (MODALS.contains(&word)
                    || self.is_surely_a_verb(next)
                    || self.is_past_verb(next));
        }
        // "Tell me like what happened": the one told stands before what is told.
        if matches!(prev, "me" | "us" | "him" | "her" | "them") {
            return matches!(
                opener,
                "tell"
                    | "tells"
                    | "told"
                    | "show"
                    | "shows"
                    | "showed"
                    | "give"
                    | "gives"
                    | "gave"
                    | "send"
                    | "sent"
                    | "ask"
                    | "asked"
            ) && matches!(word, "what" | "how" | "where" | "why" | "who" | "the");
        }
        // A verb of thinking opens a clause: "I was thinking like maybe we wait".
        if prev.ends_with("ing") || matches!(prev, "think" | "thought" | "mean" | "means" | "guess")
        {
            return self.opens_a_clause(next) && !after.is_empty();
        }
        // A single thing "likes", so "the menu like closes" holds no verb "like".
        self.is_content(p)
            && !prev.ends_with('s')
            && !matches!(
                prev,
                "people"
                    | "men"
                    | "women"
                    | "children"
                    | "folks"
                    | "team"
                    | "family"
                    | "look"
                    | "feel"
                    | "sound"
                    | "seem"
                    | "taste"
                    | "smell"
                    | "act"
                    | "something"
                    | "anything"
            )
            && !MORE_PLAIN_VERBS.contains(&prev)
            && !PLAIN_VERBS.contains(&prev)
            && (BEFORE_A_NOUN.contains(&opener)
                || matches!(opener, "this" | "that")
                || ATTRIBUTES.contains(&opener))
            && matches!(
                word,
                "is" | "was"
                    | "has"
                    | "isn't"
                    | "wasn't"
                    | "hasn't"
                    | "doesn't"
                    | "didn't"
                    | "can't"
                    | "won't"
                    | "keeps"
                    | "gets"
                    | "goes"
                    | "looks"
                    | "seems"
                    | "needs"
            )
    }

    /// A verb in the past with what it acts on: "I then like opened it".
    fn is_past_verb(&self, at: usize) -> bool {
        let word = self.word(at);
        if matches!(word, "went" | "got" | "came") {
            return true;
        }
        let past = (word.len() > 4 && word.ends_with("ed"))
            || matches!(
                word,
                "made"
                    | "took"
                    | "saw"
                    | "found"
                    | "gave"
                    | "told"
                    | "put"
                    | "ran"
                    | "did"
                    | "kept"
                    | "left"
                    | "sent"
                    | "wrote"
                    | "broke"
                    | "said"
                    | "threw"
                    | "built"
                    | "set"
            );
        let object = self.word_after(at);
        past && (ARTICLES.contains(&object)
            || matches!(
                object,
                "it" | "me" | "him" | "her" | "them" | "us" | "this" | "that"
            ))
    }

    /// Between a verb that needs an object and that object: "they need like a new folder".
    fn before_object(&self, p: usize, next: usize) -> bool {
        let prev = self.word(p);
        let word = self.word(next);
        match prev {
            "take" | "takes" | "took" | "taking" => {
                return matches!(word, "forever" | "ages") || INTENSIFIERS.contains(&word);
            }
            "follow" | "follows" | "following" => return ATTRIBUTES.contains(&word),
            _ => {}
        }
        if !NEEDS_AN_OBJECT.contains(&prev)
            || self.is_left_open(p)
            || self.is_name(next)
            || AFTER_THE_NOUN_LIKE.contains(&word)
        {
            return false;
        }
        // "A group is created like a limiter" has its object before the verb.
        if ((prev.ends_with("ed") && prev != "need") || matches!(prev, "got" | "gave"))
            && !(SUBJECTS.contains(&self.word_before(p))
                || matches!(
                    self.word_before(p),
                    "have" | "has" | "had" | "just" | "also"
                ))
        {
            return false;
        }
        // "It gets like a sauna in here" compares.
        let turns_into = matches!(prev, "get" | "gets" | "getting" | "got")
            && matches!(
                self.word_before(p),
                "it" | "this" | "that" | "things" | "it's"
            );
        self.is_content(next)
            || self.tokens[self.like].pauses()
            || (!turns_into && (ARTICLES.contains(&word) || word == "one"))
    }

    /// After a word that joins clauses: "because like we never set it", "but like please wait".
    fn after_joiner(&self, p: usize, next: usize) -> bool {
        let prev = self.word(p);
        let word = self.word(next);
        let after = self.word_after(next);
        let as_someone_did = REPORTED_AFTER_LIKE.contains(&after);
        // "But like this page, it scrolls" compares, "but like this is broken" does not.
        let points = matches!(word, "this" | "that") && !is_finite_verb(after);
        let pauses_soon = (next..self.tokens.len())
            .take(5)
            .take_while(|&k| k == next || !self.tokens[k - 1].ends_sentence())
            .any(|k| self.tokens[k].pauses());
        if matches!(
            prev,
            "because"
                | "if"
                | "when"
                | "while"
                | "until"
                | "since"
                | "unless"
                | "though"
                | "although"
                | "whether"
                | "where"
        ) {
            return !as_someone_did
                && !points
                && !matches!(after, "was" | "were")
                && (SUBJECTS.contains(&word)
                    || matches!(word, "this" | "that" | "there")
                    || (ARTICLES.contains(&word) && !pauses_soon)
                    || self.is_noun_clause(next));
        }
        if !matches!(
            prev,
            "and" | "but" | "or" | "so" | "then" | "well" | "maybe" | "plus"
        ) {
            return false;
        }
        // "I tried it and like the colors": the subject before may have "like" as its second verb.
        if matches!(prev, "and" | "but" | "or") && self.may_be_a_second_verb(p) {
            return self.asks(next)
                || self.opens_a_clause(next)
                || self.is_noun_clause(next)
                || (is_finite_verb(word) && !SUBJECTS.contains(&after))
                || (matches!(word, "we" | "they" | "it" | "it's" | "there")
                    && !as_someone_did
                    && (is_finite_verb(after) || CLAUSE_VERBS.contains(&after)));
        }
        if self.asks(next)
            || self.opens_a_clause(next)
            || self.is_noun_clause(next)
            || (is_finite_verb(word) && !SUBJECTS.contains(&after))
            || matches!((word, after), ("kind" | "sort", "of"))
            || matches!(word, "once" | "whenever")
        {
            return true;
        }
        // "I tried it and like it more" holds the verb.
        let takes_a_verb = is_finite_verb(after)
            || CLAUSE_VERBS.contains(&after)
            || after.len() > 3 && (after.ends_with('s') || after.ends_with("ed"));
        if matches!(word, "it" | "you") || (prev == "maybe" && SUBJECTS.contains(&word)) {
            return !as_someone_did
                && !matches!(after, "was" | "were")
                && (takes_a_verb || word.contains('\''));
        }
        if CLAUSE_STARTERS.contains(&word) || IMPERATIVE_STARTERS.contains(&word) {
            return !as_someone_did
                && !points
                && !after.is_empty()
                && !(matches!(prev, "then" | "or") && matches!(after, "was" | "were"));
        }
        if INTENSIFIERS.contains(&word) || is_ly_adverb(word) {
            return !matches!(word, "so" | "way");
        }
        if prev == "maybe" && matches!(word, "a" | "an" | "some" | "another") {
            return true;
        }
        // "Do it like this and like the old one" compares twice.
        let compares_again = (0..p)
            .rev()
            .take_while(|&k| !self.tokens[k].ends_sentence())
            .any(|k| !self.tokens[k].removed && self.word(k) == "like");
        if compares_again {
            return false;
        }
        let stands_alone = self
            .after(next)
            .is_none_or(|a| !self.is_content(a) || prev != "maybe");
        if (ATTRIBUTES.contains(&word) && self.is_content(next))
            || (is_quality(word) && stands_alone)
        {
            return true;
        }
        match word {
            // "And like a fool I agreed" compares.
            "a" | "an" | "some" | "another" => !pauses_soon && !is_sentence_start(self.tokens, p),
            "the" | "my" | "our" | "your" => {
                !pauses_soon
                    && !is_sentence_start(self.tokens, p)
                    && matches!(prev, "and" | "or" | "but")
            }
            _ => false,
        }
    }

    /// A subject with its verb starts at `at`: "it is", "the door is".
    fn is_a_clause(&self, at: usize) -> bool {
        let after = self.word_after(at);
        self.is_noun_clause(at)
            || (matches!(
                self.word(at),
                "i" | "we" | "you" | "they" | "he" | "she" | "it" | "there"
            ) && !REPORTED_AFTER_LIKE.contains(&after)
                // "I said that like you would" compares.
                && self
                    .after(at)
                    .is_some_and(|verb| self.after(verb).is_some())
                && (is_finite_verb(after) || matches!(after, "are" | "am" | "were" | "have")))
    }

    /// Someone who can like a thing stands in the sentence before the word at `p`.
    fn may_be_a_second_verb(&self, p: usize) -> bool {
        (0..p)
            .rev()
            .take_while(|&k| !self.tokens[k].ends_sentence())
            .filter(|&k| !self.tokens[k].removed)
            .any(|k| {
                let word = self.word(k);
                let who = word
                    .strip_suffix("'ve")
                    .or_else(|| word.strip_suffix("'d"))
                    .unwrap_or(word);
                matches!(
                    who,
                    "i" | "we" | "you" | "they" | "people" | "users" | "everyone"
                )
            })
    }

    /// A noun with its verb: "the server crashes", "the user taps the card".
    fn is_noun_clause(&self, next: usize) -> bool {
        if !ARTICLES.contains(&self.word(next)) {
            return false;
        }
        let Some(noun) = self.after(next) else {
            return false;
        };
        let mut at = noun;
        for _ in 0..2 {
            let Some(verb) = self.after(at) else {
                return false;
            };
            let word = self.word(verb);
            let object = self.word_after(verb);
            // "The way it", "the one that works", "the logo Ana has".
            if SUBJECTS.contains(&word)
                || matches!(word, "that" | "which" | "who")
                || self.is_name(verb)
            {
                return false;
            }
            if is_finite_verb(word) || matches!(word, "are" | "were") {
                return true;
            }
            if word.len() > 3
                && word.ends_with('s')
                && self.is_content(verb)
                && (ARTICLES.contains(&object) || matches!(object, "it" | "them" | "me" | "you"))
            {
                return true;
            }
            at = verb;
        }
        false
    }

    /// Between a word of degree and its adjective: "too like bright".
    fn before_degree(&self, p: usize, next: usize) -> bool {
        matches!(
            self.word(p),
            "too" | "very" | "super" | "pretty" | "extremely" | "completely"
        ) && (self.tokens[self.like].pauses()
            || ATTRIBUTES.contains(&self.word(next))
            || is_quality(self.word(next)))
    }
}

/// A determiner or an adjective that opens a noun phrase.
pub(super) fn starts_a_noun_phrase(word: &str) -> bool {
    ARTICLES.contains(&word) || ATTRIBUTES.contains(&word)
}

/// A verb in its plain form that is no noun.
pub(crate) fn is_plain_verb(word: &str) -> bool {
    PLAIN_VERBS.contains(&word)
        || MORE_PLAIN_VERBS.contains(&word)
        // "Optimize", "simplify".
        || (word.len() > 6 && (word.ends_with("ize") || word.ends_with("ify")))
}

/// A verb, or an adjective before its noun: what comes next completes it.
pub(super) fn may_take_an_object(word: &str) -> bool {
    word.ends_with("ed")
        || word.ends_with("ing")
        || word.ends_with("ly")
        || ATTRIBUTES.contains(&word)
        || NEEDS_AN_OBJECT.contains(&word)
        || PLAIN_VERBS.contains(&word)
        || MORE_PLAIN_VERBS.contains(&word)
        || IMPERATIVE_STARTERS.contains(&word)
        || AMBIGUOUS_VERBS.contains(&word)
        || MORE_AMBIGUOUS_VERBS.contains(&word)
        || matches!(
            word,
            "made"
                | "took"
                | "saw"
                | "found"
                | "told"
                | "ran"
                | "kept"
                | "left"
                | "sent"
                | "wrote"
                | "broke"
                | "built"
                | "says"
                | "makes"
                | "keeps"
                | "shows"
                | "like"
                | "takes"
                | "looks"
                | "feels"
                | "seems"
                | "sounds"
                | "also"
        )
}

/// A verb nobody stops after: "we need", "want to buy".
pub(crate) fn names_what_it_takes(word: &str) -> bool {
    NEEDS_AN_OBJECT.contains(&word) || TAKES_A_THING.contains(&word)
}

fn is_finite_verb(word: &str) -> bool {
    MODALS.contains(&word)
        || matches!(
            word,
            "is" | "isn't"
                | "does"
                | "was"
                | "wasn't"
                | "has"
                | "hasn't"
                | "needs"
                | "works"
                | "looks"
                | "breaks"
                | "keeps"
                | "gets"
                | "goes"
                | "seems"
                | "makes"
                | "wants"
                | "shows"
        )
}

/// An adjective that says what something is: "weird", "careful", "nervous".
pub(super) fn is_quality(word: &str) -> bool {
    QUALITIES.contains(&word)
        || (word.len() > 6
            && ["ful", "ous", "able", "ible", "less"]
                .iter()
                .any(|end| word.ends_with(end))
            && !matches!(word, "vegetable" | "mouthful" | "handful" | "spoonful"))
}

/// "Weirdly", "slowly": an adverb of manner, not "family" or "daily".
pub(super) fn is_ly_adverb(word: &str) -> bool {
    word.len() > 4
        && word.ends_with("ly")
        && !matches!(
            word,
            "reply"
                | "apply"
                | "imply"
                | "early"
                | "daily"
                | "silly"
                | "jelly"
                | "belly"
                | "bully"
                | "rally"
                | "tally"
                | "holly"
                | "curly"
                | "hilly"
                | "chilly"
                | "smelly"
                | "family"
                | "supply"
                | "assembly"
                | "friendly"
                | "likely"
                | "weekly"
                | "monthly"
                | "yearly"
                | "hourly"
                | "nightly"
                | "lovely"
                | "anomaly"
                | "butterfly"
                | "italy"
                | "elderly"
                | "costly"
                | "lonely"
                | "deadly"
                | "orderly"
                | "multiply"
                | "comply"
                | "timely"
                | "lively"
                | "quarterly"
                | "homely"
                | "monopoly"
                | "july"
        )
}

pub(super) fn is_ing_form(word: &str) -> bool {
    word.len() > 4
        && word.ends_with("ing")
        && !matches!(
            word,
            "thing"
                | "bring"
                | "string"
                | "spring"
                | "nothing"
                | "something"
                | "anything"
                | "everything"
                | "morning"
                | "evening"
                | "ceiling"
                | "swing"
                | "sting"
                | "sling"
                | "during"
                | "plumbing"
                | "pudding"
                | "wedding"
                | "lightning"
        )
}

/// Words that follow a "like" that compares, or that say how or when: "like new", "like before".
const AFTER_A_COMPARING_LIKE: &[&str] = &[
    "always",
    "anybody",
    "anyone",
    "anything",
    "before",
    "crazy",
    "ever",
    "everybody",
    "everyone",
    "everything",
    "hell",
    "mad",
    "magic",
    "myself",
    "never",
    "new",
    "nobody",
    "normal",
    "nothing",
    "now",
    "one",
    "ones",
    "shit",
    "so",
    "somebody",
    "someone",
    "something",
    "that",
    "today",
    "tomorrow",
    "too",
    "usual",
    "yesterday",
    "yourself",
];

const UNITS_OF_TIME: &[&str] = &[
    "day", "days", "hour", "hours", "minute", "minutes", "month", "months", "second", "seconds",
    "week", "weeks", "year", "years",
];

const ARTICLES: &[&str] = &[
    "a", "an", "another", "his", "its", "my", "our", "some", "the", "their", "your",
];

/// Words that a noun must follow, so the "like" after one is no verb and compares nothing.
const BEFORE_A_NOUN: &[&str] = &[
    "a", "an", "another", "each", "every", "his", "its", "my", "our", "the", "their", "your",
];

/// What follows the noun "like" ("the like button", "a like count") or its old adjective ("in a
/// like manner").
const AFTER_THE_NOUN_LIKE: &[&str] = &[
    "action",
    "amount",
    "animation",
    "api",
    "button",
    "buttons",
    "came",
    "comes",
    "count",
    "counter",
    "counts",
    "endpoint",
    "event",
    "events",
    "feature",
    "icon",
    "kind",
    "limit",
    "list",
    "manner",
    "mind",
    "minded",
    "notification",
    "notifications",
    "number",
    "operator",
    "pattern",
    "query",
    "rate",
    "ratio",
    "reaction",
    "row",
    "state",
    "status",
    "system",
    "table",
    "total",
    "way",
];

/// Words after which "this" and "that" point at the noun that follows. After "treat", "use" or
/// "do" they stand alone, and "like" compares.
const BEFORE_A_POINTED_NOUN: &[&str] = &[
    "all", "about", "add", "adds", "create", "created", "creates", "for", "from", "get", "gets",
    "got", "had", "has", "have", "in", "into", "is", "need", "needs", "of", "on", "see", "there's",
    "want", "was", "with",
];

/// Adjectives that stand before a noun, not nouns themselves.
const ATTRIBUTES: &[&str] = &[
    "actual",
    "basic",
    "beautiful",
    "best",
    "better",
    "big",
    "bigger",
    "biggest",
    "broken",
    "certain",
    "clean",
    "clear",
    "cool",
    "correct",
    "crazy",
    "current",
    "custom",
    "dedicated",
    "different",
    "easy",
    "empty",
    "entire",
    "exact",
    "extra",
    "fake",
    "fancy",
    "fast",
    "final",
    "first",
    "fresh",
    "full",
    "giant",
    "good",
    "great",
    "hidden",
    "huge",
    "important",
    "initial",
    "interesting",
    "last",
    "little",
    "live",
    "long",
    "low",
    "main",
    "major",
    "massive",
    "minor",
    "modern",
    "nasty",
    "new",
    "next",
    "nice",
    "normal",
    "odd",
    "old",
    "older",
    "only",
    "overall",
    "particular",
    "perfect",
    "proper",
    "quick",
    "random",
    "real",
    "regular",
    "right",
    "same",
    "second",
    "separate",
    "short",
    "similar",
    "simple",
    "single",
    "slight",
    "small",
    "smaller",
    "solid",
    "special",
    "specific",
    "standard",
    "strange",
    "strong",
    "stupid",
    "subtle",
    "terrible",
    "third",
    "tiny",
    "total",
    "typical",
    "ugly",
    "usable",
    "useful",
    "weird",
    "whole",
    "wrong",
];

/// Adjectives that say what something is: "it's like weird".
const QUALITIES: &[&str] = &[
    "angry",
    "annoying",
    "awesome",
    "awful",
    "awkward",
    "bad",
    "big",
    "blank",
    "blurry",
    "boring",
    "broken",
    "buggy",
    "cheap",
    "clean",
    "clunky",
    "cold",
    "confused",
    "confusing",
    "cool",
    "crooked",
    "cute",
    "dark",
    "dead",
    "different",
    "difficult",
    "dirty",
    "disabled",
    "disgusting",
    "done",
    "dumb",
    "easy",
    "empty",
    "enabled",
    "expensive",
    "fast",
    "fine",
    "flat",
    "full",
    "funny",
    "gone",
    "good",
    "grainy",
    "great",
    "gross",
    "green",
    "blue",
    "gray",
    "black",
    "white",
    "bright",
    "clever",
    "smart",
    "intelligent",
    "consistent",
    "private",
    "public",
    "active",
    "inactive",
    "interactive",
    "aggressive",
    "automatic",
    "dynamic",
    "static",
    "generic",
    "optional",
    "minimal",
    "native",
    "intense",
    "sharp",
    "soft",
    "loose",
    "tight",
    "thick",
    "thin",
    "tall",
    "steady",
    "stable",
    "unstable",
    "optimized",
    "happy",
    "hard",
    "heavy",
    "hidden",
    "hot",
    "huge",
    "impossible",
    "insane",
    "invisible",
    "laggy",
    "large",
    "late",
    "loud",
    "low",
    "messy",
    "missing",
    "nice",
    "noisy",
    "obvious",
    "odd",
    "off",
    "ok",
    "okay",
    "old",
    "outdated",
    "perfect",
    "perfectly",
    "quick",
    "ready",
    "red",
    "responsive",
    "ridiculous",
    "sad",
    "scary",
    "short",
    "sick",
    "silly",
    "simple",
    "slow",
    "small",
    "smooth",
    "stale",
    "strange",
    "stuck",
    "stupid",
    "terrible",
    "tiny",
    "tired",
    "transparent",
    "ugly",
    "unique",
    "unusable",
    "useless",
    "visible",
    "warm",
    "weak",
    "weird",
    "wide",
    "wild",
    "wrong",
];

/// Prepositions that are no part of a verb such as "log in" or "turn on".
const TAKES_AN_OBJECT: &[&str] = &[
    "about", "at", "between", "by", "during", "for", "from", "into", "of", "than", "via", "with",
    "without",
];

/// Words before "to" and a verb that open no relative clause: "want to look for", "how to ask for".
const BEFORE_AN_INFINITIVE: &[&str] = &[
    "able",
    "agreed",
    "about",
    "actually",
    "ahead",
    "already",
    "basically",
    "begin",
    "came",
    "decided",
    "easy",
    "forget",
    "forgot",
    "going",
    "good",
    "got",
    "happy",
    "hard",
    "have",
    "having",
    "help",
    "hoping",
    "like",
    "literally",
    "looking",
    "maybe",
    "need",
    "needed",
    "needs",
    "now",
    "obviously",
    "plan",
    "planning",
    "possible",
    "probably",
    "ready",
    "really",
    "remember",
    "said",
    "say",
    "start",
    "started",
    "supposed",
    "sure",
    "tell",
    "think",
    "today",
    "tried",
    "try",
    "trying",
    "used",
    "want",
    "wanted",
    "wants",
];

/// Words that a verb must follow.
const HELPS_A_VERB: &[&str] = &[
    "to", "gonna", "wanna", "gotta", "can", "could", "should", "will", "let's", "please",
];

/// Verbs whose "that" opens a clause.
const TELLS_THAT: &[&str] = &[
    "know", "say", "saying", "says", "said", "see", "sure", "think", "thinks", "thought",
];

/// Verbs that take something to a place or a person.
const MOVES_TO: &[&str] = &[
    "belongs", "change", "changed", "connect", "export", "give", "gave", "go", "goes", "listen",
    "move", "moved", "moves", "point", "points", "send", "sends", "sent", "switch", "switched",
    "talk", "talked", "upload", "went",
];

const BE_FORMS: &[&str] = &[
    "are", "aren't", "be", "been", "being", "gets", "getting", "he's", "i'm", "is", "isn't",
    "it's", "she's", "that's", "there's", "they're", "was", "wasn't", "we're", "were", "weren't",
    "you're",
];

/// What "is like" explains and does not compare: "the problem is like when it's empty".
const LABELS: &[&str] = &[
    "catch", "concern", "goal", "idea", "issue", "part", "point", "problem", "question", "reason",
    "thing", "things",
];

/// Openers that make a pause before "like" one of speech: "also, like we never tested".
const INTRODUCTIONS: &[&str] = &[
    "actually", "also", "anyway", "anyways", "honestly", "no", "off", "okay", "right", "so",
    "well", "yeah", "yes",
];

/// Words that start a clause and that "like" cannot take: "but like please wait".
const OPENS_AFTER_LIKE: &[&str] = &[
    "actually",
    "basically",
    "because",
    "come",
    "honestly",
    "let",
    "let's",
    "literally",
    "maybe",
    "obviously",
    "okay",
    "please",
    "probably",
    "seriously",
    "yeah",
];

/// Verbs that make "I" or "we" after "like" a clause of its own.
const CLAUSE_VERBS: &[&str] = &[
    "can",
    "can't",
    "cannot",
    "could",
    "couldn't",
    "don't",
    "doesn't",
    "feel",
    "guess",
    "have",
    "just",
    "keep",
    "know",
    "mean",
    "need",
    "really",
    "should",
    "shouldn't",
    "think",
    "want",
    "will",
    "won't",
];

/// Verbs, in the forms that no passive has, that say nothing without the thing they are done to.
const TAKES_A_THING: &[&str] = &[
    "bring",
    "buy",
    "include",
    "make",
    "making",
    "take",
    "taking",
    "understand",
    "use",
    "using",
];

const NEEDS_AN_OBJECT: &[&str] = &[
    "add", "added", "adding", "adds", "create", "created", "creates", "creating", "find", "gave",
    "get", "gets", "getting", "give", "gives", "giving", "got", "had", "has", "have", "having",
    "include", "included", "includes", "need", "needed", "needs", "want", "wanted", "wants",
];

/// Verbs in their plain form, besides `PLAIN_VERBS`, that are no noun either.
const MORE_PLAIN_VERBS: &[&str] = &[
    "allow",
    "arrive",
    "ask",
    "avoid",
    "begin",
    "borrow",
    "buy",
    "choose",
    "consider",
    "continue",
    "convert",
    "create",
    "decide",
    "delete",
    "describe",
    "enable",
    "ensure",
    "explain",
    "extract",
    "follow",
    "forget",
    "generate",
    "happen",
    "hear",
    "implement",
    "improve",
    "include",
    "install",
    "learn",
    "listen",
    "lose",
    "maintain",
    "pick",
    "prevent",
    "provide",
    "receive",
    "recommend",
    "remember",
    "remind",
    "remove",
    "replace",
    "say",
    "select",
    "send",
    "speak",
    "spend",
    "suggest",
    "teach",
    "throw",
    "write",
];

/// Verbs, besides `AMBIGUOUS_VERBS`, that are nouns too and need their object to count.
const MORE_AMBIGUOUS_VERBS: &[&str] = &[
    "attach",
    "block",
    "click",
    "combine",
    "connect",
    "cover",
    "crop",
    "cut",
    "download",
    "email",
    "export",
    "fill",
    "filter",
    "force",
    "grab",
    "group",
    "help",
    "highlight",
    "hit",
    "hold",
    "import",
    "link",
    "log",
    "map",
    "mark",
    "mention",
    "name",
    "pay",
    "place",
    "play",
    "post",
    "press",
    "print",
    "pull",
    "record",
    "report",
    "reset",
    "resize",
    "restart",
    "reuse",
    "scan",
    "scroll",
    "search",
    "share",
    "skip",
    "sort",
    "spell",
    "step",
    "store",
    "swap",
    "tag",
    "talk",
    "text",
    "touch",
    "track",
    "train",
    "trigger",
    "upload",
    "wait",
    "walk",
    "watch",
    "work",
    "zoom",
];
