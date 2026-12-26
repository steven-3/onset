//! Marks a recognizer wrote where the speaker only took a breath: a full stop after a word that
//! waits for the next one ("we painted the. Kitchen"), a comma between two words that belong
//! together ("the, blue pot"), a capital in the middle of a phrase. The word before the mark and
//! the one after it decide; where a sentence could end or a new one start, the mark stays.

use super::commas::is_auxiliary;
use super::restarts::is_known_word;
use super::{
    INTENSIFIERS, SUBJECTS, Token, is_function_stutter_word, is_ly_adverb, is_plain_verb,
    is_quality, is_sentence_start, opens_with_a_verb, starts_a_noun_phrase, subject_root,
};
use crate::learn::is_ordinary;

/// Runs on compacted tokens.
pub(super) fn mend_marks(tokens: &mut [Token<'_>], arena: &str) {
    for i in 0..tokens.len().saturating_sub(1) {
        if tokens[i].protected || tokens[i + 1].protected || tokens[i + 1].has_newline_before() {
            continue;
        }
        if tokens[i].trailing == "," && tokens[i].extra_terminal.is_none() {
            if comma_splits_a_phrase(tokens, i, arena) {
                tokens[i].trailing = "";
            }
        } else if tokens[i].ends_sentence() {
            if stops_too_soon(tokens, i, arena) {
                // Behind a question that broke off comes its verb, never a name.
                let asks = tokens[i].terminal_punct() == Some('?');
                tokens[i].trailing = "";
                tokens[i].extra_terminal = None;
                // The capital came with the full stop, unless a name of two words follows.
                let one_word = tokens.get(i + 2).is_none_or(|tok| !tok.starts_uppercase());
                let after_article = is_article(word(tokens, i, arena));
                let is_a_thing =
                    after_article && one_word && is_ordinary(word(tokens, i + 1, arena));
                lower(tokens, i + 1, arena, asks || is_a_thing);
            }
        } else if tokens[i].trailing.is_empty() && is_a_stray_capital(tokens, i + 1, arena) {
            tokens[i + 1].lower_first = true;
        }
    }
}

/// A word that joins two sentences and has no second one: "It's too loud. So".
pub(super) fn drop_a_loose_end(tokens: &mut [Token<'_>], arena: &str) {
    let Some(last) = tokens.len().checked_sub(1).filter(|&last| last > 1) else {
        return;
    };
    if is_sentence_start(tokens, last)
        && !tokens[last].has_newline_before()
        && !tokens[last].protected
        && !tokens[last].trailing.contains('?')
        && matches!(
            tokens[last].lower_str(arena),
            "so" | "and" | "but" | "or" | "because"
        )
    {
        tokens[last].removed = true;
    }
}

fn word<'a>(tokens: &[Token<'_>], at: usize, arena: &'a str) -> &'a str {
    tokens.get(at).map_or("", |tok| tok.lower_str(arena))
}

/// The word after `at` when no mark stands between them.
fn next<'a>(tokens: &[Token<'_>], at: usize, arena: &'a str) -> &'a str {
    if tokens[at].trailing.is_empty() && tokens[at].extra_terminal.is_none() {
        word(tokens, at + 1, arena)
    } else {
        ""
    }
}

