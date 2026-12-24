//! How the two sides of a cut are joined, for the word rules, the Prompt cuts and a model's cuts.
//! The comma where a filler or a repeat was. A filler said between two pauses leaves both commas
//! behind: one stays when a new clause follows ("It broke, you know, we never tested it") or in
//! a list, and none inside a clause ("the, um, shared folder").

use super::like::{may_take_an_object, starts_a_noun_phrase};
use super::marks::ends_a_clause_before;
use super::restarts::{collide, two_subjects};
use super::{
    LIKE_OBJECT_FOLLOWERS, MODALS, NP_OPENERS, NUMBER_WORDS, SUBJECTS, Token,
    is_function_stutter_word, is_sentence_start, is_subject_contraction, opens_with_a_verb,
    tokenize,
};

/// Runs on compacted tokens, so the word after a cut is the next token.
pub(super) fn settle_commas(tokens: &mut [Token<'_>], arena: &str) {
    for i in 0..tokens.len().saturating_sub(1) {
        let cut_here = tokens[i].had_hesitation_after || tokens[i].repeated;
        if !cut_here || !tokens[i].pauses() {
            continue;
        }
        let stays = comma_stays(tokens, i, arena);
        if !stays {
            tokens[i].strip_trailing_comma();
        } else if tokens[i].trailing.is_empty() {
            tokens[i].trailing = ",";
        }
    }
}

/// How the text before a cut and the text after it are joined: with a comma, or with nothing.
/// `before` and `after` say whether a comma stood on that side of what was cut.
pub(crate) fn joins_with_a_comma(left: &str, right: &str, before: bool, after: bool) -> bool {
    let text = format!("{left} {right}");
    let (mut tokens, arena) = tokenize(&text);
    let Some(i) = left.split_whitespace().count().checked_sub(1) else {
        return false;
    };
    if i + 1 >= tokens.len() || !(before || after) {
        return false;
    }
    tokens[i].trailing = if before { "," } else { "" };
    tokens[i].had_hesitation_after = true;
    tokens[i].paused_after_cut = after;
    comma_stays(&tokens, i, &arena)
}

/// Whether a comma stands between the words at `i` and `i + 1`, where something was cut and a
/// pause was heard. The pause of the cut word goes with it; one the sentence needs stays, and
/// one comma stays between two sides that would not read on.
fn comma_stays(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let before = tokens[i].ends_comma();
    let after = tokens[i].paused_after_cut;
    let (word, next) = (tokens[i].lower_str(arena), tokens[i + 1].lower_str(arena));
    let after_next = word_after_next(tokens, i, arena);
    if before && opens_before_a_pause(tokens, i, arena) {
        return true;
    }
    // "Before we go on, um, a question": "go on" takes nothing after it. "When I click on, um, a
    // button" does.
    let ends_with_a_particle = i > 0
        && matches!(
            (tokens[i - 1].lower_str(arena), word),
            ("go" | "goes" | "move" | "moves" | "carry", "on") | ("log" | "logs" | "sign", "in")
        );
    if before && ends_with_a_particle && ends_a_clause_before(tokens, i, arena) {
        return true;
    }
    // "Send it to, um, you" is one phrase; "send it to, um, you could call" is not.
    let object = matches!(next, "it" | "you") && collide(word, next) && !is_auxiliary(after_next);
    if tokens[i].had_hesitation_after
        && !object
        && (clash(word, next, after_next) || names_it_again(tokens, i, arena))
    {
        return true;
    }
    // "Too hot, I mean, too spicy": two that both count.
    let again = matches!(next, "too" | "so" | "very" | "more" | "less" | "really")
        && i > 0
        && tokens[i - 1].lower_str(arena) == next
        && tokens[i - 1].trailing.is_empty();
    if again && (before || after) {
        return true;
    }
    if before && after && opens_an_aside(tokens, i, arena) {
        return true;
    }
    if !before || needs_more(tokens, i, arena) {
        return false;
    }
    if after {
        new_clause_after(tokens, i, arena)
    } else {
        !tokens[i].had_hesitation_after || !leads_on(tokens, i, arena)
    }
}

/// "We should, um, I don't know, wait", "the, um, what's it called, the drill" and "the pump, um,
/// that leaks, so": what follows is said beside the sentence or begins it again, and without the
/// comma it would read on.
fn opens_an_aside(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let word = |at: usize| tokens.get(at).map_or("", |tok| tok.lower_str(arena));
    let ends = tokens[i + 1..]
        .iter()
        .take(6)
        .take_while(|tok| !tok.ends_sentence())
        .position(Token::ends_comma);
    let Some(ends) = ends.filter(|&ends| ends > 0) else {
        return false;
    };
    match word(i + 1) {
        "i" => {
            matches!(word(i + 2), "think" | "guess" | "forget" | "dunno")
                || (word(i + 2) == "don't" && word(i + 3) == "know" && ends == 2)
        }
        "what's" | "what" | "how" => {
            (i + 2..=i + 1 + ends).any(|at| matches!(word(at), "called" | "name" | "say"))
        }
        "that" => {
            // Only the first words of the sentence, and a verb after "that".
            let verb = word(i + 2);
            let first = (0..=i).rev().find(|&at| is_sentence_start(tokens, at));
            ends == 1
                && verb.ends_with('s')
                && !verb.ends_with("ss")
                && first.is_some_and(|first| {
                    i - first <= 2 && matches!(word(first), "the" | "my" | "our")
                })
        }
        _ => false,
    }
}

fn word_after_next<'a>(tokens: &[Token<'_>], i: usize, arena: &'a str) -> &'a str {
    let next = &tokens[i + 1];
    tokens
        .get(i + 2)
        .filter(|_| !next.ends_sentence() && !next.ends_comma())
        .map_or("", |t| t.lower_str(arena))
}

