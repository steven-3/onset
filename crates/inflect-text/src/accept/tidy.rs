//! The Prompt style's own cuts, for a dictation no model rewrites: greetings, sign-offs, the
//! words a sentence starts with while the speaker thinks ("okay so", "oh yeah"), and softeners
//! that say nothing ("honestly", "basically"). A small part of `FLUFF`: frames such as "can you"
//! and hedges such as "maybe" stay, and so does any cut the acceptance check would refuse.

use super::prompt::{
    check_prompt_edit, corrects_itself, empty_tag, list_marker_len, lower_words, sentence_len,
    so_says_what_for, word_spans,
};
use super::{AcceptanceDecision, Formatting};
use crate::fillers::{is_auxiliary, is_mention_word, joins_with_a_comma, opens_with_a_verb};
use crate::smart::keeps_its_case;

/// `rules` without its spoken fluff, or `None` when nothing goes or the edit would not pass the
/// check a model's edit of the same text must pass. What the word rules cut before is no part of
/// it: a "right?" they took out is no question this lost.
pub(crate) fn cut_spoken_fluff(rules: &str, formatting: Formatting) -> Option<String> {
    let sentences = split_sentences(rules);
    let cuts = cut_each(&sentences);
    if cuts.iter().all(Option::is_none) {
        return None;
    }
    if corrects_itself(rules) {
        return None;
    }
    // `check_prompt_output` without its search for a tidier text, which this is. A dictation of
    // greetings only ("Hello. Hi there.") goes out as it was said.
    let passes = |said: &str, wrote: &str| {
        wrote.contains(char::is_alphanumeric)
            && matches!(
                check_prompt_edit(said.trim(), wrote.trim(), formatting),
                AcceptanceDecision::Accept(_)
            )
    };
    let whole = join(&sentences, &cuts);
    if passes(rules, &whole) {
        return Some(whole);
    }
    let cuts: Vec<Option<String>> = sentences
        .iter()
        .zip(cuts)
        .map(|(sentence, cut)| cut.filter(|cut| cut.is_empty() || passes(sentence.text, cut)))
        .collect();
    let some = join(&sentences, &cuts);
    (some != rules && passes(rules, &some)).then_some(some)
}

/// `text` with every cut the rules would make, for a caller that checks the result.
pub(super) fn cut(text: &str) -> String {
    let sentences = split_sentences(text);
    join(&sentences, &cut_each(&sentences))
}

/// One sentence of a text and what stands around it. The pieces of a text, put back together,
/// are the text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sentence<'a> {
    /// The marker of a list line ("- ", "2. ") the sentence opens.
    pub marker: &'a str,
    pub text: &'a str,
    /// The spaces or line break after it.
    pub gap: &'a str,
}

pub(crate) fn split_sentences(text: &str) -> Vec<Sentence<'_>> {
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        let marker = list_marker_len(line);
        let (mut mark, mut rest) = line.split_at(marker);
        while !rest.is_empty() {
            let (sentence, tail) = rest.split_at(sentence_len(rest));
            let body = sentence.trim_end();
            out.push(Sentence {
                marker: mark,
                text: body,
                gap: &sentence[body.len()..],
            });
            mark = "";
            rest = tail;
        }
    }
    out
}

