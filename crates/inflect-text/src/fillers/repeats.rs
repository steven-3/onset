//! Words and short phrases said twice in a row. The last copy stays, with the punctuation after
//! it, and takes over the first copy's place in the sentence.

use super::commas::{is_auxiliary, needs_more};
use super::restarts::gives_up_a_denial;
use super::{
    INCOMPLETE_PHRASE_TAILS, KEEP_DOUBLES, LIKE_OBJECT_FOLLOWERS, MODALS, NUMBER_WORDS,
    SO_OPENER_FOLLOWERS, SUBJECTS, THAT_STUTTER_FOLLOWERS, Token, has_double_is_opener,
    has_repeat_mention_introducer, has_safe_clause_opener_for_comma_content,
    has_safe_verb_slot_prev, has_subordinate_or_relative_opener, is_dash_separator_token,
    is_function_stutter_word, is_pronoun_i, is_proper_name_repeat, is_sentence_start,
    is_single_ascii_letter, is_stutter_trailing_sep, next_active, prev_active, stutter_base_lower,
};

pub(super) fn remove_stutters_and_repeats(tokens: &mut [Token<'_>], arena: &str) {
    let len = tokens.len();
    let mut i = 0;

    while i < len {
        if tokens[i].removed || tokens[i].protected {
            i += 1;
            continue;
        }

        let cur_lower = tokens[i].lower_str(arena);
        if let Some(stem) = cur_lower.strip_suffix('-')
            && !stem.is_empty()
            && stem.bytes().all(|b| b.is_ascii_alphabetic())
            && tokens[i].trailing.is_empty()
            && i + 1 < len
            && !tokens[i + 1].protected
            && !tokens[i + 1].has_newline_before()
            && tokens[i + 1].lower_str(arena).starts_with(stem)
            && tokens[i + 1].lower_str(arena).len() > stem.len()
        {
            let was_cap = tokens[i].starts_uppercase();
            tokens[i].removed = true;
            if was_cap {
                tokens[i + 1].transfer_cap = true;
            }
            i += 1;
            continue;
        }

        let cur_base = stutter_base_lower(cur_lower, tokens[i].trailing);
        if !cur_base.is_empty()
            && (is_stutter_trailing_sep(tokens[i].trailing) || cur_lower.ends_with('-'))
        {
            let mut last = i;
            let mut copies = 1usize;
            let mut has_comma = false;
            let mut has_dash = false;
            while last + 1 < len {
                let cur = &tokens[last];
                let cur_step_lower = cur.lower_str(arena);
                let has_attached_dash = cur.trailing.is_empty() && cur_step_lower.ends_with('-');
                if cur.ends_sentence()
                    || !(is_stutter_trailing_sep(cur.trailing) || has_attached_dash)
                {
                    break;
                }
                let standalone_dash = cur.trailing.is_empty()
                    && !has_attached_dash
                    && last + 2 < len
                    && is_dash_separator_token(&tokens[last + 1]);
                let next_idx = if standalone_dash { last + 2 } else { last + 1 };
                let next = &tokens[next_idx];
                let next_base = stutter_base_lower(next.lower_str(arena), next.trailing);
                if next.removed
                    || next.protected
                    || next.has_newline_before()
                    || !next.leading.is_empty()
                    || next_base != cur_base
                {
                    break;
                }
                if cur.ends_comma() {
                    has_comma = true;
                }
                if has_attached_dash || standalone_dash || matches!(cur.trailing, "—" | "–") {
                    has_dash = true;
                }
                last = next_idx;
                copies += 1;
            }
            if copies >= 2
                && !should_keep_single_repeat(
                    tokens, i, last, copies, has_comma, has_dash, cur_base, arena,
                )
            {
                keep_last_copy(tokens, i, last, 1);
                i = last;
                // "I, I, I'm" goes on.
                if !restarts_as_contraction(tokens, i, arena) {
                    i += 1;
                }
                continue;
            }
            if copies >= 3 {
                i = last + 1;
                continue;
            }
        }
        if restarts_as_contraction(tokens, i, arena) {
            keep_last_copy(tokens, i, i + 1, 1);
            i += 1;
            continue;
        }

        let repeat = [5usize, 4, 3, 2]
            .into_iter()
            .find_map(|span| phrase_repeat_end(tokens, i, span, arena).map(|end| (span, end)));
        if let Some((span, run_end)) = repeat {
            keep_last_copy(tokens, i, run_end - span, span);
            i = run_end;
            continue;
        }
        if let Some(start) = restart_after_opening(tokens, i, arena) {
            let had_cap = tokens[i].starts_uppercase();
            tokens[start].gap_before = tokens[i].gap_before;
            tokens[start].transfer_cap |= had_cap;
            for tok in &mut tokens[i..start] {
                tok.removed = true;
            }
            i = start;
            continue;
        }

        i += 1;
    }
}

/// Cuts the copies before the last one, which starts at `kept`. A capital in any copy stays: the
/// first copy may open the sentence, and the recognizer may write a name right only once.
fn keep_last_copy(tokens: &mut [Token<'_>], first: usize, kept: usize, span: usize) {
    for k in 0..span {
        let capital = (first + k..kept)
            .step_by(span)
            .any(|copy| tokens[copy].starts_uppercase());
        tokens[kept + k].transfer_cap |= capital;
    }
    tokens[kept].gap_before = tokens[first].gap_before;
    if tokens[kept].leading.is_empty() {
        tokens[kept].leading = tokens[first].leading;
    }
    let last = &mut tokens[kept + span - 1];
    if let Some(stripped) = last.word.strip_suffix('-') {
        last.word = stripped;
    }
    last.repeated = true;
    for tok in &mut tokens[first..kept] {
        tok.removed = true;
    }
}

/// A pronoun said again as its contraction: "I, I'm not sure", "so it it's done".
fn restarts_as_contraction(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let word = tokens[i].lower_str(arena);
    let Some(next) = tokens.get(i + 1) else {
        return false;
    };
    if next.protected
        || next.has_newline_before()
        || !next.leading.is_empty()
        || !is_stutter_trailing_sep(tokens[i].trailing)
        || !matches!(
            word,
            "i" | "we" | "you" | "he" | "she" | "they" | "it" | "there" | "that"
        )
    {
        return false;
    }
    let contracts = next
        .lower_str(arena)
        .strip_prefix(word)
        .is_some_and(|rest| matches!(rest, "'m" | "'re" | "'s" | "'ve" | "'ll" | "'d"));
    contracts && !ends_a_clause(tokens, i, arena) && !answers(tokens, i, arena)
}

/// "It", "you" and "there" at `i` may be the object that ends a clause, so the copy after it
/// opens the next one: "when you open it, it crashes".
fn ends_a_clause(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    matches!(
        tokens[i].lower_str(arena),
        "it" | "you" | "there" | "here" | "that"
    ) && !needs_more(tokens, i, arena)
}

/// "So do I, I think": the pronoun ends an answer.
fn answers(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    i >= 2
        && is_auxiliary(tokens[i - 1].lower_str(arena))
        && matches!(tokens[i - 2].lower_str(arena), "so" | "neither" | "nor")
}

/// Where the second try starts when the same three or more opening words come again after a first
/// try that stopped at a word that needs more: "I'm not sure if the, I'm not sure if we".
fn restart_after_opening(tokens: &[Token<'_>], start: usize, arena: &str) -> Option<usize> {
    let opens = is_sentence_start(tokens, start)
        || prev_active(tokens, start).is_some_and(|p| {
            tokens[p].ends_comma()
                || matches!(tokens[p].lower_str(arena), "and" | "but" | "so" | "because")
        });
    if !opens {
        return None;
    }
    for span in [5usize, 4, 3] {
        for extra in [1usize, 2] {
            let again = start + span + extra;
            if again + span >= tokens.len()
                || tokens[again].lower_str(arena) != tokens[start].lower_str(arena)
            {
                continue;
            }
            let joined = |from: usize, to: usize| {
                (from..to).all(|k| {
                    let tok = &tokens[k];
                    !tok.removed
                        && !tok.protected
                        && !tok.ends_sentence()
                        && (k + 1 == again || tok.trailing.is_empty())
                        && !tokens[k + 1].has_newline_before()
                })
            };
            if joined(start, again + span - 1)
                && is_stutter_trailing_sep(tokens[again - 1].trailing)
                && (0..span).all(|k| {
                    tokens[start + k].lower_str(arena) == tokens[again + k].lower_str(arena)
                })
                && (start + span..again).all(|k| {
                    let word = tokens[k].lower_str(arena);
                    INCOMPLETE_PHRASE_TAILS.binary_search(&word).is_ok()
                        || matches!(
                            word,
                            "that's"
                                | "it's"
                                | "i'm"
                                | "we're"
                                | "you're"
                                | "they're"
                                | "i"
                                | "we"
                                | "and"
                                | "or"
                                | "if"
                        )
                })
            {
                return Some(again);
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn should_keep_single_repeat(
    tokens: &[Token<'_>],
    start: usize,
    last: usize,
    copies: usize,
    has_comma: bool,
    has_dash: bool,
    w: &str,
    arena: &str,
) -> bool {
    if w.is_empty() || tokens[start].is_numeric() {
        return true;
    }
    if NUMBER_WORDS.binary_search(&w).is_ok() {
        return true;
    }
    if w == "whatever" {
        return false;
    }
    if gives_up_a_denial(tokens, start, arena) {
        return true;
    }
    if w == "that" {
        let next_w = next_active(tokens, last)
            .filter(|_| !tokens[last].ends_sentence())
            .map(|n| tokens[n].lower_str(arena));
        let clearly_stutter =
            has_dash || next_w.is_some_and(|nw| THAT_STUTTER_FOLLOWERS.binary_search(&nw).is_ok());
        return !clearly_stutter;
    } else if w == "so" {
        let next_w = next_active(tokens, last)
            .filter(|_| !tokens[last].ends_sentence())
            .map(|n| tokens[n].lower_str(arena));
        let clearly_opener_stutter = is_sentence_start(tokens, start)
            && next_w.is_some_and(|nw| SO_OPENER_FOLLOWERS.binary_search(&nw).is_ok());
        return !clearly_opener_stutter;
    } else if KEEP_DOUBLES.binary_search(&w).is_ok() {
        // "Very, um, very good" looked for a word. "No, um, no" is said twice.
        let stresses = matches!(
            w,
            "bad"
                | "big"
                | "deep"
                | "down"
                | "far"
                | "good"
                | "great"
                | "hard"
                | "high"
                | "huge"
                | "long"
                | "many"
                | "more"
                | "much"
                | "nice"
                | "old"
                | "really"
                | "slow"
                | "small"
                | "tiny"
                | "too"
                | "up"
                | "very"
        );
        let goes_on = !tokens[last].ends_sentence() && next_active(tokens, last).is_some();
        return !(stresses && goes_on && tokens[start].had_hesitation_after);
    }
    if is_proper_name_repeat(tokens, start, last, w) {
        return true;
    }

    // "It's fine when you open it, it works", "I told you, you can": the first copy ends a clause.
    if ends_a_clause(tokens, start, arena) || (w == "i" && answers(tokens, start, arena)) {
        return true;
    }
    if !has_comma
        && !tokens[start].had_hesitation_after
        && belongs_twice(tokens, start, last, arena)
    {
        return true;
    }
    if has_comma {
        let before = prev_active(tokens, start).map_or("", |p| tokens[p].lower_str(arena));
        let after = next_active(tokens, last)
            .filter(|_| !tokens[last].ends_sentence())
            .map_or("", |n| tokens[n].lower_str(arena));
        let two_clauses = match w {
            // "Should we, we could wait" asks, then answers.
            "i" | "we" | "you" | "he" | "she" | "they" | "it" => {
                is_auxiliary(before) && (is_auxiliary(after) || MODALS.contains(&after))
            }
            "this" | "these" | "those" => is_auxiliary(after),
            "her" => matches!(before, "is" | "was" | "it's" | "that's" | "not"),
            // "Whatever you do, do it soon."
            "do" | "does" | "did" | "have" | "has" | "be" | "is" | "are" | "can" | "could"
            | "will" | "would" | "should" | "was" | "were" => {
                has_subordinate_or_relative_opener(tokens, start, arena)
            }
            _ => false,
        };
        if two_clauses {
            return true;
        }
    }

    // Single letters being listed or spelled ("A, A, B", "X, X, Y", "H, I, I, J").
    if is_single_ascii_letter(w) {
        let prev_is_letter = prev_active(tokens, start)
            .is_some_and(|p| !tokens[p].ends_sentence() && is_single_ascii_letter(tokens[p].word));
        let next_is_letter = next_active(tokens, last).is_some_and(|n| {
            !tokens[last].ends_sentence() && is_single_ascii_letter(tokens[n].word)
        });
        if prev_is_letter || next_is_letter {
            return true;
        }
        if w != "i" && tokens[start].starts_uppercase() && tokens[last].starts_uppercase() {
            return true;
        }
    }

    // Grammatical double "is" ("What it is is a caching bug"). `second_try.rs` knows which are not.
    if w == "is" && has_double_is_opener(tokens, start, arena) {
        return true;
    }

    // Idiomatic three-part countdown ("It's going, going, gone.").
    if w == "going"
        && next_active(tokens, last)
            .filter(|_| !tokens[last].ends_sentence())
            .is_some_and(|n| tokens[n].lower_str(arena) == "gone")
    {
        return true;
    }

    // Content words (not function words) are kept when standalone, sentence-final, or introduced
    // as a mentioned/code word ("Banana banana", "The code word is banana banana.").
    // When comma-joined, only collapse a content word in a clear mid-clause verb/adverb slot
    // (never at sentence start, never 3+ emphatic copies, and never when the first copy could be
    // the head of a noun phrase after a determiner, possessive, or adjective).
    if !is_function_stutter_word(w) {
        // Said three times, a word is meant: "test test test".
        if copies >= 3 {
            return true;
        }
        let prev = prev_active(tokens, start);
        let next = next_active(tokens, last);
        if prev.is_none() && next.is_none() {
            return true;
        }
        if next.is_none() || tokens[last].ends_sentence() {
            return true;
        }
        if has_repeat_mention_introducer(tokens, start, arena) {
            return true;
        }
        // "Add, add in the photo", not "run, run to the gate".
        if has_comma && takes_up_the_order(tokens, start, last, arena) {
            return false;
        }
        if has_comma
            && (is_sentence_start(tokens, start)
                || has_subordinate_or_relative_opener(tokens, start, arena)
                || !has_safe_clause_opener_for_comma_content(tokens, start, arena)
                || !has_safe_verb_slot_prev(tokens, start, arena))
        {
            return true;
        }
    }

    false
}

/// "Have one, have one helper": a verb and a count whose noun only the second try says. "Get one,
/// get one free" says both.
fn counts_a_thing(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    let word = |k: usize| tokens.get(k).map_or("", |t| t.lower_str(arena));
    let noun = word(start + 4);
    matches!(
        word(start),
        "have" | "has" | "need" | "want" | "make" | "add"
    ) && matches!(word(start + 1), "one" | "some" | "another")
        && tokens[start + 1].ends_comma()
        && noun.len() > 3
        && tokens[start + 3].trailing.is_empty()
        && !is_function_stutter_word(noun)
        && !noun.ends_with("ly")
        && !noun.ends_with("self")
        && !matches!(
            noun,
            "again"
                | "already"
                | "back"
                | "each"
                | "free"
                | "home"
                | "instead"
                | "later"
                | "left"
                | "more"
                | "ready"
                | "that"
                | "today"
                | "tomorrow"
                | "tonight"
                | "when"
                | "which"
        )
}

/// An order that stops after its verb and is given again with its object. Only verbs of work
/// on something: of others the first may be meant ("look, look at the moon").
fn takes_up_the_order(tokens: &[Token<'_>], start: usize, last: usize, arena: &str) -> bool {
    let next = next_active(tokens, last)
        .filter(|_| !tokens[last].ends_sentence() && !tokens[last].ends_comma())
        .map_or("", |n| tokens[n].lower_str(arena));
    let opens = is_sentence_start(tokens, start)
        || prev_active(tokens, start).is_some_and(|p| {
            matches!(tokens[p].lower_str(arena), "and" | "then" | "please" | "so")
        });
    opens
        && matches!(
            tokens[start].lower_str(arena),
            "add"
                | "build"
                | "change"
                | "copy"
                | "create"
                | "delete"
                | "edit"
                | "fix"
                | "make"
                | "merge"
                | "put"
                | "remove"
                | "rename"
                | "replace"
                | "rewrite"
                | "save"
                | "send"
                | "set"
                | "update"
                | "use"
                | "write"
        )
        && (next == "in" || LIKE_OBJECT_FOLLOWERS.contains(&next))
}

/// "I gave her her keys back" and "turn it on on Monday": the first copy ends one phrase and the
/// second opens the next.
fn belongs_twice(tokens: &[Token<'_>], start: usize, last: usize, arena: &str) -> bool {
    let word = |at: Option<usize>| at.map_or("", |k| tokens[k].lower_str(arena));
    let before = prev_active(tokens, start).filter(|&p| !tokens[p].ends_sentence());
    let after = next_active(tokens, last).filter(|_| !tokens[last].ends_sentence());
    match tokens[start].lower_str(arena) {
        "her" => {
            after.is_some()
                && matches!(
                    word(before),
                    "give"
                        | "gave"
                        | "tell"
                        | "told"
                        | "show"
                        | "showed"
                        | "send"
                        | "sent"
                        | "ask"
                        | "asked"
                )
        }
        "on" | "in" => {
            let names_a_time = matches!(
                word(after),
                "monday"
                    | "tuesday"
                    | "wednesday"
                    | "thursday"
                    | "friday"
                    | "saturday"
                    | "sunday"
                    | "january"
                    | "february"
                    | "march"
                    | "april"
                    | "may"
                    | "june"
                    | "july"
                    | "august"
                    | "september"
                    | "october"
                    | "november"
                    | "december"
            );
            // "Turn it on", "log in": a verb, or one with a short object, takes the first copy.
            let takes_it = matches!(word(before), "it" | "them" | "that" | "this")
                || (before.is_some() && !is_function_stutter_word(word(before)));
            takes_it && (names_a_time || word(after) == "the" && is_particle_verb(word(before)))
        }
        _ => false,
    }
}

/// A verb that "on" or "in" may belong to: "log in in the morning".
fn is_particle_verb(word: &str) -> bool {
    matches!(
        word,
        "log" | "logged" | "sign" | "signed" | "turn" | "turned" | "move" | "moved"
    )
}

fn phrase_repeat_end(
    tokens: &[Token<'_>],
    start: usize,
    span: usize,
    arena: &str,
) -> Option<usize> {
    let len = tokens.len();
    if start + span * 2 > len {
        return None;
    }
    // Most words do not come again: look for the first one where a second copy would start.
    let first = tokens[start].lower_str(arena);
    if !tokens[start + span..len.min(start + span + 2)]
        .iter()
        .any(|t| t.lower_str(arena) == first)
    {
        return None;
    }

    let mut all_keep_or_num = true;
    let mut all_function = true;
    let mut first_lower = "";
    let mut last_lower = "";
    for k in 0..span {
        let a = &tokens[start + k];
        if a.removed || a.protected || a.is_numeric() || a.word.is_empty() {
            return None;
        }
        let a_lower = if k + 1 == span {
            stutter_base_lower(a.lower_str(arena), a.trailing)
        } else {
            a.lower_str(arena)
        };
        if a_lower.is_empty() {
            return None;
        }
        if k == 0 {
            first_lower = a_lower;
        }
        if k + 1 == span {
            last_lower = a_lower;
        }
        if k > 0 && a.starts_uppercase() && !is_pronoun_i(a_lower) {
            return None;
        }
        if k + 1 < span
            && (a.ends_sentence()
                || a.ends_comma()
                || tokens[start + k + 1].has_newline_before()
                || !tokens[start + k + 1].leading.is_empty())
        {
            return None;
        }
        if KEEP_DOUBLES.binary_search(&a_lower).is_err()
            && NUMBER_WORDS.binary_search(&a_lower).is_err()
        {
            all_keep_or_num = false;
        }
        if !is_function_stutter_word(a_lower)
            && !matches!(a_lower, "maybe" | "probably" | "so" | "that")
        {
            all_function = false;
        }
    }
    if all_keep_or_num {
        return None;
    }

    // "Where are you, are you still there": the first question is whole.
    if span == 2
        && is_auxiliary(first_lower)
        && SUBJECTS.contains(&last_lower)
        && tokens[start + 1].ends_comma()
        && prev_active(tokens, start).is_some_and(|p| {
            !tokens[p].ends_sentence()
                && matches!(
                    tokens[p].lower_str(arena),
                    "where" | "how" | "who" | "what" | "why" | "when"
                )
        })
    {
        return None;
    }

    // Only collapse a repeated 2- or 3-word phrase when its form cannot be a comma-spliced noun
    // phrase ("Check the logs, the logs will tell you."), an emphatic clause ("I love you, I love
    // you, I love you."), or coordinated emphasis ("She waited, and waited, and waited.").
    let is_incomplete_tail = INCOMPLETE_PHRASE_TAILS.binary_search(&last_lower).is_ok();
    let is_let_opener = span == 2
        && first_lower == "let"
        && matches!(last_lower, "me" | "us" | "him" | "her" | "them");
    let is_epistemic_opener = span == 2
        && matches!(first_lower, "i" | "we" | "you" | "he" | "she" | "they")
        && matches!(last_lower, "think" | "guess" | "suppose" | "mean");
    let is_coord_emphatic = matches!(first_lower, "and" | "or")
        && !is_incomplete_tail
        && !(SUBJECTS.contains(&last_lower) || last_lower == "then");
    // "On and on and on", "over and over and over".
    let goes_on = span == 2
        && (matches!(last_lower, "and" | "or")
            || (matches!(first_lower, "and" | "or")
                && matches!(last_lower, "on" | "over" | "up" | "down" | "through")));
    // "Red and red and red" lists, "step by step by step" is an idiom.
    let lists = span == 2
        && prev_active(tokens, start)
            .is_some_and(|p| !tokens[p].ends_comma() && tokens[p].lower_str(arena) == last_lower);
    if is_coord_emphatic || goes_on || lists {
        return None;
    }
    // "I keep, um, I keep changing it": a hesitation and the same subject and verb.
    let hesitated = tokens[start + span - 1].had_hesitation_after
        && SUBJECTS.contains(&first_lower)
        && !has_subordinate_or_relative_opener(tokens, start, arena);
    let counts_a_thing = span == 2 && counts_a_thing(tokens, start, arena);
    let certain = all_function
        || is_incomplete_tail
        || is_let_opener
        || is_epistemic_opener
        || hesitated
        || counts_a_thing;
    let names_a_thing = matches!(
        first_lower,
        "the" | "a" | "an" | "my" | "our" | "your" | "this" | "that" | "these" | "those"
    );
    let has_a_subject = span > 2 && SUBJECTS.contains(&first_lower);
    if !certain && !names_a_thing && !has_a_subject {
        return None;
    }
    // Keep sentence-final or standalone complete phrases like "I love you, I love you." or
    // "I think, I think."
    let safe_clause_opener = !is_epistemic_opener || all_function || is_incomplete_tail;

    let mut copies = 1usize;
    let mut run_end = start + span;
    while run_end < len {
        let boundary = &tokens[run_end - 1];
        let boundary_has_dash =
            boundary.trailing.is_empty() && boundary.lower_str(arena).ends_with('-');
        if boundary.ends_sentence()
            || !(is_stutter_trailing_sep(boundary.trailing) || boundary_has_dash)
        {
            break;
        }
        let next_start = if boundary.trailing.is_empty()
            && !boundary_has_dash
            && run_end + span < len
            && is_dash_separator_token(&tokens[run_end])
        {
            run_end + 1
        } else {
            run_end
        };
        if next_start + span > len {
            break;
        }
        if tokens[next_start].has_newline_before() || !tokens[next_start].leading.is_empty() {
            break;
        }

        let mut matches = true;
        for k in 0..span {
            let a = &tokens[start + k];
            let b = &tokens[next_start + k];
            if b.removed || b.protected || b.is_numeric() {
                matches = false;
                break;
            }
            let a_lower = if k + 1 == span {
                stutter_base_lower(a.lower_str(arena), a.trailing)
            } else {
                a.lower_str(arena)
            };
            let b_lower = if k + 1 == span {
                stutter_base_lower(b.lower_str(arena), b.trailing)
            } else {
                b.lower_str(arena)
            };
            // "When they, when they've left": the last word comes back as its contraction.
            let contracts = k + 1 == span
                && SUBJECTS.contains(&a_lower)
                && b_lower
                    .strip_prefix(a_lower)
                    .is_some_and(|rest| rest.starts_with('\''));
            if a_lower != b_lower && !contracts {
                matches = false;
                break;
            }
            if k == 0 && is_proper_name_repeat(tokens, start, next_start, a_lower) {
                matches = false;
                break;
            }
            if k + 1 < span
                && (b.ends_sentence()
                    || b.ends_comma()
                    || tokens[next_start + k + 1].has_newline_before()
                    || !tokens[next_start + k + 1].leading.is_empty())
            {
                matches = false;
                break;
            }
        }
        if !matches {
            break;
        }
        copies += 1;
        run_end = next_start + span;
    }

    if copies < 2 {
        return None;
    }
    let last_copy = &tokens[run_end - 1];
    // A repeated short phrase at the start of a sentence followed by a comma is emphasis
    // ("Come on, come on, we're late.", "Hold on, hold on, let me check.").
    if is_sentence_start(tokens, start)
        && last_copy.ends_comma()
        && !needs_more(tokens, start + span - 1, arena)
    {
        return None;
    }
    let follower = next_active(tokens, run_end - 1)
        .filter(|&n| {
            !last_copy.ends_sentence() && !last_copy.ends_comma() && !tokens[n].has_newline_before()
        })
        .map(|n| tokens[n].lower_str(arena));
    if !certain {
        // The whole phrase again counts only when the second one goes on: "we need the key, we
        // need the key to log in". "Check the old logs, the old logs will tell you" and "if you
        // need the key, the key for the shed is here" hold two clauses.
        let goes_further = follower.is_some_and(|word| {
            if has_subordinate_or_relative_opener(tokens, start, arena) {
                false
            } else if names_a_thing {
                matches!(
                    word,
                    "to" | "for" | "which" | "in" | "of" | "on" | "with" | "from" | "where"
                )
            } else {
                !matches!(
                    word,
                    "again" | "and" | "or" | "twice" | "too" | "please" | "but"
                )
            }
        });
        if !goes_further {
            return None;
        }
    }
    if follower == Some(first_lower) && matches!(last_lower, "by" | "after" | "for" | "to") {
        return None;
    }
    // "If you can, you can start", "if you have to, you have to" and "that's how it is, it is
    // what it is".
    if SUBJECTS.contains(&first_lower)
        && (is_auxiliary(last_lower) || last_lower == "to")
        && tokens[start + span - 1].ends_comma()
        && has_subordinate_or_relative_opener(tokens, start, arena)
    {
        return None;
    }
    if span == 2
        && matches!(
            (first_lower, last_lower),
            ("come", "on") | ("hold", "on") | ("go", "on") | ("hang", "on") | ("come", "in")
        )
    {
        return None;
    }
    if !safe_clause_opener
        && (next_active(tokens, run_end - 1).is_none() || tokens[run_end - 1].ends_sentence())
    {
        return None;
    }
    Some(run_end)
}