/// The words on the two sides of a cut do not fit together: the first waits for something, and
/// what follows is a clause or a question of its own ("it's | is that wrong", "without being |
/// clearly we need a roof", "when | with the lid open").
pub(crate) fn clash(word: &str, next: &str, after: &str) -> bool {
    if collide(word, next) || two_subjects(word, next) {
        return true;
    }
    if matches!(word, "when" | "if" | "because" | "while" | "until") {
        return next == "with";
    }
    // "Which is, I mean, that's just odd".
    if matches!(word, "is" | "was" | "are" | "were")
        && matches!(
            next,
            "that's" | "it's" | "they're" | "he's" | "she's" | "we're" | "i'm" | "there's"
        )
    {
        return true;
    }
    let is_be = is_subject_contraction(word) && (word.ends_with("'s") || word.ends_with("'m"))
        || word.ends_with("'re")
        || matches!(word, "that's" | "there's");
    // "A way to | do that" reads on, "a way to | do you know one" does not.
    let subject_after = if next == "do" {
        matches!(after, "i" | "we" | "you" | "they")
    } else {
        SUBJECTS.contains(&after) || matches!(after, "this" | "that" | "there")
    };
    let asks = is_auxiliary(next) && subject_after;
    let asks_what = matches!(next, "how" | "what" | "why" | "where" | "who") && is_auxiliary(after);
    if is_be {
        return asks;
    }
    let waits = matches!(
        word,
        "to" | "the" | "a" | "an" | "my" | "your" | "our" | "their" | "its" | "every" | "being"
    );
    // "The gate must be | it is too low" and "they want | they need a list".
    let leads = matches!(
        word,
        "without" | "with" | "into" | "from" | "of" | "being" | "be" | "been"
    );
    let has = matches!(word, "have" | "has" | "want" | "wants" | "need" | "needs");
    // "Without it" and "with you" are whole; "without it is" is not. "Where have they been" asks.
    let whole = matches!(next, "it" | "you");
    let subject = SUBJECTS.contains(&next)
        && (!whole || (leads && is_auxiliary(after)))
        && !(has && after == "been");
    let adverb = (next.len() > 4 && next.ends_with("ly")) || matches!(next, "maybe" | "also");
    (waits && (asks || asks_what))
        || ((leads || has) && subject)
        || ((waits || leads || has) && adverb && SUBJECTS.contains(&after))
}

/// "My garden tools, um, hand tools": the same thing named again, more exactly.
fn names_it_again(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let word = tokens[i].lower_str(arena);
    let part_of_a_name = |t: &Token<'_>| {
        let word = t.lower_str(arena);
        !is_function_stutter_word(word) || NP_OPENERS.binary_search(&word).is_ok()
    };
    word.len() > 2
        && word != "that"
        && !is_function_stutter_word(word)
        && !is_auxiliary(word)
        && tokens[i + 1].lower_str(arena) != word
        && (i + 2..tokens.len().min(i + 4)).any(|k| {
            tokens[k].lower_str(arena) == word
                && tokens[i + 1..k]
                    .iter()
                    .all(|t| !t.ends_sentence() && !t.pauses() && part_of_a_name(t))
        })
}