pub(super) fn join(sentences: &[Sentence<'_>], cuts: &[Option<String>]) -> String {
    let mut out = String::new();
    for (sentence, cut) in sentences.iter().zip(cuts) {
        let text = cut.as_deref().unwrap_or(sentence.text);
        // A dropped sentence takes its space with it, not its line break.
        if text.is_empty() && !sentence.gap.contains('\n') && sentence.marker.is_empty() {
            continue;
        }
        out.push_str(sentence.marker);
        out.push_str(text);
        out.push_str(sentence.gap);
    }
    out.trim_end().to_owned()
}

/// What each sentence becomes: `None` when nothing goes, an empty text when all of it does.
pub(super) fn cut_each(sentences: &[Sentence<'_>]) -> Vec<Option<String>> {
    // In a dictation about words, a softener may be one of them.
    let about_words = sentences.iter().any(|sentence| {
        lower_words(sentence.text).iter().any(|word| {
            matches!(
                word.as_str(),
                "word" | "words" | "filler" | "fillers" | "phrase" | "phrases"
            )
        })
    });
    let last = sentences.len().saturating_sub(1);
    let mut in_quote = false;
    sentences
        .iter()
        .enumerate()
        .map(|(at, sentence)| {
            let quotes = sentence.text.matches(['"', '`', '“', '”']).count();
            let quoted = in_quote || quotes > 0;
            in_quote ^= quotes % 2 == 1;
            if quoted {
                return None;
            }
            let next = sentences.get(at + 1).map(|next| next.text);
            // "What should the sign say? Hello."
            let answers = at > 0 && sentences[at - 1].text.ends_with('?');
            cut_sentence(sentence.text, at == 0, next, about_words)
                .filter(|cut| !cut.is_empty() || (last > 0 && !answers))
        })
        .collect()
}

fn cut_sentence(
    sentence: &str,
    first: bool,
    next: Option<&str>,
    about_words: bool,
) -> Option<String> {
    let opened = cut_openers(sentence, first, about_words);
    let mut text = opened.unwrap_or_else(|| sentence.to_owned());
    if text.is_empty() {
        return Some(text);
    }
    if !about_words {
        text = cut_softeners(&text);
        text = cut_tail(&text, next);
        // "And yeah, you know what I mean?" leaves "And yeah."
        if text != sentence && only_leads_in(&text) {
            return Some(String::new());
        }
    }
    if next.is_none() {
        text = cut_sign_off(&text);
    }
    (text != sentence).then_some(text)
}

/// Nothing is left of a sentence but the words that joined it to the one before: "And yeah."
/// A "yeah" alone may be an answer.
pub(super) fn only_leads_in(text: &str) -> bool {
    let words = lower_words(text);
    words.len() > 1
        && matches!(words[0].as_str(), "and" | "but" | "so")
        && words[1..]
            .iter()
            .all(|word| matches!(word.as_str(), "yeah" | "okay" | "right" | "so" | "like"))
}

/// A clause with its own subject starts with these words, so an adverb before it says how the
/// speaker takes it. Without one ("obviously, bring another chair") the adverb is the only sign
/// that the words are no order.
pub(super) fn has_a_subject(words: &[String]) -> bool {
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    if opens_with_a_verb(word(0), words.get(1).map(String::as_str)) {
        return false;
    }
    let opens = starts_a_clause(word(0), false)
        && !matches!(word(0), "for" | "here" | "in" | "on" | "please");
    opens
        || words
            .iter()
            .take(5)
            .skip(1)
            .take_while(|word| {
                !matches!(
                    word.as_str(),
                    "that" | "which" | "who" | "what" | "how" | "where" | "if" | "when"
                )
            })
            .any(|word| is_auxiliary(word))
}

/// What stands between an opener and the next word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    Comma,
    Space,
    End,
}

/// `sentence` without the openers it starts with, its new first word capitalized, or `None`.
/// Empty when it holds nothing else ("Hey Claude, quick question.").
fn cut_openers(sentence: &str, first: bool, about_words: bool) -> Option<String> {
    let spans = word_spans(sentence);
    let words = lower_words(sentence);
    if spans.len() != words.len() || spans.first()?.0 != 0 {
        return None;
    }
    let asks = sentence.ends_with('?');
    let mut at = 0;
    // Only greetings and "quick question" may take a whole sentence with them: "Okay." and
    // "Yeah." can be answers.
    let mut only_greetings = true;
    while let Some((len, greets)) = opener_len(sentence, &spans, &words, at, first, asks) {
        if about_words && matches!(words[at].as_str(), "honestly" | "basically") {
            break;
        }
        at += len;
        only_greetings &= greets;
    }
    if at == 0 {
        return None;
    }
    if at == words.len() {
        return (only_greetings && !asks).then(String::new);
    }
    Some(capitalized(&sentence[spans[at].0..]))
}

/// `text` with a capital first letter, unless its first word is code ("useEffect", "src/app.ts",
/// "npm").
pub fn capitalized(text: &str) -> String {
    let word = text.split_whitespace().next().unwrap_or_default();
    let is_code = keeps_its_case(
        word,
        text.trim_start().get(word.len()..).unwrap_or_default(),
    ) || word.chars().skip(1).any(char::is_uppercase)
        || word
            .trim_end_matches(['.', ',', '?', '!', ':', ';'])
            .contains(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '’' | '-'));
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if !is_code => first.to_uppercase().chain(chars).collect(),
        _ => text.to_owned(),
    }
}

