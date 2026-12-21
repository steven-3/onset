//! Spoken formatting commands: line and paragraph breaks, quotation marks and parentheses.
//!
//! The words of a command ("new line", "quote", "open paren") are ordinary English too, so a
//! command counts only on evidence that the speaker said it as one:
//!
//! - A break ("new line", "new paragraph") stands alone between two pauses: the recognizer put
//!   punctuation before it and after it (or it ends the dictation). "Dear Sam, new line, thanks"
//!   breaks; "Delete the trailing new line" does not.
//! - A quotation has both ends: an opening word ("quote", "open quote", "in quotes") and a
//!   closing one ("unquote", "end quote", "close quote"). The opening word follows a pause or a
//!   verb that introduces words ("said", "wrote", "is", "call it"), which rules out "quote the
//!   price" and "a quote for labor". "in quotes" right after such a verb may instead end at the
//!   next comma, if one comes within four words: "He said in quotes ship it, and left".
//! - Parentheses have both ends, and the opening one follows a pause.

use super::words::{Out, Word, split};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    /// "quote", "open quote": opens a quotation when the words before it introduce one.
    OpenQuote,
    /// "in quotes": opens a quotation anywhere, but only an explicit closer ends it.
    InQuotes,
    /// "unquote", "end quote", "close quote".
    CloseQuote,
    /// "and quote": how both recognizers wrote a spoken "unquote".
    AndQuote,
    OpenParen,
    CloseParen,
    NewLine,
    NewParagraph,
}

/// The words of each command, longest first so "end quote" wins over "quote".
const PHRASES: &[(&[&str], Command)] = &[
    (&["in", "quotation", "marks"], Command::InQuotes),
    (&["end", "of", "quote"], Command::CloseQuote),
    (&["open", "quote"], Command::OpenQuote),
    (&["open", "quotes"], Command::OpenQuote),
    (&["begin", "quote"], Command::OpenQuote),
    (&["start", "quote"], Command::OpenQuote),
    (&["in", "quotations"], Command::InQuotes),
    (&["in", "quotes"], Command::InQuotes),
    (&["end", "quote"], Command::CloseQuote),
    (&["end", "quotes"], Command::CloseQuote),
    (&["close", "quote"], Command::CloseQuote),
    (&["close", "quotes"], Command::CloseQuote),
    (&["and", "quote"], Command::AndQuote),
    (&["unquote"], Command::CloseQuote),
    (&["quote"], Command::OpenQuote),
    (&["open", "paren"], Command::OpenParen),
    (&["open", "parenthesis"], Command::OpenParen),
    (&["open", "parentheses"], Command::OpenParen),
    (&["close", "paren"], Command::CloseParen),
    (&["close", "parenthesis"], Command::CloseParen),
    (&["close", "parentheses"], Command::CloseParen),
    (&["end", "paren"], Command::CloseParen),
    (&["new", "paragraph"], Command::NewParagraph),
    (&["next", "paragraph"], Command::NewParagraph),
    (&["new", "line"], Command::NewLine),
    (&["next", "line"], Command::NewLine),
];

/// Verbs that introduce the words after them: "she wrote quote see you soon unquote".
const INTRODUCERS: &[&str] = &[
    "said", "say", "says", "saying", "wrote", "write", "writes", "typed", "type", "types",
    "called", "call", "named", "titled", "reads", "replied", "answered", "asked", "told", "tell",
    "is", "was", "be", "are", "were",
];

/// Words between an introducing verb and the quotation: "call it quote", "tell them quote".
const OBJECT_PRONOUNS: &[&str] = &["it", "them", "him", "her", "me", "us", "you"];

/// Words that start the clause after a pause, which makes the command before them part of a
/// series ("tab, new line, and space") rather than a break.
const SERIES_WORDS: &[&str] = &["and", "or", "nor", "etc"];

/// Words that open a reported clause rather than a quotation: "says in quotes that it's
/// optional".
const NOT_QUOTED: &[&str] = &[
    "that", "how", "what", "if", "whether", "because", "for", "when", "so", "as", "to", "with",
];

/// Lines that keep the comma before a break: "Dear Sam," and "Best,".
const SALUTATIONS: &[&str] = &[
    "dear",
    "hi",
    "hello",
    "hey",
    "best",
    "thanks",
    "thank",
    "regards",
    "cheers",
    "sincerely",
    "yours",
    "love",
    "warmly",
    "kind",
];