/// The word at `at` loses its capital, unless it may be a name.
pub(super) fn lower(tokens: &mut [Token<'_>], at: usize, arena: &str, surely: bool) {
    let word = tokens[at].lower_str(arena);
    let is_i = word == "i" || word.starts_with("i'");
    let someone = ["body", "one", "thing"]
        .iter()
        .filter_map(|end| word.strip_suffix(end))
        .any(|start| matches!(start, "every" | "some" | "any" | "no"));
    if !is_i && (someone || surely || is_function_stutter_word(word) || is_known_word(word)) {
        tokens[at].lower_first = true;
        tokens[at].transfer_cap = false;
    }
}

fn is_article(word: &str) -> bool {
    matches!(
        word,
        "the" | "a" | "an" | "my" | "our" | "your" | "their" | "its" | "every"
    )
}

/// "Want to", "need to" and "used to" can end a sentence. What follows shows that this one did
/// not: a verb in its plain form.
fn is_open_to(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    word(tokens, i, arena) == "to" && {
        let verb = word(tokens, i + 1, arena);
        let after = Some(next(tokens, i + 1, arena)).filter(|word| !word.is_empty());
        is_plain_verb(verb) || opens_with_a_verb(verb, after)
    }
}

fn comma_splits_a_phrase(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let (left, right) = (word(tokens, i, arena), word(tokens, i + 1, arena));
    let after = next(tokens, i + 1, arena);
    // A second comma soon after may close what the first one opened.
    let closes = |within: usize| {
        tokens[i + 1..(i + 1 + within).min(tokens.len())]
            .iter()
            .take_while(|tok| !tok.ends_sentence())
            .any(Token::ends_comma)
    };
    let is_noun_like = !is_function_stutter_word(right)
        && !is_auxiliary(right)
        && !matches!(right, "so" | "that" | "then" | "back" | "no" | "yes")
        && tokens[i + 1].leading.is_empty()
        && right.bytes().all(|b| b.is_ascii_alphanumeric());
    if is_article(left) {
        // "The grades are A, A, B".
        if tokens[i].word == "A" {
            return false;
        }
        // "The, um, red one": one name. "The A, B and C keys" has no comma after "the".
        return is_noun_like && !closes(2) && !right.ends_with("ly");
    }
    // "The wrong, door key", but "a big, red barn".
    let named = i > 0
        && is_article(word(tokens, i - 1, arena))
        && tokens[i - 1].trailing.is_empty()
        && starts_a_noun_phrase(left);
    if named {
        return is_noun_like
            && !starts_a_noun_phrase(right)
            && !is_quality(right)
            && !after.is_empty()
            && !is_auxiliary(after)
            && !["ly", "ed", "ing", "y"]
                .iter()
                .any(|end| right.ends_with(end))
            && !closes(3);
    }
    if is_open_to(tokens, i, arena) {
        return !closes(3);
    }
    if matches!(left, "and" | "but" | "because") {
        let goes_on = SUBJECTS.contains(&right) || (left != "because" && is_article(right));
        return goes_on && !after.is_empty() && !closes(3);
    }
    if matches!(
        left,
        "in" | "on" | "at" | "into" | "from" | "of" | "with" | "for"
    ) {
        return is_article(right)
            && !has_its_own_verb(tokens, i + 1, arena)
            && !closes(4)
            && !ends_a_clause_before(tokens, i, arena);
    }
    // "I think, that we should": what is thought.
    right == "that"
        && matches!(
            left,
            "think"
                | "said"
                | "know"
                | "realized"
                | "noticed"
                | "hope"
                | "find"
                | "say"
                | "says"
                | "thought"
                | "means"
                | "sure"
                | "believe"
        )
        && (SUBJECTS.contains(&after) || is_article(after))
        && !closes(6)
}

/// "Before we go on, a question": the comma after `i` ends the clause the sentence opens with.
pub(super) fn ends_a_clause_before(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let start = (0..=i)
        .rev()
        .find(|&k| is_sentence_start(tokens, k))
        .unwrap_or(0);
    let start = start + usize::from(matches!(word(tokens, start, arena), "and" | "so" | "but"));
    let subject = subject_root(word(tokens, start + 1, arena)).is_some();
    subject
        && matches!(
            word(tokens, start, arena),
            "before" | "after" | "when" | "if" | "once" | "while" | "until" | "unless" | "since"
        )
        && !tokens[start..i].iter().any(Token::ends_comma)
}

/// "In the hall the lamp was on": a verb after the phrase at `start` makes it a subject.
fn has_its_own_verb(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    for (k, tok) in tokens[start..].iter().enumerate().take(6) {
        let word = tok.lower_str(arena);
        let acts = is_auxiliary(word) || word.ends_with("ed") || word.ends_with("'s");
        if (k > 0 && acts) || (k > 1 && word.len() > 3 && word.ends_with('s')) {
            return true;
        }
        if tok.ends_comma() || tok.ends_sentence() {
            break;
        }
    }
    false
}

/// The sentence that ends at `i` could not end there, and the next one goes on with it.
fn stops_too_soon(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let one_mark = tokens[i].trailing.len() <= 1;
    let (last, right) = (word(tokens, i, arena), word(tokens, i + 1, arena));
    let mark = tokens[i].terminal_punct();
    if !one_mark
        || right.is_empty()
        || tokens[i].starts_uppercase() && !is_sentence_start(tokens, i)
    {
        return false;
    }
    let start = (0..=i)
        .rev()
        .find(|&k| is_sentence_start(tokens, k))
        .unwrap_or(0);
    let len = i + 1 - start;
    if mark == Some('?') {
        // "Should we? Take the coats?": the verb of the question comes after the mark.
        let asked = start
            + usize::from(matches!(
                word(tokens, start, arena),
                "how" | "what" | "why" | "when" | "where" | "so" | "and" | "but"
            ));
        // "Fit this", "carry it": a word with its object right behind it.
        let object = next(tokens, i + 1, arena);
        let takes_an_object = !is_function_stutter_word(right)
            && !is_auxiliary(right)
            && !right.ends_with("ly")
            && !matches!(right, "yes" | "no" | "when" | "while" | "since")
            && (is_article(object) || matches!(object, "this" | "these" | "it" | "them"));
        let verb =
            is_plain_verb(right) || opens_with_a_verb(right, Some(object)) || takes_an_object;
        return i == asked + 1
            && matches!(
                word(tokens, asked, arena),
                "can" | "could" | "should" | "will" | "would" | "do" | "does" | "did"
            )
            && subject_root(last).is_some()
            && verb
            && ends_with(tokens, i + 1) == Some('?');
    }
    if mark != Some('.') {
        return false;
    }
    if matches!(last, "so" | "and" | "but" | "because" | "or" | "then") {
        // "So. We need a pan." and "on the hook and. The bike": "and so." is whole.
        return (len == 1 || !matches!(last, "so" | "then"))
            && !tokens[i + 1].ends_sentence()
            && right != last;
    }
    if is_article(last) {
        // "Equivalent to a. That is": the letter.
        return len > 1 && last != "a" && !is_auxiliary(right) && !is_function_stutter_word(right);
    }
    if is_open_to(tokens, i, arena) {
        // "I don't have to. Move it": an order after a whole answer has the same shape, so only
        // where someone or something is asked or meant to do it.
        let before = word(tokens, i.saturating_sub(1), arena);
        return len > 2
            && !(start..i).any(|k| super::is_negated(word(tokens, k, arena)))
            && !matches!(before, "have" | "love" | "how" | "used" | "able");
    }
    // "It was. Really good soup": the subject, its verb, and no word on what it was.
    let is_be = matches!(last, "is" | "was" | "are" | "were");
    let names = len == 2 && subject_root(word(tokens, start, arena)).is_some()
        || (len == 3 && starts_a_noun_phrase(word(tokens, start, arena)));
    let asked_before = start > 0 && tokens[start - 1].terminal_punct() == Some('?');
    let says_how = INTENSIFIERS.contains(&right)
        && !matches!(right, "so" | "actually" | "basically")
        || is_quality(right)
        || matches!(right, "much" | "not" | "quite" | "more");
    is_be
        && names
        && !asked_before
        && (says_how || (is_ly_adverb(right) && !right.starts_with("un") && len == 3))
        && !tokens[i + 1].ends_comma()
}

/// The mark the sentence that starts at `start` ends with.
fn ends_with(tokens: &[Token<'_>], start: usize) -> Option<char> {
    tokens[start..]
        .iter()
        .find(|tok| tok.ends_sentence())
        .and_then(Token::terminal_punct)
}

/// "We walked to The river": a small word with a capital, between two words without one.
fn is_a_stray_capital(tokens: &[Token<'_>], at: usize, arena: &str) -> bool {
    let tok = &tokens[at];
    let small = matches!(
        tok.lower_str(arena),
        "the"
            | "and"
            | "but"
            | "or"
            | "of"
            | "to"
            | "in"
            | "on"
            | "at"
            | "for"
            | "with"
            | "from"
            | "that"
            | "this"
            | "is"
            | "was"
            | "are"
            | "my"
            | "our"
            | "your"
            | "it"
            | "it's"
            | "we"
            | "they"
            | "you"
            | "because"
            | "if"
            | "when"
    );
    small
        && tok.starts_uppercase()
        && !tok.word.chars().skip(1).any(char::is_uppercase)
        && tok.trailing.is_empty()
        && tok.leading.is_empty()
        && !tokens[at - 1].starts_uppercase()
        && !tokens[at - 1].word.is_empty()
        && tokens
            .get(at + 1)
            .is_some_and(|next| !next.starts_uppercase() && !next.word.is_empty())
}