/// How many words the opener at `at` takes, and whether it is a greeting or an announcement
/// that may be a sentence of its own.
fn opener_len(
    sentence: &str,
    spans: &[(usize, usize)],
    words: &[String],
    at: usize,
    first: bool,
    asks: bool,
) -> Option<(usize, bool)> {
    let word = |k: usize| words.get(at + k).map_or("", String::as_str);
    let after = |len: usize| {
        let end = spans[at + len - 1].1;
        match spans.get(at + len) {
            None => After::End,
            Some(&(next, _)) if sentence[end..next].starts_with(',') => After::Comma,
            Some(&(next, _)) if sentence[end..next].trim().is_empty() => After::Space,
            // A dash or a colon ties the word to what follows.
            Some(_) => After::End,
        }
    };
    let whole_at_end = |len: usize| at + len == words.len();
    // "So basically the same" says how much.
    let clause_at = |k: usize| starts_a_clause(word(k), asks) && word(k + 1) != "same";
    let asks_politely = |k: usize| matches!(word(k), "can" | "could" | "would");
    let greeting = |len: usize| {
        let ends = whole_at_end(len) || after(len) == After::Comma;
        (ends || clause_at(len) || asks_politely(len)).then_some((len, true))
    };
    match (word(0), word(1)) {
        ("hey" | "hi", "claude" | "codex" | "chatgpt" | "there") => greeting(2),
        ("quick", "question" | "thing") | ("heads", "up") => {
            (whole_at_end(2) || after(2) == After::Comma).then_some((2, true))
        }
        ("just", "a") if word(2) == "heads" && word(3) == "up" => {
            (whole_at_end(4) || after(4) == After::Comma).then_some((4, true))
        }
        ("thanks", _) if whole_at_end(1) => Some((1, true)),
        ("thank", "you") if whole_at_end(2) => Some((2, true)),
        ("thanks", "in") if word(2) == "advance" && whole_at_end(3) => Some((3, true)),
        ("yo", _) => (after(1) == After::Comma).then_some((1, true)),
        ("hey" | "hi", _) => greeting(1),
        ("hello", next) if next != "world" => greeting(1).filter(|_| after(1) != After::Space),
        ("the", "thing") if word(2) == "is" => (after(3) == After::Comma).then_some((3, false)),
        ("oh", "yeah") => (after(2) == After::Comma || word(2) == "so").then_some((2, false)),
        ("okay" | "ok" | "alright", next) => {
            let goes = match after(1) {
                // "Okay, but only until six" answers.
                After::Comma => next != "but",
                After::Space => next == "so" || clause_at(1) || asks_politely(1),
                After::End => false,
            };
            goes.then_some((1, false))
        }
        // A "yeah" may answer a question, also one that was only told. "So yeah" and "yeah, so"
        // do not.
        ("yeah", next) => {
            let ends = after(1) == After::Comma || (after(1) == After::Space && next == "so");
            (ends
                && (at > 0 || (next == "so" && !first))
                && !matches!(next, "but" | "no" | "not" | "only" | "except"))
            .then_some((1, false))
        }
        ("so", "yeah" | "basically") if after(1) == After::Space => (after(2) == After::Comma
            || (after(2) == After::Space && clause_at(2)))
        .then_some((2, false)),
        // Later in a dictation "so" draws a conclusion from the sentence before.
        ("so", next) => {
            let goes = match after(1) {
                After::Comma => next != "far",
                // "Okay so" opens whatever follows it.
                After::Space if at > 0 => {
                    !matches!(
                        next,
                        "that" | "far" | "much" | "many" | "long" | "be" | "as"
                    ) && (asks || !VERBS_FIRST.contains(&next))
                }
                After::Space => clause_at(1),
                After::End => false,
            };
            let aims = so_says_what_for(&words[at + 1..]);
            // "So what?"
            let alone = spans.len() == at + 2;
            ((first || at > 0) && goes && !aims && !alone).then_some((1, false))
        }
        ("honestly" | "basically", _)
            if after(1) != After::End && !has_a_subject(&words[at + 1..]) =>
        {
            None
        }
        ("anyway" | "anyways" | "honestly" | "basically", _) => (after(1) == After::Comma
            || (at > 0 && word(0) == "basically" && after(1) == After::Space && clause_at(1)))
        .then_some((1, false)),
        _ => None,
    }
}

/// `word` can be the first of a clause, so the opener before it is not part of what it says:
/// "so the page" and "so why does", not "so far", "so that" or "so good".
fn starts_a_clause(word: &str, asks: bool) -> bool {
    const STARTERS: &[&str] = &[
        "a", "an", "for", "he", "he's", "here", "here's", "how", "i", "i'd", "i'll", "i'm", "i've",
        "if", "in", "it", "it's", "let's", "my", "on", "our", "please", "she", "she's", "the",
        "there", "there's", "these", "they", "they're", "this", "those", "we", "we'd", "we'll",
        "we're", "we've", "what", "when", "where", "which", "who", "why", "you", "you're", "your",
    ];
    STARTERS.contains(&word) || (asks && VERBS_FIRST.contains(&word))
}