/// The most words a quotation or parenthesis may hold.
const MAX_WRAPPED: usize = 20;
/// The most words "in quotes" wraps when a comma, not a closing command, ends it.
const MAX_OPEN_QUOTE: usize = 4;

/// Writes "new line" and "new paragraph" as breaks.
pub(super) fn format_breaks(text: &str) -> Option<String> {
    rewrite(text, |out, words, i, command, len| match command {
        Command::NewLine | Command::NewParagraph => write_break(out, words, i, len, command),
        _ => None,
    })
}

/// Writes quotations and parentheses.
pub(super) fn format_quotes(text: &str) -> Option<String> {
    rewrite(text, |out, words, i, command, len| match command {
        Command::OpenQuote | Command::InQuotes | Command::OpenParen => {
            write_wrapped(out, words, i, len, command)
        }
        _ => None,
    })
}

/// Copies the text word by word, letting `apply` rewrite each command it accepts. `apply`
/// returns the index after the words it consumed.
fn rewrite(
    text: &str,
    apply: impl Fn(&mut Out, &[Word<'_>], usize, Command, usize) -> Option<usize>,
) -> Option<String> {
    let words = split(text);
    let mut out = Out::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < words.len() {
        if let Some((command, len)) = command_at(&words, i)
            && let Some(next) = apply(&mut out, &words, i, command, len)
        {
            i = next;
            changed = true;
            continue;
        }
        if out.ends_with('\n') {
            // A line the speaker started reads as a sentence, for the rules and for the model.
            out.word_starting_line(&words[i]);
        } else {
            out.word(&words[i]);
        }
        i += 1;
    }
    changed.then(|| out.finish())
}

/// The command spoken at word `i`, and how many words it takes. The words carry no punctuation
/// inside the phrase and are written like spoken words: not in capitals ("NEW LINE"), and
/// capitalized only where a sentence starts ("New Line Cinema" is a name).
fn command_at(words: &[Word<'_>], i: usize) -> Option<(Command, usize)> {
    let sentence_start = i == 0 || words[i - 1].ends_sentence() || words[i].starts_line();
    PHRASES.iter().find_map(|(phrase, command)| {
        let span = words.get(i..i + phrase.len())?;
        let matches = span
            .iter()
            .zip(phrase.iter())
            .enumerate()
            .all(|(k, (w, p))| {
                let written_as_speech = if k == 0 && sentence_start {
                    !w.core.chars().skip(1).any(char::is_uppercase)
                } else {
                    !w.core.chars().any(char::is_uppercase)
                };
                w.is(p)
                    && written_as_speech
                    && w.lead.is_empty()
                    && (k + 1 == phrase.len() || w.trail.is_empty())
            });
        matches.then_some((*command, phrase.len()))
    })
}

/// A break stands alone: a pause before it, and a pause or the end of the dictation after it.
fn write_break(
    out: &mut Out,
    words: &[Word<'_>],
    i: usize,
    len: usize,
    command: Command,
) -> Option<usize> {
    let prev = words.get(i.checked_sub(1)?)?;
    let last = &words[i + len - 1];
    let next = words.get(i + len);
    let paused_before = prev.ends_clause();
    let paused_after = next.is_none() || last.ends_clause();
    if !paused_before || !paused_after || next.is_some_and(|n| n.is_any(SERIES_WORDS)) {
        return None;
    }
    if !is_salutation(out.current_line()) {
        out.trim_end_matches(&[',', ';']);
    }
    out.line_break(if command == Command::NewLine { 1 } else { 2 });
    Some(i + len)
}

fn is_salutation(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let first = words.next().map(|w| {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .to_ascii_lowercase()
    });
    first.is_some_and(|w| SALUTATIONS.contains(&w.as_str())) && words.count() < 4
}

/// The words before an opening command introduce a quotation: a pause, a verb such as "said"
/// or "is", or such a verb and a pronoun ("call it").
fn introduced(words: &[Word<'_>], i: usize) -> bool {
    let before = |k: usize| i.checked_sub(k).map(|at| &words[at]);
    match (before(1), before(2)) {
        (None, _) => true,
        (Some(prev), _) if prev.ends_clause() || prev.is_any(INTRODUCERS) => true,
        (Some(prev), Some(verb)) => {
            prev.is_any(OBJECT_PRONOUNS) && verb.is_any(INTRODUCERS) && verb.trail.is_empty()
        }
        (Some(_), None) => false,
    }
}

/// Writes the words between an opening command and its closing one inside quotation marks or
/// parentheses. Returns the index after the closing command.
fn write_wrapped(
    out: &mut Out,
    words: &[Word<'_>],
    i: usize,
    len: usize,
    command: Command,
) -> Option<usize> {
    let paren = command == Command::OpenParen;
    let opened = match command {
        Command::OpenQuote => introduced(words, i),
        Command::InQuotes => true,
        _ => i == 0 || words[i - 1].ends_clause(),
    };
    if !opened {
        return None;
    }
    let start = i + len;
    let (end, after, next) = match find_closer(words, start, paren) {
        Some((at, closer_len)) => {
            let closer_trail = words[at + closer_len - 1].trail;
            (at, closer_trail.trim_matches([',', ';']), at + closer_len)
        }
        None if command == Command::InQuotes && introduced_directly(words, i) => {
            let end = open_quote_end(words, start)?;
            (end, words[end - 1].trail, end)
        }
        None => return None,
    };
    let content = &words[start..end];
    if content.is_empty() {
        return None;
    }

    let (open, close) = if paren { ('(', ')') } else { ('"', '"') };
    out.trim_end_matches(&[',']);
    out.gap(words[i].gap);
    let mut wrapped = String::new();
    wrapped.push(open);
    for (k, word) in content.iter().enumerate() {
        if k > 0 {
            wrapped.push(' ');
        }
        wrapped.push_str(word.lead);
        wrapped.push_str(word.core);
        if k + 1 < content.len() {
            wrapped.push_str(word.trail);
        } else {
            wrapped.push_str(word.trail.trim_end_matches([',', ';']));
        }
    }
    wrapped.push(close);
    wrapped.push_str(after);
    out.push(&wrapped);
    Some(next)
}

/// "in quotes" right after a verb that introduces words: "he said in quotes ship it, and left".
fn introduced_directly(words: &[Word<'_>], i: usize) -> bool {
    i > 0 && words[i - 1].is_any(INTRODUCERS) && words[i - 1].trail.is_empty()
}

/// The closing command of a quotation or parenthesis that starts at word `start`, as its index
/// and length. An "and quote" closes only before a pause or a word that goes on with the
/// sentence ("and quote and move on"), not before an object ("and quote the tax").
fn find_closer(words: &[Word<'_>], start: usize, paren: bool) -> Option<(usize, usize)> {
    let limit = words.len().min(start + MAX_WRAPPED + 1);
    for j in start..limit {
        if j > start && words[j].starts_line() {
            return None;
        }
        match command_at(words, j) {
            Some((Command::CloseParen, len)) if paren => {
                return (!words[j - 1].is_any(&["a", "an", "the"])).then_some((j, len));
            }
            Some((Command::CloseQuote, len)) if !paren => return Some((j, len)),
            Some((Command::AndQuote, len)) if !paren && j > start => {
                let next = words.get(j + len);
                let closes = words[j + len - 1].ends_clause()
                    || next.is_none_or(|n| n.is_any(&["and", "then", "so", "but"]));
                if closes {
                    return Some((j, len));
                }
            }
            Some((Command::OpenQuote | Command::InQuotes, _)) if !paren && j > start => {
                return None;
            }
            Some((Command::OpenParen, _)) if paren && j > start => return None,
            _ => {}
        }
    }
    None
}

/// "in quotes" with no closing command wraps the few words up to a comma that the sentence
/// goes on after.
fn open_quote_end(words: &[Word<'_>], start: usize) -> Option<usize> {
    if words.get(start)?.is_any(NOT_QUOTED) {
        return None;
    }
    for (k, word) in words.iter().enumerate().skip(start).take(MAX_OPEN_QUOTE) {
        if k > start && word.starts_line() {
            return None;
        }
        if word.ends_clause() {
            let comma = word.trail.starts_with(',');
            return (comma && k + 1 < words.len()).then_some(k + 1);
        }
    }
    None
}
