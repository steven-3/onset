//! A spoken list ("Here's three things. One, book the room. Two, send the invite.") becomes
//! numbered lines.
//!
//! "One", "first" and "number two" are ordinary words far more often than they number items,
//! so a list needs positive evidence twice over:
//!
//! - Each marker starts a clause. Either the speaker paused on both sides of it ("One, book
//!   the room." or the recognizer's "2. Send the invite."), or it follows no word that takes a
//!   number ("the first day", "by 1", "with one account") and a subject or an instruction comes
//!   right after it ("one we ship it", "first call the vendor").
//! - The markers count 1, 2, 3 in order and the list as a whole is announced: the words just
//!   before it say a list is coming ("three things", "here are the steps", "the plan is"), and a
//!   count they give matches the items. A list nobody announced counts only when the speaker
//!   paused on both sides of every marker.
//!
//! The scan is one pass over the words and one over the markers, so its cost grows with the
//! length of the dictation and no faster.

use super::words::{Out, Word, push_capitalized, split};

/// How the speaker numbered an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// "One," or "1."
    Cardinal,
    /// "First," or "Firstly,"
    Ordinal,
    /// "Number one," or "Number 1."
    Numbered,
}

/// How sure a marker is that it opens an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Evidence {
    /// It starts a clause, but the speaker paused on at most one side of it.
    Opens,
    /// The speaker paused before and after it.
    Paused,
}

/// An item marker: `len` words from word `at`, naming item `number`.
#[derive(Debug, Clone, Copy)]
struct Marker {
    at: usize,
    len: usize,
    number: u32,
    family: Family,
    evidence: Evidence,
}

impl Marker {
    fn end(&self) -> usize {
        self.at + self.len
    }
}

/// The number of "Finally," and "Lastly,", which end a list of ordinals.
const LAST: u32 = 0;

const CARDINALS: [&str; 10] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];
const ORDINALS: [&str; 10] = [
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
];
const ORDINAL_ADVERBS: [&str; 10] = [
    "firstly",
    "secondly",
    "thirdly",
    "fourthly",
    "fifthly",
    "sixthly",
    "seventhly",
    "eighthly",
    "ninthly",
    "tenthly",
];

/// Words that make the number after them part of the sentence: "the first day", "by 1",
/// "with one account", "every second dollar".
const TAKERS: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "my", "our", "your", "their", "his", "her",
    "its", "at", "by", "for", "from", "in", "into", "of", "on", "to", "with", "about", "than",
    "every", "each", "any", "no", "only", "just", "or",
];

/// Nouns that take a count or a label after them: "issue 2", "room two".
const NUMBERED_NOUNS: &[&str] = &[
    "page", "version", "number", "issue", "branch", "step", "item", "option", "line", "room",
    "level", "chapter", "section", "table", "figure", "gate", "floor",
];

/// Words that open an item's clause: a subject ("one we ship it") or an instruction ("first
/// call the vendor").
const CLAUSE_OPENERS: &[&str] = &[
    "we", "you", "i", "they", "he", "she", "let's", "add", "ask", "back", "book", "bring", "buy",
    "call", "cancel", "change", "check", "choose", "clean", "click", "close", "confirm", "copy",
    "create", "delete", "deploy", "do", "don't", "draft", "email", "fill", "find", "finish", "fix",
    "follow", "get", "give", "go", "have", "install", "keep", "make", "meet", "merge", "move",
    "open", "order", "pack", "paste", "pay", "pick", "plan", "post", "prepare", "press", "print",
    "pull", "push", "put", "read", "remove", "reply", "restart", "review", "run", "save",
    "schedule", "select", "send", "set", "share", "ship", "sign", "start", "stop", "submit", "tag",
    "take", "talk", "tell", "test", "text", "try", "turn", "type", "update", "upload", "use",
    "wait", "wash", "write",
];