/// Verbs that stand before their subject in a question ("so does it"), and after "so" in an
/// answer that names one ("so does the client").
const VERBS_FIRST: &[&str] = &[
    "are", "can", "could", "did", "do", "does", "is", "should", "was", "were", "will", "would",
];

/// `text` without the softeners inside it.
fn cut_softeners(text: &str) -> String {
    let mut text = text.to_owned();
    let mut from = 0;
    loop {
        let spans = word_spans(&text);
        let words = lower_words(&text);
        if spans.len() != words.len() {
            return text;
        }
        let Some((at, len)) = (from.max(1)..words.len())
            .find_map(|at| softener_len(&text, &spans, &words, at).map(|len| (at, len)))
        else {
            return text;
        };
        text = without_words(&text, &spans, at, len);
        from = at;
    }
}

fn softener_len(
    text: &str,
    spans: &[(usize, usize)],
    words: &[String],
    at: usize,
) -> Option<usize> {
    let word = |k: usize| words.get(k).map(String::as_str);
    let prev = word(at - 1)?;
    if is_mention_word(prev) {
        return None;
    }
    let comma_before = text[spans[at - 1].1..spans[at].0].starts_with(',');
    let comma_after = |len: usize| {
        spans
            .get(at + len)
            .is_some_and(|&(next, _)| text[spans[at + len - 1].1..next].starts_with(','))
    };
    let ends = |len: usize| at + len == words.len();
    let plain_after = |len: usize| {
        spans
            .get(at + len)
            .is_some_and(|&(next, _)| text[spans[at + len - 1].1..next].trim().is_empty())
    };
    let verb_after = |len: usize| {
        plain_after(len) && word(at + len).is_some_and(|w| opens_with_a_verb(w, word(at + len + 1)))
    };
    match (word(at)?, word(at + 1)) {
        ("honestly", _) => (comma_before && (comma_after(1) || ends(1))).then_some(1),
        // "Basically the same" and "it's basically done" say how much: those stay.
        ("basically", _) => {
            let between = comma_before && comma_after(1) && !BE.contains(&prev);
            let before_a_verb = matches!(prev, "gonna" | "wanna" | "to" | "just" | "should");
            (between || (before_a_verb && verb_after(1))).then_some(1)
        }
        ("you", Some("know")) => {
            let says_nothing = word(at + 2).is_some_and(|w| {
                !NOUN_OPENERS.contains(&w)
                    && !matches!(w, "who" | "what" | "how" | "why" | "where" | "when" | "if")
            });
            (!comma_before && plain_after(2) && says_nothing && BE.contains(&prev)).then_some(2)
        }
        _ => None,
    }
}

const BE: &[&str] = &["is", "was", "are", "were", "it's", "that's"];

const NOUN_OPENERS: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "it", "them", "him", "her", "my", "your",
    "our", "their", "his", "me", "us", "about",
];

/// `text` without the `len` words at `at`, joined as the word rules join two sides of a cut.
fn without_words(text: &str, spans: &[(usize, usize)], at: usize, len: usize) -> String {
    let (left, end) = (&text[..spans[at - 1].1], spans[at + len - 1].1);
    let Some(&(next, _)) = spans.get(at + len) else {
        return format!("{left}{}", &text[end..]);
    };
    let right = &text[next..];
    let paused = |from: usize| text[from..].starts_with(',');
    let comma = joins_with_a_comma(left, right, paused(left.len()), paused(end));
    format!("{left}{}{right}", if comma { ", " } else { " " })
}

/// `text` without the words at its end that ask or add nothing: "it's big, you know what I
/// mean?", "paint it blue or whatever".
fn cut_tail(text: &str, next: Option<&str>) -> String {
    if let Some(at) = empty_tag(text, next) {
        return format!("{}.", &text[..at]);
    }
    let body = text.trim_end_matches('.');
    let Some(at) = body.len().checked_sub(" or whatever".len()) else {
        return text.to_owned();
    };
    if at > 0 && body.is_char_boundary(at) && body[at..].eq_ignore_ascii_case(" or whatever") {
        return format!(
            "{}{}",
            body[..at].trim_end_matches(','),
            &text[body.len()..]
        );
    }
    text.to_owned()
}

/// `text` without the thanks its last words add after a comma ("rename the file, thanks").
fn cut_sign_off(text: &str) -> String {
    let body = text.trim_end_matches(['.', '!']);
    for sign_off in [", thanks in advance", ", thank you", ", thanks"] {
        let Some(at) = body.len().checked_sub(sign_off.len()) else {
            continue;
        };
        if body.is_char_boundary(at) && body[at..].eq_ignore_ascii_case(sign_off) && at > 0 {
            return format!("{}{}", &body[..at], &text[body.len()..]);
        }
    }
    text.to_owned()
}
