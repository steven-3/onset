//! Words and short phrases said twice in a row. The last copy stays, with the punctuation after
//! it, and takes over the first copy's place in the sentence.

use super::commas::{is_auxiliary, needs_more};
use super::like::{is_ly_adverb, names_what_it_takes};
use super::restarts::gives_up_a_denial;
use super::{
    IMPERATIVE_STARTERS, INCOMPLETE_PHRASE_TAILS, KEEP_DOUBLES, LIKE_OBJECT_FOLLOWERS, MODALS,
    NP_OPENERS, NUMBER_WORDS, SO_OPENER_FOLLOWERS, SUBJECTS, THAT_STUTTER_FOLLOWERS, Token,
    has_double_is_opener, has_repeat_mention_introducer, has_safe_clause_opener_for_comma_content,
    has_safe_verb_slot_prev, has_subordinate_or_relative_opener, is_dash_separator_token,
    is_function_stutter_word, is_plain_verb, is_pronoun_i, is_proper_name_repeat,
    is_sentence_start, is_single_ascii_letter, is_stutter_trailing_sep, next_active, prev_active,
    stutter_base_lower,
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

        if let Some(end) = said_three_times(tokens, i, arena) {
            i = end;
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
    // "The more we have, the more we want".
    if tokens[start].lower_str(arena) == "the"
        && matches!(
            tokens[start + 1..]
                .first()
                .map_or("", |t| t.lower_str(arena)),
            "more" | "less"
        )
    {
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
            // "I know what it is, I know what it does": "what" is what it is, and the clause is whole.
            let is_whole = is_auxiliary(tokens[again - 1].lower_str(arena))
                && (start..again - 1).any(|k| {
                    matches!(
                        tokens[k].lower_str(arena),
                        "what" | "where" | "who" | "how" | "that" | "all" | "as" | "than"
                    )
                });
            if !is_whole
                && joined(start, again + span - 1)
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
        // "So so, I've seen better."
        return !clearly_opener_stutter || (!has_comma && tokens[last].ends_comma());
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
    // "There, there, it's only a scratch."
    if ((!has_comma && !has_dash) || matches!(w, "there" | "here"))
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
            // "Instead of her, her sister came", "one for all, all for one".
            "her" => !before.is_empty(),
            "all" => leads(before),
            // "Whatever you do, do it soon."
            // "Those who can't, can't."
            _ => is_auxiliary(w) && has_subordinate_or_relative_opener(tokens, start, arena),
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
    // Only collapse a content word in a clear mid-clause verb/adverb slot (never at sentence start,
    // never 3+ emphatic copies, and never when the first copy could be the head of a noun phrase
    // after a determiner, possessive, or adjective).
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
        // "We should check check the logs". Anywhere else the word may be meant twice: "press tab
        // tab enter", "it's not blue blue", "the people who came came late".
        if is_a_finite_verb(tokens, start, arena) {
            return false;
        }
        if is_sentence_start(tokens, start)
            || has_subordinate_or_relative_opener(tokens, start, arena)
            || !has_safe_clause_opener_for_comma_content(tokens, start, arena)
            || !has_safe_verb_slot_prev(tokens, start, arena)
            || (!has_comma && stresses(tokens, start, arena))
        {
            return true;
        }
    }

    false
}

/// "The corner gets gets sun": only a verb, right after its subject, and no clause before it that
/// the first copy could end: "the pay she gets gets smaller".
fn is_a_finite_verb(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    let word = |k: usize| tokens[k].lower_str(arena);
    let finite = matches!(
        word(start),
        "gets"
            | "goes"
            | "makes"
            | "needs"
            | "wants"
            | "says"
            | "takes"
            | "gives"
            | "keeps"
            | "comes"
            | "seems"
            | "knows"
    );
    let clause = (0..start)
        .rev()
        .take_while(|&k| !tokens[k].ends_sentence() && !tokens[k].ends_comma());
    let words: Vec<&str> = clause.map(word).collect();
    finite
        && words.first().is_some_and(|w| !is_function_stutter_word(w))
        && !words.iter().any(|w| SUBJECTS.contains(w))
        && !has_subordinate_or_relative_opener(tokens, start, arena)
}

/// "It's not blue blue", "I'm home home": after a form of "be" only an "-ing" word is a verb.
fn stresses(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    let word = tokens[start].lower_str(arena);
    let before = prev_active(tokens, start)
        .and_then(|p| {
            let adverb = is_ly_adverb(tokens[p].lower_str(arena));
            if adverb {
                prev_active(tokens, p)
            } else {
                Some(p)
            }
        })
        .map_or("", |p| tokens[p].lower_str(arena));
    !word.ends_with("ing")
        && (matches!(
            before,
            "am" | "is"
                | "are"
                | "was"
                | "were"
                | "be"
                | "been"
                | "being"
                | "not"
                | "isn't"
                | "aren't"
                | "wasn't"
                | "weren't"
                | "it"
                | "that's"
        ) || before.ends_with("'s")
            || before.ends_with("'m")
            || before.ends_with("'re"))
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

/// "I gave her her keys back", "turn it on on Monday", "what he does does not matter": the first
/// copy ends one part of the sentence and the second opens the next.
fn belongs_twice(tokens: &[Token<'_>], start: usize, last: usize, arena: &str) -> bool {
    let word = |at: Option<usize>| at.map_or("", |k| tokens[k].lower_str(arena));
    let same_sentence = |at: usize| {
        prev_active(tokens, at).filter(|&p| !tokens[p].ends_sentence() && !tokens[p].ends_comma())
    };
    let before = same_sentence(start);
    let earlier = word(before.and_then(same_sentence));
    let before = word(before);
    let after = word(
        next_active(tokens, last)
            .filter(|_| !tokens[last].ends_sentence() && !tokens[last].ends_comma()),
    );
    let doubled = tokens[start].lower_str(arena);
    let someone = |word: &str| {
        matches!(
            word,
            "it" | "them" | "that" | "this" | "him" | "her" | "us" | "me" | "you"
        )
    };
    let asks = || {
        (0..start)
            .rev()
            .take_while(|&k| !tokens[k].ends_sentence())
            .any(|k| {
                matches!(
                    tokens[k].lower_str(arena),
                    "what"
                        | "whatever"
                        | "who"
                        | "whoever"
                        | "which"
                        | "whichever"
                        | "where"
                        | "wherever"
                        | "how"
                        | "all"
                )
            })
    };
    match doubled {
        "her" => {
            let ends_there = !is_function_stutter_word(before) || leads(before);
            !after.is_empty() && !before.is_empty() && ends_there
        }
        // "Tell him him being late is a problem".
        "him" | "them" | "us" | "me" => true,
        // "The light is on on the second floor", "zoom in in small steps", not "the page in in
        // the menu".
        "in" | "on" | "off" | "over" | "up" | "down" | "out" | "by" | "around" | "through"
        | "along" => {
            let names_a_thing = NP_OPENERS.binary_search(&earlier).is_ok();
            let is = matches!(before, "is" | "are" | "was" | "were" | "it's");
            // "I took the letters in in the morning".
            let says_when = (last + 1..(last + 4).min(tokens.len())).any(|k| {
                matches!(
                    tokens[k].lower_str(arena),
                    "morning"
                        | "afternoon"
                        | "evening"
                        | "day"
                        | "week"
                        | "month"
                        | "year"
                        | "spring"
                        | "summer"
                        | "autumn"
                        | "winter"
                )
            });
            someone(before)
                || says_when
                || matches!(before, "be" | "been")
                || (is && doubled != "in")
                || (!before.is_empty() && !is_function_stutter_word(before) && !names_a_thing)
        }
        // "The friend I gave it to to look after".
        "to" => someone(before) || asks(),
        // "I've been looking for for a very long time".
        "at" | "for" | "with" | "from" | "about" | "of" => asks() || before.ends_with("ing"),
        // "There there, don't cry."
        "there" | "here" => {
            !(is_auxiliary(after) && after != "don't"
                || matches!(after, "seems" | "might" | "comes" | "goes"))
        }
        // "The type is maybe maybe string".
        "maybe" => !after.is_empty() && !is_function_stutter_word(after),
        // "The text has the the in it": the word itself is meant.
        "the" | "a" | "an" => {
            after.is_empty()
                || is_auxiliary(after)
                || matches!(
                    after,
                    "in" | "on" | "at" | "from" | "with" | "and" | "or" | "twice" | "again"
                )
        }
        // "The things you do do matter", "whatever you do do it fast". "How many are are you
        // taking" only asks.
        _ if is_auxiliary(doubled)
            && (!SUBJECTS.contains(&after) || SUBJECTS.contains(&before)) =>
        {
            let left_out = SUBJECTS.contains(&before)
                && !earlier.is_empty()
                && !is_function_stutter_word(earlier);
            left_out || asks()
        }
        _ => false,
    }
}

/// "I love you I love you I love you": said three times, a whole phrase is meant. Where it ends.
fn said_three_times(tokens: &[Token<'_>], start: usize, arena: &str) -> Option<usize> {
    let word = |k: usize| tokens[k].lower_str(arena);
    (2..=5).find_map(|span| {
        let end = start + 3 * span;
        let copies = end <= tokens.len()
            && (start..end - span).all(|k| word(k) == word(k + span) && !tokens[k].protected);
        let last = copies.then(|| word(start + span - 1))?;
        let whole = INCOMPLETE_PHRASE_TAILS.binary_search(&last).is_err()
            && !names_what_it_takes(last)
            && !matches!(last, "think" | "guess" | "suppose" | "mean")
            && (start..start + span).any(|k| !is_function_stutter_word(word(k)));
        whole.then_some(end)
    })
}

/// A preposition that ties one thing to another.
fn leads(word: &str) -> bool {
    matches!(
        word,
        "about"
            | "around"
            | "at"
            | "by"
            | "for"
            | "from"
            | "in"
            | "inside"
            | "into"
            | "of"
            | "on"
            | "over"
            | "to"
            | "under"
            | "with"
            | "within"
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
    // "And so on and so on", but "and in the, and in the".
    let stops_short = matches!(
        last_lower,
        "the" | "a" | "an" | "my" | "our" | "your" | "his" | "its" | "their"
    );
    let is_coord_emphatic = matches!(first_lower, "and" | "or")
        && !(stops_short || SUBJECTS.contains(&last_lower) || last_lower == "then");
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
    let names_a_thing = matches!(
        first_lower,
        "the" | "a" | "an" | "my" | "our" | "your" | "this" | "that" | "these" | "those"
    );
    // "I keep, um, I keep changing it", "that the first one, um, that the first one failed": a
    // hesitation and the same words again.
    let hesitated = tokens[start + span - 1].had_hesitation_after
        && (SUBJECTS.contains(&first_lower) || names_a_thing)
        && !has_subordinate_or_relative_opener(tokens, start, arena);
    let paused = tokens[start + span - 1].ends_comma();
    // "A list of a list of names", "a box in a box in a box": one inside the other.
    let opens_the_next = matches!(last_lower, "the" | "a" | "an" | "my" | "our" | "your")
        && span > 2
        && leads(tokens[start + span - 2].lower_str(arena));
    let is_a_thing = matches!(
        first_lower,
        "the" | "a" | "an" | "my" | "our" | "your" | "his" | "her" | "their"
    ) || prev_active(tokens, start).is_some_and(|p| {
        matches!(
            tokens[p].lower_str(arena),
            "the" | "a" | "an" | "my" | "our" | "your"
        )
    }) || !(is_function_stutter_word(first_lower)
        || is_auxiliary(first_lower)
        || is_plain_verb(first_lower)
        || IMPERATIVE_STARTERS.contains(&first_lower)
        || first_lower.ends_with("ing")
        || first_lower.ends_with("ed"));
    if (leads(last_lower) || opens_the_next)
        && is_a_thing
        && !all_function
        && !paused
        && !tokens[start + span - 1].had_hesitation_after
    {
        return None;
    }
    let counts_a_thing = span == 2 && counts_a_thing(tokens, start, arena);
    let certain = all_function
        || is_incomplete_tail
        || is_let_opener
        || is_epistemic_opener
        || hesitated
        || counts_a_thing;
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
    // "Fit the plan to the day, the day to the plan": each is meant.
    let tied = names_a_thing
        && paused
        && prev_active(tokens, start).is_some_and(|p| {
            !tokens[p].ends_comma() && follower == Some(tokens[p].lower_str(arena))
        });
    if tied {
        return None;
    }
    // "All in all in all", "day by day by day".
    if follower == Some(first_lower) && (leads(last_lower) || last_lower == "after") {
        return None;
    }
    // "If you can, you can start", "when it's over, it's over" and "that's how it is, it is what it
    // is": two clauses. Only after "if you have the, you have the" the first one is not whole.
    let has_an_opener = has_subordinate_or_relative_opener(tokens, start, arena)
        && !prev_active(tokens, start).is_some_and(|p| tokens[p].ends_comma());
    let conditional = SUBJECTS.contains(&first_lower) && is_auxiliary(last_lower);
    // "Because it's old, and then, and then we" goes on.
    let joins = matches!(first_lower, "and" | "but" | "so" | "or");
    let right_after = prev_active(tokens, start)
        .is_some_and(|p| super::is_subordinate_opener_word(tokens[p].lower_str(arena)));
    let no_verb = matches!(last_lower, "i" | "we" | "he" | "she" | "they");
    let whole = paused && !(is_epistemic_opener || stops_short || no_verb || joins);
    if has_an_opener && ((conditional && (paused || right_after)) || whole) {
        return None;
    }
    // "Tell me where you are, where you are going and who is with you".
    if paused
        && span > 2
        && matches!(
            first_lower,
            "what" | "where" | "who" | "how" | "which" | "why"
        )
        && is_auxiliary(last_lower)
        && !is_sentence_start(tokens, start)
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