/// The word at `i` belongs to the one after the cut, so the comma between them only marked the
/// pause: "it can even, um bake bread", "bake more, um round loaves".
fn leads_on(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let next = &tokens[i + 1];
    let (word, next_word) = (tokens[i].lower_str(arena), next.lower_str(arena));
    let after = word_after_next(tokens, i, arena);
    // "He left it, um in the yard": the rest of the sentence holds no clause of its own.
    if matches!(
        next_word,
        "of" | "to" | "in" | "for" | "with" | "on" | "at" | "from" | "by" | "into" | "than"
    ) {
        let said_before = |t: &Token<'_>| t.lower_str(arena) == next_word;
        let mut rest = tokens[i + 2..].iter().take(8);
        return !matches!(after, "which" | "whom" | "fact" | "example" | "course")
            && !tokens[..i].iter().rev().take(6).any(said_before)
            && !tokens[i].starts_uppercase()
            && !rest.any(|t| t.ends_comma() || SUBJECTS.contains(&t.lower_str(arena)));
    }
    // "The lid, um is broken", but "the lid, the red one, um is broken" and "is it, um is that".
    if is_auxiliary(next_word) {
        let paused = tokens[..i]
            .iter()
            .rev()
            .take_while(|t| !t.ends_sentence())
            .any(Token::pauses);
        return !paused
            && !after.is_empty()
            && !SUBJECTS.contains(&after)
            && !matches!(after, "this" | "that" | "there" | "the")
            && !is_auxiliary(word);
    }
    if SUBJECTS.contains(&next_word)
        || is_function_stutter_word(next_word)
        || next.starts_uppercase()
        || CLAUSE_JOINERS.contains(&next_word)
    {
        return false;
    }
    // "The main, um hinge", and not "a big, um red barn".
    let after_an_article = i > 0
        && !tokens[i - 1].ends_comma()
        && matches!(
            tokens[i - 1].lower_str(arena),
            "a" | "an" | "the" | "my" | "our" | "your"
        );
    let is_adjective = after_an_article && starts_a_noun_phrase(word);
    let is_verb = opens_with_a_verb(next_word, Some(after))
        || (may_take_an_object(next_word)
            && !starts_a_noun_phrase(next_word)
            && !next_word.ends_with("thing"));
    // "I want more, um people are waiting", but "the best, um part is the end".
    let is_subject = is_auxiliary(after) && !(is_adjective && is_sentence_start(tokens, i - 1));
    match word {
        "even" | "only" | "really" | "very" | "never" | "always" => {
            i > 0 && !tokens[i - 1].ends_comma()
        }
        _ if is_adjective
            || matches!(word, "more" | "another" | "some" | "any" | "many" | "few") =>
        {
            !is_subject
                && !is_verb
                && !(is_adjective && starts_a_noun_phrase(next_word))
                && !next_word.ends_with("ly")
                && next_word != "maybe"
        }
        _ => false,
    }
}

/// The word at `i` cannot end a clause: "the", "we", "to", "should", "can you".
pub(super) fn needs_more(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let word = tokens[i].lower_str(arena);
    let next = tokens.get(i + 1).map_or("", |t| t.lower_str(arena));
    // "It should now, um, start": the verb is still to come.
    if i > 0
        && matches!(
            word,
            "also" | "finally" | "just" | "now" | "soon" | "still" | "then"
        )
        && !tokens[i - 1].ends_comma()
        && MODALS.contains(&tokens[i - 1].lower_str(arena))
        && !SUBJECTS.contains(&next)
        && opens_with_a_verb(next, Some(word_after_next(tokens, i, arena)))
    {
        return true;
    }
    let joins = matches!(next, "and" | "but" | "so" | "or" | "because");
    // "I'd like, um, two rooms."
    if word == "like"
        && i > 0
        && matches!(
            tokens[i - 1].lower_str(arena),
            "i'd" | "we'd" | "would" | "you'd"
        )
    {
        return !joins;
    }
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
        // "In the yard" is one phrase; "we went in, the door was open" is two clauses.
        "in" | "on" | "over" | "through" => {
            starts_a_noun_phrase(next) && !opens_with_a_subject(tokens, i + 1, arena)
        }
        "him" | "them" | "us" | "me" | "once" | "all" | "both" | "still" | "though" | "after"
        | "before" => false,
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

pub(crate) fn is_auxiliary(word: &str) -> bool {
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
    // "Tea, milk, um, bread and jam."
    let one_of_a_row = i > 0 && tokens[i - 1].ends_comma() && !is_function_stutter_word(word);
    if next_word == "etc" || (one_of_a_row && matches!(after, Some("and" | "or"))) {
        return true;
    }
    if closes_a_condition(tokens, i, arena) {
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

/// "If the lid is loose, um, tape it down": the clause a sentence opened with is whole, and the
/// main one follows.
fn closes_a_condition(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let start = (0..=i)
        .rev()
        .find(|&k| is_sentence_start(tokens, k) || (k > 0 && tokens[k - 1].ends_comma()))
        .unwrap_or(0);
    let mut words = tokens[start..i]
        .iter()
        .map(|t| t.lower_str(arena))
        .skip_while(|word| matches!(*word, "and" | "but" | "so"));
    let opens = words.next().is_some_and(|word| {
        matches!(
            word,
            "if" | "when" | "while" | "once" | "since" | "because" | "unless" | "although"
        )
    });
    let (word, next) = (tokens[i].lower_str(arena), tokens[i + 1].lower_str(arena));
    let after = word_after_next(tokens, i, arena);
    let main_clause = matches!(
        next,
        "the" | "a" | "an" | "my" | "our" | "your" | "all" | "no"
    ) || opens_with_a_verb(next, Some(after));
    let goes_on = tokens[i + 1..].iter().take(3).all(|t| !t.ends_sentence());
    opens
        && words.any(is_auxiliary)
        && main_clause
        && goes_on
        && i + 3 < tokens.len()
        && !may_take_an_object(word)
        && (!is_function_stutter_word(word)
            || matches!(word, "it" | "them" | "there" | "here" | "him" | "us" | "me"))
        && !matches!(word, "very" | "really" | "too" | "so" | "even")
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
    "however", "look", "no", "now", "oh", "okay", "right", "second", "sorry", "sure", "third",
    "well", "yeah", "yes", "yo",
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
