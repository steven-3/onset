//! A spoken list ("Here's three things. One, book the room. Two, send the invite.") becomes
//! numbered lines.
//!
//! "One", "first" and "number two" are ordinary words far more often than they number items,
//! so a list needs positive evidence twice over:
//!
//! - Each marker starts a clause ([`Evidence`]): the speaker paused on both sides of it ("One,
//!   book the room." or the recognizer's "2. Send the invite."), or it follows no word that takes
//!   a number ("the first day", "by 1", "with one account") and either a pause, a subject or an
//!   instruction comes right after it ("one we ship it", "first call the vendor").
//! - The markers count 1, 2, 3 in order, and the more the speaker did to set the list off, the
//!   less else it takes. Pauses on both sides of every marker are enough, and so are three
//!   markers in a row at the start of a sentence that each open a clause. "Step one", "number
//!   one", "first thing" and "bullet" say themselves that a list is on, so two of them are
//!   enough. Otherwise the words just before the list announce it ("three things", "here are the
//!   steps", "the plan is"), and a count they give matches the items.
//!
//! An item the speaker takes back ("no, two, fix the sidebar") is dropped before filler removal,
//! which takes the "no" ([`drop_corrected`]).
//!
//! The scan is one pass over the words and one over the markers, so its cost grows with the
//! length of the dictation and no faster.

use super::counts::{is_plural, is_unit};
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
    /// "Step one," or "Point one,"
    Step,
    /// "First thing," or "The first thing is"
    Thing,
    /// "A," and "B,": the item keeps its letter, which the speaker may name later.
    Letter,
    /// "Bullet,": the item gets a dash.
    Bullet,
}

impl Family {
    /// The words of the marker say that a list is on.
    fn names_a_list(self) -> bool {
        matches!(
            self,
            Self::Numbered | Self::Step | Self::Thing | Self::Bullet
        )
    }
}

/// How sure a marker is that it opens an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Evidence {
    /// Nothing before it takes a number, and what follows may be an item: "one milk two eggs".
    Free,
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
    /// The speaker paused before it.
    set_off: bool,
    /// An instruction follows it: "first call the vendor".
    instructs: bool,
    /// An instruction or a subject follows it: "one we ship it".
    opens: bool,
}

impl Marker {
    fn end(&self) -> usize {
        self.at + self.len
    }
}

/// The number of "Finally," and "Lastly,", which end a list of ordinals.
const LAST: u32 = 0;
/// The number of "Next," and "Bullet,", which go on with the list whatever its last number was.
const NEXT: u32 = u32::MAX;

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

/// Subjects that open an item's clause: "one we ship it".
const SUBJECTS: &[&str] = &[
    "we", "you", "i", "i'm", "i'd", "i'll", "i've", "they", "he", "she", "let's", "it's", "there's",
];

/// Instructions that open an item's clause: "first call the vendor". Sorted for a binary search.
const INSTRUCTIONS: &[&str] = &[
    "add",
    "adjust",
    "align",
    "allow",
    "archive",
    "ask",
    "attach",
    "avoid",
    "back",
    "book",
    "bring",
    "build",
    "bump",
    "buy",
    "call",
    "cancel",
    "center",
    "change",
    "check",
    "choose",
    "clean",
    "clear",
    "click",
    "close",
    "collect",
    "combine",
    "compare",
    "configure",
    "confirm",
    "connect",
    "convert",
    "copy",
    "create",
    "cut",
    "debug",
    "decide",
    "define",
    "delete",
    "deploy",
    "describe",
    "design",
    "disable",
    "do",
    "document",
    "don't",
    "download",
    "draft",
    "drop",
    "edit",
    "email",
    "enable",
    "ensure",
    "explain",
    "export",
    "extract",
    "fill",
    "find",
    "finish",
    "fix",
    "follow",
    "format",
    "generate",
    "get",
    "give",
    "go",
    "handle",
    "have",
    "hide",
    "implement",
    "import",
    "improve",
    "include",
    "increase",
    "install",
    "investigate",
    "invite",
    "keep",
    "launch",
    "list",
    "log",
    "look",
    "lower",
    "make",
    "measure",
    "meet",
    "merge",
    "migrate",
    "mock",
    "move",
    "never",
    "open",
    "order",
    "pack",
    "paste",
    "pay",
    "pick",
    "plan",
    "post",
    "prepare",
    "press",
    "print",
    "publish",
    "pull",
    "push",
    "put",
    "raise",
    "read",
    "rebase",
    "record",
    "redo",
    "reduce",
    "refactor",
    "register",
    "release",
    "remove",
    "rename",
    "render",
    "reorder",
    "repeat",
    "replace",
    "reply",
    "report",
    "rerun",
    "reset",
    "resize",
    "restart",
    "restore",
    "return",
    "revert",
    "review",
    "rewrite",
    "run",
    "save",
    "schedule",
    "scroll",
    "search",
    "select",
    "send",
    "set",
    "share",
    "ship",
    "show",
    "sign",
    "simplify",
    "sort",
    "split",
    "start",
    "stop",
    "submit",
    "support",
    "swap",
    "switch",
    "sync",
    "tag",
    "take",
    "talk",
    "tell",
    "test",
    "text",
    "thank",
    "tidy",
    "translate",
    "try",
    "turn",
    "type",
    "undo",
    "unplug",
    "update",
    "upgrade",
    "upload",
    "use",
    "validate",
    "verify",
    "visit",
    "wait",
    "wash",
    "watch",
    "wire",
    "work",
    "wrap",
    "write",
];

