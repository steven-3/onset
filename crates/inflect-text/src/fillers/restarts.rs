//! A sentence the speaker opened, dropped and opened again, with other words between the two
//! tries or with another subject. Each rule names the sign that the first try was given up; a
//! first try that could stand by itself stays.

use super::commas::is_auxiliary;
use super::{
    INCOMPLETE_PHRASE_TAILS, SUBJECTS, Token, is_function_stutter_word, is_negated, is_plain_verb,
    is_sentence_start, is_subject_contraction, opens_with_a_verb, subject_root,
};
use crate::common_words::is_common_english_word;

/// Runs on compacted tokens, so the word after another is the next token.
pub(super) fn remove_restarts(tokens: &mut [Token<'_>], arena: &str) {
    let mut i = 0;
    while i + 1 < tokens.len() {
        let end = dropped_subject(tokens, i, arena)
            .or_else(|| tried_again(tokens, i, arena))
            .or_else(|| broken_off_word(tokens, i, arena))
            .or_else(|| half_said_word(tokens, i, arena))
            .or_else(|| asked_with_another_word(tokens, i, arena))
            .or_else(|| opened_before_a_condition(tokens, i, arena))
            .or_else(|| takes_the_other_one(tokens, i, arena))
            .or_else(|| said_again_in_full(tokens, i, arena))
            .or_else(|| with_another_modal(tokens, i, arena))
            .or_else(|| named_who_again(tokens, i, arena));
        if let Some(end) = end {
            tokens[end].transfer_cap |= is_sentence_start(tokens, i)
                && (tokens[i].starts_uppercase() || tokens[i].transfer_cap);
            tokens[end].gap_before = tokens[i].gap_before;
            for tok in &mut tokens[i..end] {
                tok.removed = true;
            }
            // "People would just, they'd just leave" has no pause left.
            if i > 0 && tokens[i - 1].lower_str(arena) == tokens[end - 1].lower_str(arena) {
                tokens[i - 1].strip_trailing_comma();
            }
            i = end;
        } else {
            i += 1;
        }
    }
}

/// "Maybe we could, maybe we should ask": the same start with another modal verb, and the first one
/// has no verb of its own. Only after a "maybe", for "now you can, now you must choose" and "yes we
/// can, yes we will win" say both.
fn with_another_modal(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let word = |at: usize| tokens.get(at).map_or("", |tok| tok.lower_str(arena));
    let may = |word: &str| matches!(word, "can" | "could" | "may" | "might" | "should");
    if !opens_a_clause(tokens, i, arena) || word(i) != "maybe" {
        return None;
    }
    (2..=3).find_map(|count| {
        let (one, again) = (i + count, i + count + 1);
        let two = again + count;
        let verb = word(two + 1);
        (in_one_go(tokens, i, two + 1)
            && same_words(tokens, i, again, count, arena)
            && (i..one).any(|at| SUBJECTS.contains(&word(at)))
            && may(word(one))
            && may(word(two))
            && word(one) != word(two)
            && !is_negated(word(one))
            && !is_negated(word(two))
            && tokens[one].pauses()
            && (i..one).all(|at| !tokens[at].pauses())
            && (!tokens[two].ends_comma() || tokens[two].had_hesitation_after)
            && (is_plain_verb(verb) || opens_with_a_verb(verb, Some(word(two + 2)))))
        .then_some(again)
    })
}

/// "People would just, they'd just leave": who it is stays, and the second try only says it again.
/// The words that go are the short ones. Only where both surely name the same: "I would never, he'd
/// never do that" corrects who is meant, and "Rosa would never, she'd never" may.
fn named_who_again(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let word = |at: usize| tokens.get(at).map_or("", |tok| tok.lower_str(arena));
    let who = word(i.checked_sub(3)?);
    let (again, short) = word(i).split_once('\'')?;
    let same_verb = matches!((word(i - 2), short), ("would", "d") | ("will", "ll"));
    // "Lucas would never, they'd never": a name that ends like many, unless a word before it or
    // the singular says that it is none.
    let one = who
        .strip_suffix('s')
        .filter(|one| who.len() > 3 && !one.ends_with('s'));
    let some = matches!(
        i.checked_sub(4).map_or("", word),
        "the" | "these" | "those" | "some" | "my" | "our" | "your" | "his" | "her" | "their"
    );
    let many = matches!(who, "people" | "children" | "men" | "women")
        || one.is_some_and(|one| some || is_known_word(one));
    let same_one = SUBJECTS.contains(&again) && (again == who || (again == "they" && many));
    (tokens[i - 1].pauses()
        && word(i - 1) == word(i + 1)
        && matches!(
            word(i - 1),
            "just" | "probably" | "really" | "never" | "always"
        )
        && same_verb
        && same_one
        && in_one_go(tokens, i - 3, i + 2))
    .then_some(i + 2)
}

/// Words that open a clause before its subject and stay when the subject is dropped.
fn joins(word: &str) -> bool {
    matches!(word, "and" | "but" | "so" | "or" | "because" | "then")
}

/// A clause may start at `i`: a sentence does, a pause stands before it, or a word that joins
/// clauses stands there and starts one itself.
pub(super) fn opens_a_clause(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let starts = |at: usize| is_sentence_start(tokens, at) || tokens[at - 1].ends_comma();
    starts(i) || (joins(tokens[i - 1].lower_str(arena)) && starts(i - 1))
}

/// The words from `from` to `to`, with nothing between them that ends a line, a sentence, or
/// stands in quotes.
pub(super) fn in_one_go(tokens: &[Token<'_>], from: usize, to: usize) -> bool {
    to < tokens.len()
        && tokens[from..=to].iter().all(|t| !t.protected && !t.removed)
        && tokens[from..to].iter().all(|t| !t.ends_sentence())
        && tokens[from + 1..=to]
            .iter()
            .all(|t| !t.has_newline_before())
}

fn same_words(tokens: &[Token<'_>], a: usize, b: usize, count: usize, arena: &str) -> bool {
    (0..count).all(|k| tokens[a + k].lower_str(arena) == tokens[b + k].lower_str(arena))
}

/// "It, uh, you can hear the birds": a subject, a hesitation, and another subject with its
/// verb. "You, um, I need a hand" calls someone.
fn dropped_subject(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let root = subject_root(tokens[i].lower_str(arena)).filter(|&root| root != "you")?;
    let next = tokens.get(i + 1)?;
    let word = next.lower_str(arena);
    let another = SUBJECTS.contains(&word) && subject_root(word) != Some(root);
    let goes_on = !next.ends_sentence() && !next.ends_comma() && i + 2 < tokens.len();
    // "He, um, I think, is late" says who thinks so. "It, uh, I think we should go" starts over.
    let thinks = matches!(
        tokens.get(i + 2).map_or("", |tok| tok.lower_str(arena)),
        "think" | "guess" | "believe" | "suppose" | "hope" | "assume" | "suspect"
    );
    if thinks
        && (tokens[i + 2].pauses()
            || tokens
                .get(i + 3)
                .is_some_and(|tok| subject_root(tok.lower_str(arena)).is_none()))
    {
        return None;
    }
    (tokens[i].had_hesitation_after
        && another
        && goes_on
        && in_one_go(tokens, i, i + 1)
        && opens_a_clause(tokens, i, arena))
    .then_some(i + 1)
}

/// "I don't really feel I, I feel we should": the subject and its verb come again right after a
/// clause that stopped at a new subject.
fn tried_again(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let root = subject_root(tokens[i].lower_str(arena))?;
    if !opens_a_clause(tokens, i, arena) {
        return None;
    }
    (i + 3..(i + 8).min(tokens.len().saturating_sub(2))).find(|&again| {
        let (verb, stopped) = (again - 2, again - 1);
        tokens[again + 1].lower_str(arena) == tokens[verb].lower_str(arena)
            && subject_root(tokens[again].lower_str(arena)) == Some(root)
            && is_open_subject(tokens, stopped, arena)
            && !is_function_stutter_word(tokens[verb].lower_str(arena))
            && in_one_go(tokens, i, again + 1)
    })
}

/// A subject at `at` that no verb follows before the pause. "It" and "you" may end a clause.
fn is_open_subject(tokens: &[Token<'_>], at: usize, arena: &str) -> bool {
    matches!(
        tokens[at].lower_str(arena),
        "i" | "we" | "he" | "she" | "they"
    ) && tokens[at].pauses()
}

/// "I don't really think I, I want to": the "I" may be said twice, or the clause given up. The
/// pause shows it, where "I don't really think I want to" would say the opposite.
pub(super) fn gives_up_a_denial(tokens: &[Token<'_>], at: usize, arena: &str) -> bool {
    at > 0
        && is_open_subject(tokens, at, arena)
        && !is_function_stutter_word(tokens[at - 1].lower_str(arena))
        && (0..at)
            .rev()
            .take(6)
            .take_while(|&k| !tokens[k].ends_sentence() && !tokens[k].ends_comma())
            .any(|k| is_negated(tokens[k].lower_str(arena)))
}

/// "What fo- I saw": the recognizer writes a word that broke off with a dash, and a clause goes on
/// after it. "Pre- and post-war" and "pre- combined" are whole. "The pro- they protested" loses
/// its article too, or keeps both.
fn broken_off_word(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let is_article = |at: usize| {
        matches!(
            tokens[at].lower_str(arena),
            "the" | "a" | "an" | "my" | "our" | "your"
        )
    };
    if is_article(i) {
        return after_half_a_word(tokens, i + 1, arena)
            .filter(|&end| opens_a_clause(tokens, i, arena) && in_one_go(tokens, i, end));
    }
    after_half_a_word(tokens, i, arena).filter(|_| i == 0 || !is_article(i - 1))
}

fn after_half_a_word(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let next = tokens.get(i + 1)?.lower_str(arena);
    let half = tokens[i].lower_str(arena).strip_suffix('-')?;
    let is_half = half.len() > 1 && half.bytes().all(|b| b.is_ascii_lowercase());
    (is_half
        && !is_known_word(half)
        && !tokens[i].starts_uppercase()
        && tokens[i].trailing.is_empty()
        && SUBJECTS.contains(&next)
        && in_one_go(tokens, i, i + 1))
    .then_some(i + 1)
}

/// "I think, rem I remember the shop": the start of a word at the start of a clause, and the
/// whole word right after its subject or after a hesitation.
fn half_said_word(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let said = tokens[i].lower_str(arena);
    let half = said.trim_end_matches('-');
    if !(2..=5).contains(&half.len())
        || !half.bytes().all(|b| b.is_ascii_lowercase())
        || tokens[i].starts_uppercase()
        || is_known_word(half)
        || !opens_a_clause(tokens, i, arena)
    {
        return None;
    }
    let next = tokens.get(i + 1)?;
    let whole = if SUBJECTS.contains(&next.lower_str(arena)) {
        i + 2
    } else if tokens[i].had_hesitation_after {
        i + 1
    } else {
        return None;
    };
    let word = tokens.get(whole)?.lower_str(arena);
    (in_one_go(tokens, i, whole) && word.len() > half.len() + 1 && word.starts_with(half))
        .then_some(i + 1)
}

pub(super) fn is_known_word(word: &str) -> bool {
    is_common_english_word(word) || crate::smart::is_spoken_english_word(word)
}

/// "What is where is the nearest shop?": the question begins again with another question word
/// and the same verb.
fn asked_with_another_word(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let word = |k: usize| tokens.get(k).map_or("", |t| t.lower_str(arena));
    let asks = |word: &str| matches!(word, "what" | "where" | "when" | "who" | "why" | "how");
    let ends_as_one = tokens[i..]
        .iter()
        .find(|t| t.ends_sentence())
        .is_some_and(|t| t.terminal_punct() == Some('?'));
    (asks(word(i))
        && asks(word(i + 2))
        && word(i) != word(i + 2)
        && is_auxiliary(word(i + 1))
        && word(i + 1) == word(i + 3)
        && !word(i + 4).is_empty()
        && !is_auxiliary(word(i + 4))
        && ends_as_one
        && in_one_go(tokens, i, i + 4)
        && opens_a_clause(tokens, i, arena))
    .then_some(i + 2)
}

/// "What's the, if we're taking the van, what's the best road?": an opening that stops short,
/// a condition, and the same opening again.
fn opened_before_a_condition(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let first = tokens[i].lower_str(arena);
    let opens = opens_a_question(first) || subject_root(first).is_some();
    if !opens || !opens_a_clause(tokens, i, arena) {
        return None;
    }
    let pause = (i + 1..(i + 5).min(tokens.len())).find(|&k| tokens[k].pauses())?;
    let last = tokens[pause].lower_str(arena);
    let stops_short = INCOMPLETE_PHRASE_TAILS.binary_search(&last).is_ok()
        || (is_auxiliary(tokens[pause - 1].lower_str(arena)) && subject_root(last).is_some());
    let condition = tokens.get(pause + 1)?.lower_str(arena);
    if !stops_short || !matches!(condition, "if" | "when" | "once" | "after" | "before") {
        return None;
    }
    let len = pause + 1 - i;
    let comes_back = (pause + 3..(pause + 16).min(tokens.len())).any(|k| {
        tokens[k - 1].ends_comma()
            && in_one_go(tokens, i, k + len)
            && same_words(tokens, i, k, len, arena)
    });
    comes_back.then_some(pause + 1)
}

fn opens_a_question(word: &str) -> bool {
    let word = word.strip_suffix("'s").unwrap_or(word);
    is_auxiliary(word) || matches!(word, "what" | "how" | "why" | "where" | "who" | "which")
}

/// "My blue card or not blue, my green card": the speaker names a thing, takes one word of it
/// back, and names the other thing the same way.
fn takes_the_other_one(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let word = |k: usize| tokens[k].lower_str(arena);
    if !matches!(
        word(i),
        "the" | "a" | "an" | "my" | "our" | "your" | "his" | "her" | "their" | "this" | "that"
    ) {
        return None;
    }
    let not = (i + 2..(i + 6).min(tokens.len().saturating_sub(3))).find(|&k| word(k) == "not")?;
    let (back, again) = (not + 1, not + 2);
    let joined = matches!(word(not - 1), "or" | "no") || tokens[not - 1].ends_comma();
    let of_it =
        (i + 1..not).any(|k| word(k) == word(back)) && !is_function_stutter_word(word(back));
    (joined
        && of_it
        && tokens[back].ends_comma()
        && word(again) == word(i)
        && !tokens[again].ends_sentence()
        && in_one_go(tokens, i, again))
    .then_some(again)
}

/// "Trouble with forms, with any forms": the same words again right after the pause, with
/// the "any" or "my" the first try left out. Every word of the first try is in the second.
fn said_again_in_full(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let word = |k: usize| tokens.get(k).map_or("", |t| t.lower_str(arena));
    let leads = matches!(
        word(i),
        "about" | "at" | "by" | "for" | "from" | "in" | "into" | "of" | "on" | "to" | "with"
    );
    let named = word(i + 1);
    if !leads
        || i == 0
        || named.is_empty()
        || is_function_stutter_word(named)
        || !tokens[i + 1].ends_comma()
        || word(i + 2) != word(i)
    {
        return None;
    }
    // "On Saturday, on Saturday morning": the second time says when on that day.
    if word(i + 3) == named
        && matches!(
            word(i + 4),
            "morning" | "afternoon" | "evening" | "night" | "am" | "pm" | "o'clock"
        )
        && in_one_go(tokens, i, i + 4)
    {
        return Some(i + 2);
    }
    if word(i + 4) != named
        || !matches!(
            word(i + 3),
            "a" | "an"
                | "any"
                | "her"
                | "his"
                | "my"
                | "our"
                | "some"
                | "the"
                | "their"
                | "these"
                | "this"
                | "those"
                | "your"
        )
        || !in_one_go(tokens, i, i + 4)
    {
        return None;
    }
    // "To work, to my work, and to the shop" lists them.
    let lists = tokens[i + 4].ends_comma()
        && (word(i + 5) == word(i) || matches!(word(i + 5), "and" | "or"));
    (!lists).then_some(i + 2)
}

/// Taking the filler out between `prev` and `next` would set two words side by side that both
/// wait for something else: "it seems to, like, with the lid".
pub(crate) fn collide(prev: &str, next: &str) -> bool {
    let waits = matches!(
        prev,
        "to" | "the" | "a" | "an" | "my" | "your" | "our" | "their" | "its" | "every"
    );
    let elsewhere = matches!(
        next,
        "in" | "on"
            | "with"
            | "for"
            | "of"
            | "at"
            | "from"
            | "by"
            | "into"
            | "and"
            | "but"
            | "or"
            | "so"
            | "because"
            | "if"
            | "when"
            | "is"
            | "are"
            | "was"
            | "were"
            | "that's"
    ) || SUBJECTS.contains(&next);
    waits && elsewhere
}

/// Two subjects in a row that no rule could choose between: "you, I need a hand".
pub(super) fn two_subjects(prev: &str, next: &str) -> bool {
    subject_root(prev).is_some()
        && !is_subject_contraction(prev)
        && SUBJECTS.contains(&next)
        && subject_root(prev) != subject_root(next)
}