/// Nouns that a count before a list names: "three things", "two options".
const LIST_NOUNS: &[&str] = &[
    "things",
    "steps",
    "items",
    "points",
    "options",
    "reasons",
    "questions",
    "ideas",
    "tips",
    "ways",
    "parts",
    "problems",
    "issues",
    "priorities",
    "goals",
    "changes",
    "rules",
    "tasks",
    "takeaways",
];

/// Words before a list that announce one without a count: "here are the steps", "the plan is".
const ANNOUNCERS: &[&str] = &[
    "here",
    "here's",
    "following",
    "follows",
    "list",
    "agenda",
    "plan",
    "steps",
    "things",
    "items",
    "points",
    "options",
    "reasons",
    "questions",
    "ideas",
    "tips",
    "priorities",
    "goals",
    "tasks",
    "takeaways",
];

/// How far before the first marker the announcement may start, in words.
const ANNOUNCE_WINDOW: usize = 12;

pub(super) fn format_lists(text: &str) -> Option<String> {
    let words = split(text);
    let lists = find_lists(&words);
    if lists.is_empty() {
        return None;
    }

    let mut out = Out::with_capacity(text.len());
    let mut next = 0;
    for list in &lists {
        let first = list.markers[0];
        for (i, word) in words.iter().enumerate().take(first.at).skip(next) {
            if i + 1 == first.at {
                write_intro_end(&mut out, &words[..first.at], word);
            } else {
                out.word(word);
            }
        }
        out.line_break(1);
        for (k, marker) in list.markers.iter().enumerate() {
            let stop = list.markers.get(k + 1).map_or(list.end, |m| m.at);
            write_item(&mut out, k + 1, &words[marker.end()..stop]);
            out.line_break(1);
        }
        if list.end < words.len() {
            out.line_break(2);
        }
        next = list.end;
    }
    for word in &words[next..] {
        out.word(word);
    }
    let mut text = out.finish();
    while text.ends_with('\n') {
        text.pop();
    }
    Some(text)
}

/// Ends every numbered line that ends in a word with a full stop. A language model ends each
/// item so when it rewrites a list, and an item it must end itself breaks the draft the local
/// model reads ahead from the transcript, which costs a forward pass per item.
pub(super) fn end_items(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(line);
        let numbered = line
            .split_once(". ")
            .is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if numbered && line.ends_with(char::is_alphanumeric) {
            out.push('.');
        }
    }
    out
}

/// A list: its markers, and the index after its last item.
struct List {
    markers: Vec<Marker>,
    end: usize,
}

/// Fillers the speaker says after a marker's pause: "One, um, update the docs".
const FILLERS: &[&str] = &["um", "uh", "er", "erm", "ah"];

/// Drops a filler that follows a list marker and its pause, before filler removal takes the
/// pause with it ("One, um, update" would become "One update"). Runs before filler removal, and
/// drops nothing but the filler, which filler removal drops anyway.
pub(super) fn keep_marker_pauses(text: &str) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        let word = &words[i];
        out.word(word);
        let marker = cardinal(word).is_some()
            || position(&ORDINALS, word).is_some()
            || position(&ORDINAL_ADVERBS, word).is_some()
            || word.is_any(&["finally", "lastly"]);
        let filler = words
            .get(i + 1)
            .filter(|next| next.is_any(FILLERS) && next.lead.is_empty());
        if marker && word.trail.starts_with(',') && filler.is_some() {
            changed = true;
            i += 2;
        } else {
            i += 1;
        }
    }
    changed.then(|| out.finish())
}

