//! Words said to the listener that tell a reader nothing: a tag that waits for a nod ("right?",
//! "you know what I mean?"), a word set off between two pauses ("we, basically, sold it"), a
//! "yeah" after the word that joins two sentences. Where such a word answers, asks, limits or
//! says how much, it stays.

use super::commas::is_auxiliary;
use super::like::{is_ing_form, is_plain_verb, is_quality, starts_a_noun_phrase};
use super::marks::lower;
use super::{
    Depth, KIND_OF_TAXONOMIC_PREV, SUBJECTS, Token, is_mention_word, is_sentence_start,
    is_subject_contraction, mark_removed, next_active, opens_with_a_verb, prev_active,
};
use crate::accept::so_says_what_for;

/// From the third on, the tags of one dictation are a habit and ask nothing. Only the ones before
/// it count, so that what comes later does not change a text already written.
const A_HABIT: usize = 3;

pub(super) fn remove_asides(tokens: &mut [Token<'_>], arena: &str, depth: Depth) {
    if depth == Depth::Tone {
        return;
    }
    let mut tags = 0;
    if depth == Depth::Deep {
        cut_the_run_up(tokens, arena);
    }
    for i in 0..tokens.len() {
        if tokens[i].removed || tokens[i].protected {
            continue;
        }
        match tokens[i].lower_str(arena) {
            "right" if tokens[i].trailing == "?" => {
                tags += usize::from(i > 0 && tokens[i - 1].ends_comma());
                cut_tag(tokens, i, i + 1, arena, tags >= A_HABIT);
            }
            "you" => {
                if let Some(end) = asks_if_followed(tokens, i, arena) {
                    cut_tag(tokens, i, end, arena, true);
                }
            }
            "basically" | "honestly" => {
                if adds_nothing(tokens, i, arena, depth) {
                    mark_removed(tokens, i, i + 1);
                }
            }
            "yeah" if only_joins(tokens, i, arena) => mark_removed(tokens, i, i + 1),
            "kind" | "sort" if softens(tokens, i, arena) => {
                mark_removed(tokens, i, i + 2);
            }
            "or" | "and" if depth == Depth::Deep && trails_off(tokens, i, arena) => {
                mark_removed(tokens, i, i + 2);
            }
            "actually" | "clearly" | "obviously" | "literally" | "probably"
                if said_better_later(tokens, i, arena) =>
            {
                mark_removed(tokens, i, i + 1);
            }
            _ => {}
        }
    }
}

/// "Okay, so my neighbor", "alright so we": the first words of a dictation, before it says
/// anything.
fn cut_the_run_up(tokens: &mut [Token<'_>], arena: &str) {
    let at = |k: usize| tokens.get(k).map_or("", |tok| tok.lower_str(arena));
    let ready = matches!(at(0), "okay" | "ok" | "alright") && at(1) == "so";
    let whole = tokens
        .iter()
        .take(2)
        .all(|tok| !tok.protected && !tok.ends_sentence() && matches!(tok.trailing, "" | ","));
    if ready && whole && tokens.len() > 3 && !tokens[2].protected {
        // "Okay, so it doesn't tip over": "so" says what for.
        let rest: Vec<String> = (2..5).map(|k| at(k).to_owned()).collect();
        mark_removed(tokens, 0, if so_says_what_for(&rest) { 1 } else { 2 });
    }
}

fn word<'a>(tokens: &[Token<'_>], at: Option<usize>, arena: &'a str) -> &'a str {
    at.map_or("", |at| tokens[at].lower_str(arena))
}

/// The word before `i` in the same sentence.
fn before(tokens: &[Token<'_>], i: usize) -> Option<usize> {
    if is_sentence_start(tokens, i) {
        return None;
    }
    prev_active(tokens, i)
}

/// The word after `i` in the same sentence.
fn after(tokens: &[Token<'_>], i: usize) -> Option<usize> {
    next_active(tokens, i)
        .filter(|&n| !tokens[i].ends_sentence() && !tokens[n].has_newline_before())
}

/// "You know what I mean?" and "you see what I mean?" after a pause: where the tag ends.
fn asks_if_followed(tokens: &[Token<'_>], i: usize, arena: &str) -> Option<usize> {
    let at = |k: usize| tokens.get(i + k).map_or("", |tok| tok.lower_str(arena));
    let set_off = i > 0 && tokens[i - 1].pauses();
    let says = matches!(at(1), "know" | "see" | "get")
        && at(2) == "what"
        && at(3) == "i"
        && matches!(at(4), "mean" | "meant" | "mean?");
    let whole = (i..i + 4).all(|k| {
        tokens
            .get(k)
            .is_some_and(|tok| tok.trailing.is_empty() && !tok.protected)
    });
    let ends = tokens
        .get(i + 4)
        .is_some_and(|tok| tok.ends_sentence() || tok.ends_comma());
    (set_off && says && whole && ends).then_some(i + 5)
}

/// Cuts a tag that asks nothing: the speaker goes on without an answer. The sentence before it
/// ends with a full stop, or goes on when it was only a condition.
fn cut_tag(tokens: &mut [Token<'_>], from: usize, to: usize, arena: &str, habit: bool) {
    let Some(last) = from.checked_sub(1).filter(|&p| {
        !tokens[p].removed && tokens[p].trailing == "," && !tokens[from].has_newline_before()
    }) else {
        return;
    };
    let mut start = last;
    while !is_sentence_start(tokens, start) {
        let Some(p) = prev_active(tokens, start) else {
            break;
        };
        start = p;
    }
    let mut opener = start;
    while matches!(
        tokens[opener].lower_str(arena),
        "so" | "and" | "but" | "because" | "then" | "like" | "okay" | "well"
    ) && opener < last
    {
        opener = next_active(tokens, opener).unwrap_or(last);
    }
    let first = tokens[opener].lower_str(arena);
    let second = word(tokens, after(tokens, opener), arena);
    let what = matches!(first, "what" | "how" | "why" | "when" | "where" | "who");
    // "Is it full, right?" asks.
    if is_auxiliary(first) || (what && is_auxiliary(second)) {
        return;
    }
    let next = next_active(tokens, to - 1).filter(|&n| n < tokens.len());
    if tokens[to - 1].ends_comma() {
        if habit {
            mark_removed(tokens, from, to);
        }
        return;
    }
    let is_tag_of_meaning = to - from > 1;
    let condition = matches!(first, "if" | "when" | "whenever" | "once")
        && !(start..last).any(|k| !tokens[k].removed && tokens[k].pauses());
    let next_word = word(tokens, next, arena);
    let goes_on = matches!(next_word, "so" | "and" | "because" | "but" | "then")
        && next.is_some_and(|n| !asks(tokens, n));
    let cuts = is_tag_of_meaning || (next.is_some() && (habit || condition || goes_on));
    if !cuts {
        return;
    }
    let starts_new_line = next.is_some_and(|n| tokens[n].has_newline_before());
    let leads_in = |k: usize| {
        let word = tokens[k].lower_str(arena);
        matches!(
            word,
            "and" | "but" | "so" | "yeah" | "okay" | "well" | "like"
        )
    };
    // "And yeah, you know what I mean?" leaves nothing.
    let from = if start > 0 && (start..=last).all(|k| tokens[k].removed || leads_in(k)) {
        start
    } else {
        from
    };
    for tok in &mut tokens[from..to] {
        tok.removed = true;
    }
    match next.filter(|_| condition && !starts_new_line) {
        // "If it rains, right? We stay in": the main clause comes after the tag.
        Some(n) => lower(tokens, n, arena, false),
        None if from > last => tokens[last].trailing = ".",
        None => {}
    }
}

/// The sentence that starts at `start` ends with a question mark.
fn asks(tokens: &[Token<'_>], start: usize) -> bool {
    tokens[start..]
        .iter()
        .filter(|tok| !tok.removed)
        .find(|tok| tok.ends_sentence())
        .is_some_and(|tok| tok.terminal_punct() == Some('?'))
}

/// "Basically" and "honestly" that say neither how much ("basically the same", "it's basically
/// done") nor how ("she answered honestly").
fn adds_nothing(tokens: &[Token<'_>], i: usize, arena: &str, depth: Depth) -> bool {
    let (p, n) = (before(tokens, i), after(tokens, i));
    let (prev, next) = (word(tokens, p, arena), word(tokens, n, arena));
    let then = word(tokens, n.and_then(|n| after(tokens, n)), arena);
    if is_mention_word(prev) || is_mention_word(next) || talks_of_words(tokens, arena) {
        return false;
    }
    let pause_before = p.is_some_and(|p| tokens[p].pauses());
    let pause_after = tokens[i].pauses();
    let is_be = matches!(
        prev,
        "is" | "was" | "are" | "were" | "be" | "it's" | "that's"
    );
    let honest = tokens[i].lower_str(arena) == "honestly";
    let Some(n) = n else {
        return false;
    };
    let clause = opens_a_statement(tokens, n, arena) && next != "the" || {
        next == "the" && then != "same" && opens_a_statement(tokens, n, arena)
    };
    if pause_before && pause_after {
        // "It is, basically, done" says how much. "What we do is, basically, wait" does not.
        let does = word(tokens, p.and_then(|p| before(tokens, p)), arena);
        return honest
            || !is_be
            || matches!(does, "do" | "does" | "did")
            || is_plain_verb(next)
            || opens_with_a_verb(next, Some(then));
    }
    if honest {
        // "Which is honestly lovely".
        return depth == Depth::Deep && is_be && !pause_after && is_quality(next);
    }
    let opens = p.is_none() || matches!(prev, "and" | "but" | "so" | "because");
    if opens && p.is_none_or(|p| before(tokens, p).is_none() || !tokens[p].pauses()) {
        return clause;
    }
    if is_be && pause_after {
        return clause;
    }
    // "By basically cooking at home", "us basically sending it".
    if !pause_before && !pause_after && is_ing_form(next) {
        return matches!(
            prev,
            "by" | "of" | "for" | "without" | "us" | "them" | "me" | "you"
        );
    }
    !pause_before
        && !pause_after
        && matches!(prev, "gonna" | "wanna" | "to" | "just" | "should")
        && (is_plain_verb(next) || opens_with_a_verb(next, Some(then)))
}

fn talks_of_words(tokens: &[Token<'_>], arena: &str) -> bool {
    tokens.iter().any(|tok| {
        matches!(
            tok.lower_str(arena),
            "word" | "words" | "filler" | "fillers" | "phrase" | "phrases"
        )
    })
}

/// A clause with its own subject and verb starts at `start`, and is no order.
fn opens_a_statement(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    let first = tokens[start].lower_str(arena);
    if SUBJECTS.contains(&first)
        || matches!(
            first,
            "there"
                | "that's"
                | "what"
                | "when"
                | "if"
                | "people"
                | "every"
                | "everyone"
                | "here's"
        )
    {
        return true;
    }
    if !(starts_a_noun_phrase(first) || matches!(first, "this" | "that" | "these" | "those")) {
        return false;
    }
    let mut at = start;
    for _ in 0..5 {
        let Some(next) = after(tokens, at) else {
            return false;
        };
        if is_auxiliary(tokens[next].lower_str(arena)) {
            return true;
        }
        at = next;
    }
    false
}

/// "But yeah, the paint", "and, yeah, it fits": it opens what follows. "Yeah" alone answers.
fn only_joins(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let Some(p) = before(tokens, i) else {
        return false;
    };
    let joined = matches!(tokens[p].lower_str(arena), "and" | "but" | "so" | "because")
        && before(tokens, p).is_none_or(|b| {
            // "It's like, and yeah": what someone said.
            !matches!(tokens[b].lower_str(arena), "like" | "said" | "says")
        });
    // "And yeah, you know what I mean?" is a tag and nothing else.
    if next_active(tokens, i).is_some_and(|n| asks_if_followed(tokens, n, arena).is_some()) {
        return false;
    }
    let next = word(tokens, after(tokens, i), arena);
    joined && !matches!(next, "" | "yeah" | "right" | "no" | "but") && tokens[i].pauses()
}

/// "She's kind of running the shop": what someone is doing is under way or not. Before a quality
/// ("kind of slow") and a finished action ("it kind of worked") it says how much, and a reader
/// would miss it.
fn softens(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let Some(of) = tokens.get(i + 1) else {
        return false;
    };
    if of.lower_str(arena) != "of"
        || of.removed
        || of.protected
        || !tokens[i].trailing.is_empty()
        || !of.trailing.is_empty()
        || of.has_newline_before()
    {
        return false;
    }
    let (Some(p), Some(n)) = (before(tokens, i), after(tokens, i + 1)) else {
        return false;
    };
    let (prev, next) = (tokens[p].lower_str(arena), tokens[n].lower_str(arena));
    // "Kind of raining, kind of snowing": said of both on purpose.
    let own = tokens[i].lower_str(arena);
    let twice = (0..tokens.len().saturating_sub(1)).any(|k| {
        k != i && tokens[k].lower_str(arena) == own && tokens[k + 1].lower_str(arena) == "of"
    });
    if twice || KIND_OF_TAXONOMIC_PREV.contains(&prev) || talks_of_words(tokens, arena) {
        return false;
    }
    let who = SUBJECTS.contains(&prev)
        || is_auxiliary(prev)
        || matches!(prev, "to" | "just" | "and" | "gonna" | "people" | "that's");
    if !who || tokens[p].pauses() {
        return false;
    }
    // "Kind of interesting to watch", "kind of hoping you would".
    let judges = matches!(
        next,
        "interesting"
            | "boring"
            | "annoying"
            | "confusing"
            | "amazing"
            | "exciting"
            | "surprising"
            | "disappointing"
            | "embarrassing"
            | "frustrating"
            | "tempting"
            | "relaxing"
            | "misleading"
            | "charming"
            | "daunting"
            | "depressing"
            | "distracting"
            | "exhausting"
            | "overwhelming"
            | "satisfying"
            | "shocking"
            | "terrifying"
            | "underwhelming"
            | "liking"
            | "loving"
            | "hating"
            | "hoping"
            | "feeling"
            | "wanting"
            | "looking"
            | "missing"
            | "enjoying"
            | "struggling"
    );
    is_auxiliary_or_contracted(prev) && is_ing_form(next) && !is_quality(next) && !judges
}

/// "Is", "was", "she's".
fn is_auxiliary_or_contracted(word: &str) -> bool {
    is_auxiliary(word) || is_subject_contraction(word) || word.ends_with("'s")
}

/// "Milk or whatever", "paper and whatever", at the end of a clause: it names nothing.
fn trails_off(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let Some(last) = tokens
        .get(i + 1)
        .filter(|tok| tok.lower_str(arena) == "whatever" && !tok.removed && !tok.protected)
    else {
        return false;
    };
    if before(tokens, i).is_none_or(|p| tokens[p].protected) || !tokens[i].trailing.is_empty() {
        return false;
    }
    // "Or whatever he drives" says which.
    if last.ends_comma() {
        // "Or whatever, whatever it is": the second one says which.
        return tokens
            .get(i + 2)
            .is_none_or(|next| next.lower_str(arena) != "whatever");
    }
    if last.ends_sentence() {
        return true;
    }
    match tokens.get(i + 2) {
        None => true,
        Some(next) => {
            !next.has_newline_before()
                && matches!(
                    next.lower_str(arena),
                    "on" | "and" | "so" | "because" | "but"
                )
        }
    }
}

/// "Actually, the test is actually still running": the same word comes back in the sentence and
/// does its work there.
fn said_better_later(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let opens = before(tokens, i).is_none_or(|p| {
        matches!(
            tokens[p].lower_str(arena),
            "well" | "but" | "and" | "so" | "because"
        )
    });
    let own = tokens[i].lower_str(arena);
    let mut at = i;
    for steps in 0..8 {
        let Some(next) = after(tokens, at) else {
            return false;
        };
        at = next;
        if tokens[at].lower_str(arena) == own {
            return opens && steps > 0;
        }
    }
    false
}
