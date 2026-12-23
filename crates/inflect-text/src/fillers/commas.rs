//! The comma where a filler or a repeat was. A filler said between two pauses leaves both commas
//! behind: one stays when a new clause follows ("It broke, you know, we never tested it") or in
//! a list, and none inside a clause ("the, um, shared folder").

use super::like::{may_take_an_object, starts_a_noun_phrase};
use super::restarts::{collide, two_subjects};
use super::{
    LIKE_OBJECT_FOLLOWERS, MODALS, NP_OPENERS, NUMBER_WORDS, SUBJECTS, Token,
    is_function_stutter_word, is_sentence_start, opens_with_a_verb,
};

/// Runs on compacted tokens, so the word after a cut is the next token.
pub(super) fn settle_commas(tokens: &mut [Token<'_>], arena: &str) {
    for i in 0..tokens.len().saturating_sub(1) {
        let cut_here = tokens[i].had_hesitation_after || tokens[i].repeated;
        if !cut_here || !tokens[i].ends_comma() {
            continue;
        }
        if opens_before_a_pause(tokens, i, arena) {
            continue;
        }
        let (word, next) = (tokens[i].lower_str(arena), tokens[i + 1].lower_str(arena));
        // "Is there a way to, um, how do I open it?"
        let asks_anew = word == "to"
            && matches!(next, "how" | "what" | "why" | "where" | "who")
            && tokens
                .get(i + 2)
                .is_some_and(|t| is_auxiliary(t.lower_str(arena)));
        if collide(word, next) || two_subjects(word, next) || asks_anew {
            continue;
        }
        let between_two_pauses = tokens[i].paused_after_cut;
        if needs_more(tokens, i, arena)
            || (between_two_pauses && !new_clause_after(tokens, i, arena))
        {
            tokens[i].strip_trailing_comma();
        }
    }
}

/// The word at `i` cannot end a clause: "the", "we", "to", "should", "can you".
pub(super) fn needs_more(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let word = tokens[i].lower_str(arena);
    let next = tokens.get(i + 1).map_or("", |t| t.lower_str(arena));
    let joins = matches!(next, "and" | "but" | "so" | "or" | "because");
    match word {
        "it" | "you" | "this" | "that" | "these" | "those" | "her" | "there" | "here" => {
            // As an object it can end one: "open it", "told you".
            let before = (i > 0 && !is_sentence_start(tokens, i) && !tokens[i - 1].ends_comma())
                .then(|| tokens[i - 1].lower_str(arena));
            before.is_none_or(|before| {
                (is_auxiliary(before) && asks_with(tokens, i - 1, arena))
                    || matches!(
                        before,
                        "and"
                            | "but"
                            | "so"
                            | "or"
                            | "because"
                            | "if"
                            | "when"
                            | "that"
                            | "then"
                            | "what"
                            | "where"
                            | "how"
                            | "why"
                            | "while"
                            | "until"
                            | "since"
                            | "before"
                            | "after"
                            | "unless"
                    )
            })
        }
        "him" | "them" | "us" | "me" | "in" | "on" | "over" | "through" | "once" | "all"
        | "both" | "still" | "though" | "after" | "before" => false,
        "so" | "then" => true,
        "need" | "needs" | "want" | "wants" | "gonna" | "gotta" | "wanna" | "get" | "have"
        | "has" | "had" | "let's" | "please" => !joins,
        _ => {
            (is_auxiliary(word) || is_function_stutter_word(word)) && !(joins && is_auxiliary(word))
        }
    }
}

/// The helper verb at `at` stands before its subject: "can you", "what did it", not "if you
/// have it".
fn asks_with(tokens: &[Token<'_>], at: usize, arena: &str) -> bool {
    at == 0
        || is_sentence_start(tokens, at)
        || tokens[at - 1].ends_comma()
        || matches!(
            tokens[at - 1].lower_str(arena),
            "and"
                | "but"
                | "so"
                | "or"
                | "what"
                | "how"
                | "why"
                | "when"
                | "where"
                | "who"
                | "which"
        )
}

pub(super) fn is_auxiliary(word: &str) -> bool {
    MODALS.contains(&word)
        || matches!(
            word,
            "am" | "is"
                | "are"
                | "was"
                | "were"
                | "be"
                | "been"
                | "do"
                | "does"
                | "did"
                | "have"
                | "has"
                | "had"
                | "isn't"
                | "aren't"
                | "wasn't"
                | "weren't"
                | "may"
        )
}

/// "Also, what about": an opener that a pause sets off from the sentence it opens.
fn opens_before_a_pause(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let word = tokens[i].lower_str(arena);
    let opens = is_sentence_start(tokens, i)
        || (i > 0
            && is_sentence_start(tokens, i - 1)
            && matches!(tokens[i - 1].lower_str(arena), "and" | "but" | "so" | "or"));
    opens && (OPENERS.contains(&word) || (word.len() > 5 && word.ends_with("ly")))
}

fn new_clause_after(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let word = tokens[i].lower_str(arena);
    let next = &tokens[i + 1];
    let next_word = next.lower_str(arena);
    let after = tokens
        .get(i + 2)
        .filter(|_| !next.ends_sentence() && !next.ends_comma())
        .map(|t| t.lower_str(arena));
    let asks = matches!(next_word, "what" | "how" | "why" | "where" | "who" | "when")
        && after.is_some_and(is_auxiliary);
    if asks || matches!(next_word, "and" | "but" | "so" | "or" | "maybe") {
        return true;
    }
    // "Eggs, um, milk, and bread" and "three, um, four": a list goes on.
    let lists =
        |t: &Token<'_>| t.is_numeric() || NUMBER_WORDS.binary_search(&t.lower_str(arena)).is_ok();
    if lists(&tokens[i]) && lists(next) {
        return true;
    }
    // "That's what he said, um, he said it twice."
    if i > 0 && tokens[i - 1].lower_str(arena) == next_word && after == Some(word) {
        return true;
    }
    if TAKES_A_CLAUSE.contains(&word) {
        // "Saying, like, Hello" quotes.
        return next.starts_uppercase()
            && !next_word.starts_with("i'")
            && next_word != "i"
            && matches!(word, "say" | "says" | "said" | "saying" | "ask" | "asked");
    }
    if names_who(tokens, i, arena) || starts_with_its_verb(tokens, i, next_word, after) {
        return true;
    }
    let own_pause = tokens[i + 1..]
        .iter()
        .take(8)
        .take_while(|t| !t.ends_sentence())
        .position(Token::ends_comma);
    // "Besides, if we ship, we rest" but "what happens when the list is empty".
    if matches!(next_word, "if" | "when" | "because" | "since" | "while") {
        return own_pause.is_some();
    }
    if own_pause.is_some_and(|at| at < 2)
        && (next_word.len() > 2 || next_word == "my")
        && !is_auxiliary(next_word)
        && !next_word.ends_with("ly")
        && !matches!(
            next_word,
            "for"
                | "from"
                | "with"
                | "into"
                | "after"
                | "before"
                | "about"
                | "until"
                | "today"
                | "tomorrow"
                | "yesterday"
                | "that"
                | "too"
                | "again"
        )
    {
        return true;
    }
    if SUBJECTS.contains(&next_word) || CLAUSE_JOINERS.contains(&next_word) {
        return true;
    }
    if is_auxiliary(next_word) {
        return after.is_some_and(|w| SUBJECTS.contains(&w));
    }
    if next_word.len() > 5 && next_word.ends_with("ing") {
        return !is_function_stutter_word(word);
    }
    // "The part, um, that breaks" is one phrase, "it fails, um, that is bad" is two.
    if matches!(next_word, "that" | "this") {
        return after.is_some_and(is_auxiliary);
    }
    // "No gaps, um, good photos" and "the red one, um, some paper": two things, not one.
    if (starts_a_noun_phrase(next_word)
        || matches!(
            next_word,
            "stuff" | "things" | "something" | "just" | "especially"
        ))
        && !may_take_an_object(word)
        && !is_auxiliary(word)
        && !is_function_stutter_word(word)
    {
        return true;
    }
    if LIKE_OBJECT_FOLLOWERS.contains(&next_word) {
        return opens_with_a_subject(tokens, i + 1, arena);
    }
    !word.ends_with("ly") && word != "also" && opens_with_a_verb(next_word, after)
}

/// "Ask the neighbours, um, Pat and Lee": a name after a noun says who that is.
fn names_who(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let (word, next) = (tokens[i].lower_str(arena), &tokens[i + 1]);
    let is_name = next.starts_uppercase() && !SUBJECTS.contains(&next.lower_str(arena));
    is_name
        && i > 0
        && NP_OPENERS
            .binary_search(&tokens[i - 1].lower_str(arena))
            .is_ok()
        && !starts_a_noun_phrase(word)
        && !is_function_stutter_word(word)
}

/// "It rained, you know, people stayed home": a word for people, or any word after a phrase that
/// was cut, with its verb right behind it.
fn starts_with_its_verb(tokens: &[Token<'_>], i: usize, next: &str, after: Option<&str>) -> bool {
    let people = matches!(
        next,
        "people" | "everyone" | "everybody" | "someone" | "somebody" | "nobody"
    );
    (people || tokens[i].phrase_after)
        && !is_function_stutter_word(next)
        && after.is_some_and(|verb| {
            is_auxiliary(verb)
                || (people
                    && (verb.ends_with("ed")
                        || matches!(verb, "went" | "came" | "left" | "said" | "got" | "just")))
        })
}

/// "The tests pass" and "my build is red": a noun with its verb soon after.
fn opens_with_a_subject(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    let mut phrase = tokens[start..].iter().take(5);
    if phrase
        .next()
        .is_none_or(|first| first.ends_comma() || first.ends_sentence())
    {
        return false;
    }
    for tok in phrase {
        let word = tok.lower_str(arena);
        if is_auxiliary(word) {
            return true;
        }
        if tok.ends_comma()
            || tok.ends_sentence()
            || matches!(word, "that" | "which" | "who" | "to")
        {
            return false;
        }
    }
    false
}

/// Words that open a sentence before a pause: "also, what about the footer".
const OPENERS: &[&str] = &[
    "again", "alright", "also", "anyway", "anyways", "finally", "first", "hello", "hey", "hi",
    "look", "no", "now", "oh", "okay", "right", "second", "sorry", "sure", "third", "well", "yeah",
    "yes", "yo",
];

/// Words that open a clause or a phrase of its own, which a pause sets off.
const CLAUSE_JOINERS: &[&str] = &[
    "actually",
    "also",
    "although",
    "anyway",
    "basically",
    "especially",
    "honestly",
    "let",
    "let's",
    "literally",
    "not",
    "obviously",
    "okay",
    "please",
    "right",
    "then",
    "though",
    "unless",
    "which",
    "yeah",
];

/// Verbs that a clause completes, so a pause inside one is no comma: "I think, um, we should".
const TAKES_A_CLAUSE: &[&str] = &[
    "ask",
    "asked",
    "believe",
    "check",
    "feel",
    "figured",
    "guess",
    "hope",
    "know",
    "means",
    "realized",
    "said",
    "say",
    "saying",
    "says",
    "see",
    "sure",
    "suppose",
    "think",
    "thinking",
    "thought",
    "told",
    "wish",
    "wonder",
    "wondering",
];