/// Words that a lone marker does not open an item before: "one is red", "two of them", "one more
/// thing", "first come the drinks".
const NO_ITEM: &[&str] = &[
    "is", "isn't", "are", "aren't", "was", "wasn't", "were", "weren't", "be", "has", "had", "will",
    "would", "could", "can", "should", "of", "more", "thing", "things", "day", "time", "times",
    "way", "person", "or", "and", "to", "at", "by", "in", "on", "for", "from", "with", "who",
    "that", "which", "than", "but", "so", "if", "as", "another", "other", "last", "come", "comes",
    "hundred", "thousand", "million", "percent", "point", "am", "pm", "after", "before",
];

/// Words that open what an item names: "one the menu flickers".
const ITEM_OPENERS: &[&str] = &["the", "a", "an", "my", "our", "your", "their", "no", "this"];

/// Words that name the number after them as a place in a list: "step one".
const STEPS: &[&str] = &["step", "point", "item", "task"];

/// What the speaker says before saying an item again: "no, two, fix the sidebar".
const TAKES_BACK: &[&[&str]] = &[
    &["no"],
    &["no", "wait"],
    &["wait", "no"],
    &["wait"],
    &["sorry"],
    &["oh", "sorry"],
    &["no", "sorry"],
    &["actually"],
    &["no", "actually"],
    &["i", "mean"],
    &["scratch", "that"],
    &["make", "that"],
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
    "notes",
    "left",
];

/// Words that open a sentence after the list, when the speaker made no pause before them.
const AFTERWORDS: &[&[&str]] = &[
    &["let", "me", "know"],
    &["please", "let", "me", "know"],
    &["thanks"],
    &["thank", "you"],
    &["that's", "it"],
    &["that's", "all"],
];

/// How far before the first marker the announcement may start, in words.
const ANNOUNCE_WINDOW: usize = 12;