/// The lists in the dictation, each a run of markers numbered 1, 2, 3.
fn find_lists(words: &[Word<'_>]) -> Vec<List> {
    let mut lists = Vec::new();
    let mut current: Vec<Marker> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let Some(marker) = marker_at(words, i) else {
            i += 1;
            continue;
        };
        i = marker.end();
        let follows = current.last().is_some_and(|prev| {
            marker.family == prev.family
                && prev.number != LAST
                && (marker.number == prev.number + 1
                    || (marker.number == LAST && marker.family == Family::Ordinal))
                && has_content(&words[prev.end()..marker.at])
        });
        if follows {
            current.push(marker);
        } else {
            lists.extend(accept(words, std::mem::take(&mut current), marker.at));
            if marker.number == 1 {
                current.push(marker);
            }
        }
    }
    lists.extend(accept(words, current, words.len()));
    lists
}

/// Keeps a run of markers when the evidence says it is a list. Its last item ends with its
/// first sentence, and never past `limit`, the next marker.
fn accept(words: &[Word<'_>], markers: Vec<Marker>, limit: usize) -> Option<List> {
    let last = *markers.last()?;
    let end = last_item_end(words, last.end(), limit);
    if markers.len() < 2 || !has_content(&words[last.end()..end]) {
        return None;
    }
    let all_paused = markers.iter().all(|m| m.evidence == Evidence::Paused);
    let announced = match announcement(words, markers[0].at) {
        Some(Announcement::Count(count)) => count == markers.len(),
        Some(Announcement::Words) => true,
        None => false,
    };
    // An item that only opens a clause holds at least two words: "one we ship it".
    let substantial = markers.iter().enumerate().all(|(k, m)| {
        let stop = markers.get(k + 1).map_or(end, |next| next.at);
        m.evidence == Evidence::Paused || words[m.end()..stop].len() >= 2
    });
    ((announced && substantial) || all_paused).then_some(List { markers, end })
}

fn marker_at(words: &[Word<'_>], i: usize) -> Option<Marker> {
    let word = &words[i];
    let (number, family, len) = if word.is("number") && word.trail.is_empty() {
        let next = words.get(i + 1)?;
        (cardinal(next)?, Family::Numbered, 2)
    } else if let Some(number) = cardinal(word) {
        (number, Family::Cardinal, 1)
    } else if word.lead.is_empty() && word.is_any(&["finally", "lastly"]) {
        (LAST, Family::Ordinal, 1)
    } else {
        let number = position(&ORDINALS, word).or_else(|| position(&ORDINAL_ADVERBS, word))?;
        (number, Family::Ordinal, 1)
    };
    let last = &words[i + len - 1];
    let next = words.get(i + len)?;
    let paused_after = last.trail.starts_with([',', '.', ':', ')', ';']);
    // "And third," and "and third we sign it": the "and" or "then" before a marker opens the
    // item with it.
    let joins = i >= 1
        && words[i - 1].is_any(&["and", "then"])
        && words[i - 1].trail.is_empty()
        && words[i - 1].lead.is_empty();
    let at = if joins { i - 1 } else { i };
    let paused_before = paused_before(words, at);
    let free = paused_before
        || (at > 0
            && !words[at - 1].is_any(TAKERS)
            && !(family == Family::Cardinal && words[at - 1].is_any(NUMBERED_NOUNS)));
    let opens = next.is_any(CLAUSE_OPENERS) && next.lead.is_empty();
    let evidence = if paused_before && paused_after {
        Evidence::Paused
    } else if free && opens {
        Evidence::Opens
    } else {
        return None;
    };
    Some(Marker {
        at,
        len: i + len - at,
        number,
        family,
        evidence,
    })
}

/// The speaker paused before word `at`: it starts the dictation or a line, or punctuation ends
/// the word before it ("add . Second," counts the lone full stop).
fn paused_before(words: &[Word<'_>], at: usize) -> bool {
    if at == 0 || words[at].starts_line() {
        return true;
    }
    let prev = &words[at - 1];
    prev.ends_clause() || matches!(prev.core, "." | "!" | "?" | ";" | ":")
}

/// "one" or "1" with nothing else in the word.
fn cardinal(word: &Word<'_>) -> Option<u32> {
    if !word.lead.is_empty() {
        return None;
    }
    if let Some(number) = position(&CARDINALS, word) {
        return Some(number);
    }
    let number: u32 = word.core.parse().ok()?;
    (1..=20).contains(&number).then_some(number)
}

fn position(table: &[&str], word: &Word<'_>) -> Option<u32> {
    if !word.lead.is_empty() {
        return None;
    }
    table.iter().position(|w| word.is(w)).map(|p| p as u32 + 1)
}

enum Announcement {
    /// "three things": the list has this many items.
    Count(usize),
    /// "here are the steps": a list follows.
    Words,
}

/// What the words just before the first marker say about a list, read back at most
/// `ANNOUNCE_WINDOW` words and no further than the start of the sentence before.
fn announcement(words: &[Word<'_>], at: usize) -> Option<Announcement> {
    let mut start = at.saturating_sub(ANNOUNCE_WINDOW);
    let mut sentence_ends = 0;
    for k in (start..at).rev() {
        if k + 1 < at && words[k].ends_sentence() {
            sentence_ends += 1;
            if sentence_ends == 2 {
                start = k + 1;
                break;
            }
        }
    }
    let window = &words[start..at];
    let count = window.iter().enumerate().find_map(|(k, word)| {
        let count = cardinal(word)? as usize;
        let noun = window[k + 1..].iter().take(2).any(|w| w.is_any(LIST_NOUNS));
        (count >= 2 && noun).then_some(count)
    });
    if let Some(count) = count {
        return Some(Announcement::Count(count));
    }
    let plan_is = window
        .windows(2)
        .any(|pair| pair[0].is("plan") && pair[1].is("is"));
    (plan_is || window.iter().any(|w| w.is_any(ANNOUNCERS))).then_some(Announcement::Words)
}

fn has_content(words: &[Word<'_>]) -> bool {
    words.iter().any(|w| !w.core.is_empty())
}

/// The last item ends with its first sentence when more text follows it, and at `limit`.
fn last_item_end(words: &[Word<'_>], start: usize, limit: usize) -> usize {
    for (i, word) in words.iter().enumerate().take(limit).skip(start) {
        if i > start && word.starts_line() {
            return i;
        }
        if word.ends_sentence() && i + 1 < words.len() {
            return i + 1;
        }
    }
    limit
}

fn write_intro_end(out: &mut Out, intro: &[Word<'_>], last: &Word<'_>) {
    out.gap(last.gap);
    out.push(last.lead);
    out.push(last.core);
    let trail = last.trail.trim_end_matches(['.', ',', ';', ':']);
    out.push(trail);
    if trail.ends_with(['?', '!']) {
        return;
    }
    if last.trail.ends_with('.') && !announces_list(intro) {
        out.push(".");
    } else {
        out.push(":");
    }
}

fn announces_list(intro: &[Word<'_>]) -> bool {
    let sentence_start = intro[..intro.len() - 1]
        .iter()
        .rposition(Word::ends_sentence)
        .map_or(0, |i| i + 1);
    intro[sentence_start..].iter().any(|w| {
        w.is_any(ANNOUNCERS)
            || w.is_any(&["these", "this"])
            || w.is_any(&CARDINALS[1..])
            || (!w.core.is_empty() && w.core.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Writes one item: every word the speaker said in it, the first capitalized, without the
/// pause that ended it.
fn write_item(out: &mut Out, number: usize, item: &[Word<'_>]) {
    let several_sentences = item
        .iter()
        .take(item.len().saturating_sub(1))
        .any(Word::ends_sentence);
    let mut text = String::new();
    for (i, word) in item.iter().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        let trail = if i + 1 == item.len() && !several_sentences {
            word.trail.trim_end_matches(['.', ',', ';', ':'])
        } else {
            word.trail
        };
        text.push_str(word.lead);
        text.push_str(word.core);
        text.push_str(trail);
    }
    let mut line = format!("{number}. ");
    push_capitalized(&mut line, &text);
    out.push(&line);
}