pub(super) fn format_lists(text: &str) -> Option<String> {
    let words = split(text);
    let lists = find_lists(&words, false);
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
            let label = match marker.family {
                Family::Bullet => "-".to_owned(),
                Family::Letter => format!("{}.", char::from(b'A' + k as u8)),
                _ => format!("{}.", k + 1),
            };
            write_item(&mut out, &label, &words[marker.end()..stop]);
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

/// A list: its markers, the index after its last item, and the words of the items the speaker
/// took back.
struct List {
    markers: Vec<Marker>,
    end: usize,
    dropped: Vec<(usize, Marker)>,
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

/// Drops an item the speaker took back and said again: "Two, fix the footer. No, two, fix the
/// sidebar." keeps the second. Runs before filler removal, which may drop the words that say so.
pub(super) fn drop_corrected(text: &str) -> Option<String> {
    let words = split(text);
    let dropped: Vec<(usize, Marker)> = find_lists(&words, true)
        .into_iter()
        .flat_map(|list| list.dropped)
        .collect();
    if dropped.is_empty() {
        return None;
    }
    let mut out = Out::with_capacity(text.len());
    for (i, word) in words.iter().enumerate() {
        if dropped
            .iter()
            .any(|(from, marker)| (*from..marker.at).contains(&i))
        {
            continue;
        }
        out.word(word);
        // The pause that set the item off went with the words before it.
        if word.trail.is_empty() && dropped.iter().any(|(_, marker)| marker.end() == i + 1) {
            out.push(",");
        }
    }
    Some(out.finish())
}

/// The lists in the dictation, each a run of markers numbered 1, 2, 3. With `corrected`, an item
/// said again after "no" takes the place of the one before it.
fn find_lists(words: &[Word<'_>], corrected: bool) -> Vec<List> {
    let mut lists = Vec::new();
    let mut current: Vec<Marker> = Vec::new();
    let mut dropped = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let Some(marker) = marker_at(words, i) else {
            i += 1;
            continue;
        };
        let last = current.last().copied();
        // "Two, add three tests." inside a list set off by pauses: "three" is a count.
        let weak = marker.evidence == Evidence::Free
            || marker.evidence == Evidence::Opens && !marker.set_off && !marker.opens;
        let firm = current.iter().all(|m| m.evidence != Evidence::Free);
        if weak && !current.is_empty() && (firm || last.is_some_and(|m| m.family != marker.family))
        {
            i += 1;
            continue;
        }
        i = marker.end();
        if let Some(missing) = last.and_then(|prev| misheard_between(words, prev, marker)) {
            current.push(missing);
        }
        let last = current.last().copied();
        if corrected
            && let Some(prev) = last.filter(|prev| {
                prev.family == marker.family
                    && prev.number == marker.number
                    && takes_back(words, prev.end(), marker.at)
            })
        {
            dropped.push((prev.at, marker));
            current.pop();
            // The words that take the item back set it off.
            current.push(Marker {
                evidence: Evidence::Paused,
                ..marker
            });
            continue;
        }
        let follows = last.is_some_and(|prev| {
            marker.family == prev.family
                && prev.number != LAST
                && (marker.number == prev.number.wrapping_add(1)
                    || marker.number == NEXT
                    || prev.number == NEXT && marker.number > 1
                    || marker.number == LAST)
                && has_content(&words[prev.end()..marker.at])
        });
        if follows {
            current.push(marker);
        } else {
            let run = std::mem::take(&mut current);
            lists.extend(accept(words, run, std::mem::take(&mut dropped), marker.at));
            if marker.number == 1 || marker.family == Family::Bullet {
                current.push(marker);
            }
        }
    }
    lists.extend(accept(words, current, dropped, words.len()));
    lists
}

/// The marker between two that count on by two: a recognizer writes "one fix the page two update
/// the price three send it" as "1 fix the page to update the price 3 send it".
fn misheard_between(words: &[Word<'_>], prev: Marker, next: Marker) -> Option<Marker> {
    if prev.family != Family::Cardinal
        || next.family != Family::Cardinal
        || prev.evidence == Evidence::Free
        || next.evidence == Evidence::Free
        || next.number != prev.number.checked_add(2)?
    {
        return None;
    }
    let sounds_like: &[&str] = match prev.number + 1 {
        2 => &["to", "too"],
        4 => &["for"],
        _ => return None,
    };
    let mut found = (prev.end() + 1..next.at.saturating_sub(1)).filter(|&at| {
        words[at].is_any(sounds_like) && words[at].lead.is_empty() && is_instruction(&words[at + 1])
    });
    let at = found.next()?;
    // "To" twice: nobody can tell which one it was.
    found.next().is_none().then_some(Marker {
        at,
        len: 1,
        number: prev.number + 1,
        family: Family::Cardinal,
        evidence: Evidence::Opens,
        set_off: false,
        instructs: true,
        opens: true,
    })
}

/// The words before word `at` take back the item that started at `from`.
fn takes_back(words: &[Word<'_>], from: usize, at: usize) -> bool {
    TAKES_BACK.iter().any(|cue| {
        at.checked_sub(cue.len()).is_some_and(|start| {
            start > from
                && words[start - 1].ends_clause()
                && cue.iter().zip(&words[start..at]).all(|(c, w)| w.is(c))
        })
    })
}

/// Keeps a run of markers when the evidence says it is a list. Its last item never goes past
/// `limit`, the next marker.
fn accept(
    words: &[Word<'_>],
    markers: Vec<Marker>,
    dropped: Vec<(usize, Marker)>,
    limit: usize,
) -> Option<List> {
    let (first, last) = (*markers.first()?, *markers.last()?);
    let several_sentences = markers.windows(2).any(|pair| {
        words[pair[0].end()..pair[1].at.max(1) - 1]
            .iter()
            .any(Word::ends_sentence)
    });
    let end = last_item_end(words, last.end(), limit, several_sentences);
    if markers.len() < 2 || !has_content(&words[last.end()..end]) {
        return None;
    }
    // An item without pauses around its marker holds at least two words: "one we ship it".
    let substantial = |wanted: usize| {
        markers.iter().enumerate().all(|(k, m)| {
            let stop = markers.get(k + 1).map_or(end, |next| next.at);
            m.evidence == Evidence::Paused || stop - m.end() >= wanted
        })
    };
    // "First, we ate. Next, we slept." tells a story.
    if first.family == Family::Ordinal
        && markers.iter().any(|m| m.number == NEXT)
        && (markers.len() < 3 || !markers.iter().all(|m| m.instructs))
    {
        return None;
    }
    let weakest = markers.iter().map(|m| m.evidence).min()?;
    let announced = match announcement(words, first.at) {
        Some(Announcement::Count(count)) => count == markers.len(),
        Some(Announcement::Words) => weakest >= Evidence::Opens || markers.len() >= 3,
        None => false,
    };
    // "I need you to one rename the button two remove ..."
    let starts = first.set_off || first.at > 0 && words[first.at - 1].is("to");
    let enough = if first.family.names_a_list() { 2 } else { 3 };
    // "Two arms, one heart and two eyes" counts them, "two bugs one the menu flickers two the
    // search is slow" lists them.
    let items = weakest > Evidence::Free
        || markers.len() >= 3
        || markers
            .iter()
            .all(|m| words[m.end()].is_any(ITEM_OPENERS) || m.opens);
    // "First, I'm busy, and second, I'm tired" gives reasons in a sentence.
    let reasons = first.family == Family::Ordinal
        && markers.len() == 2
        && markers.iter().any(|m| m.opens && !m.instructs);
    let accepted = weakest == Evidence::Paused && !reasons
        || announced && items && substantial(if weakest == Evidence::Free { 1 } else { 2 })
        || weakest == Evidence::Opens
            && markers.len() >= enough
            && (starts
                || markers.iter().all(|m| m.instructs)
                || markers[1..].iter().all(|m| m.evidence == Evidence::Paused))
            && substantial(2);
    accepted.then_some(List {
        markers,
        end,
        dropped,
    })
}

fn marker_at(words: &[Word<'_>], i: usize) -> Option<Marker> {
    let word = &words[i];
    let (number, family, mut len) = named_marker(words, i)?;
    let last = &words[i + len - 1];
    let next = words.get(i + len)?;
    let paused_after = last.trail.starts_with([',', '.', ':', ')', ';']);
    // "And third," and "and third we sign it": the "and" or "then" before a marker opens the
    // item with it.
    let joins = i >= 1
        && words[i - 1].is_any(&["and", "then", "or"])
        && words[i - 1].trail.is_empty()
        && words[i - 1].lead.is_empty();
    let at = if joins { i - 1 } else { i };
    let set_off = paused_before(words, at);
    let instructs = next.lead.is_empty() && is_instruction(next);
    let opens = instructs || next.is_any(SUBJECTS) && next.lead.is_empty();
    let taken = at > 0
        && (words[at - 1].is_any(TAKERS)
            && !(words[at - 1].is("to") && (instructs || paused_after))
            || family == Family::Cardinal && !instructs && words[at - 1].is_any(NUMBERED_NOUNS));
    let free = set_off || !taken;
    let evidence = if family == Family::Thing {
        // "First thing tomorrow" and "the first thing I noticed" open nothing.
        let names = last.is("is") || last.is("to");
        if !set_off || !(paused_after || names || instructs) || next.is_any(NO_ITEM) {
            return None;
        }
        Evidence::Paused
    } else if family == Family::Letter || number == NEXT && family == Family::Ordinal {
        // "A. Fix the header B. Update the footer C. Ship it"
        let initial = family == Family::Letter && last.trail == "." && instructs;
        if !paused_after || !(set_off || initial) {
            return None;
        }
        if set_off {
            Evidence::Paused
        } else {
            Evidence::Opens
        }
    } else if set_off && paused_after {
        Evidence::Paused
    } else if free && (opens || paused_after) {
        Evidence::Opens
    } else if family == Family::Step && set_off && next.is("is") && instructs_after(words, i + len)
    {
        // "Step one is to open the app."
        len += 2;
        Evidence::Opens
    } else if free
        && word.trail.is_empty()
        && !next.is_any(NO_ITEM)
        && cardinal(next).is_none()
        && !is_unit(next)
    {
        Evidence::Free
    } else {
        return None;
    };
    Some(Marker {
        at,
        len: i + len - at,
        number,
        family,
        evidence,
        set_off,
        instructs,
        opens,
    })
}

/// The words of a marker at word `i`: its number, its family and how many words it takes.
fn named_marker(words: &[Word<'_>], i: usize) -> Option<(u32, Family, usize)> {
    let word = &words[i];
    if !word.lead.is_empty() {
        return None;
    }
    let next = words.get(i + 1);
    let joined = word.trail.is_empty();
    if joined && let Some(number) = next.and_then(cardinal) {
        if word.is("number") {
            return Some((number, Family::Numbered, 2));
        }
        if word.is_any(STEPS) {
            return Some((number, Family::Step, 2));
        }
    }
    let bullet = usize::from(word.is_any(&["next", "new", "another"]) && joined);
    if words.get(i + bullet).is_some_and(|w| w.is("bullet")) {
        let point = words[i + bullet].trail.is_empty()
            && words.get(i + bullet + 1).is_some_and(|w| w.is("point"));
        return Some((NEXT, Family::Bullet, bullet + 1 + usize::from(point)));
    }
    if let Some(number) = cardinal(word) {
        return Some((number, Family::Cardinal, 1));
    }
    let the = usize::from(word.is("the") && joined);
    let place = words.get(i + the)?;
    let number = position(&ORDINALS, place)
        .or_else(|| place.is("next").then_some(NEXT))
        .or_else(|| place.is_any(&["last", "final"]).then_some(LAST));
    if let Some(number) = number
        && place.trail.is_empty()
        && words.get(i + the + 1).is_some_and(|w| w.is("thing"))
    {
        // "The first thing is", "First thing is to call".
        let thing = i + the + 1;
        let is = words[thing].trail.is_empty() && words.get(thing + 1).is_some_and(|w| w.is("is"));
        let to = is && instructs_after(words, thing + 1);
        return Some((
            number,
            Family::Thing,
            the + 2 + usize::from(is) + usize::from(to),
        ));
    }
    if the == 1 {
        return None;
    }
    if word.is_any(&["finally", "lastly"]) {
        return Some((LAST, Family::Ordinal, 1));
    }
    if word.is("next") {
        return Some((NEXT, Family::Ordinal, 1));
    }
    if let [letter @ (b'A'..=b'J' | b'a'..=b'j')] = word.core.as_bytes() {
        let number = u32::from(letter.to_ascii_uppercase() - b'A') + 1;
        return Some((number, Family::Letter, 1));
    }
    let number = position(&ORDINALS, word).or_else(|| position(&ORDINAL_ADVERBS, word))?;
    Some((number, Family::Ordinal, 1))
}

/// "is to open": word `at` is "is", and an instruction follows after "to".
fn instructs_after(words: &[Word<'_>], at: usize) -> bool {
    words[at].trail.is_empty()
        && words
            .get(at + 1)
            .is_some_and(|w| w.is("to") && w.trail.is_empty())
        && words.get(at + 2).is_some_and(is_instruction)
}

fn is_instruction(word: &Word<'_>) -> bool {
    INSTRUCTIONS
        .binary_search_by(|known| {
            known
                .bytes()
                .cmp(word.core.bytes().map(|b| b.to_ascii_lowercase()))
        })
        .is_ok()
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
        let noun = window[k + 1..]
            .iter()
            .take(2)
            .any(|w| w.is_any(LIST_NOUNS) || is_plural(w) && !is_unit(w));
        (count >= 2 && word.trail.is_empty() && noun).then_some(count)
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

/// Where the last item ends: with its first sentence when more text follows it, and at `limit`.
/// A sentence about the item stays with it ("Two, the search is slow. It takes forever."), and
/// words that close a message do not ("three ship it let me know if that works").
/// `several_sentences` says an item before it has more than one.
fn last_item_end(words: &[Word<'_>], start: usize, limit: usize, several_sentences: bool) -> usize {
    for i in start..limit {
        if i > start
            && (words[i].starts_line()
                || AFTERWORDS.iter().any(|phrase| {
                    words
                        .get(i..i + phrase.len())
                        .is_some_and(|said| said.iter().zip(*phrase).all(|(w, p)| w.is(p)))
                }))
        {
            return i;
        }
        if words[i].ends_sentence() && i + 1 < words.len() {
            let next = &words[i + 1];
            let about_it = next.is_any(&["it", "it's", "its", "they", "they're"])
                || several_sentences && next.is_any(&["this", "these", "because"]);
            if !about_it || i + 1 >= limit {
                return i + 1;
            }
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
            || w.is_any(LIST_NOUNS)
            || w.is_any(&["these", "this"])
            || w.is_any(&CARDINALS[1..])
            || (!w.core.is_empty() && w.core.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Writes one item: every word the speaker said in it, the first capitalized, without the
/// pause that ended it.
fn write_item(out: &mut Out, label: &str, item: &[Word<'_>]) {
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
    let mut line = format!("{label} ");
    push_capitalized(&mut line, &text);
    out.push(&line);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_instructions_are_sorted_for_binary_search() {
        assert!(super::INSTRUCTIONS.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
