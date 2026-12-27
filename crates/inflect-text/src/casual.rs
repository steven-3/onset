//! Casual: the Clean text written the way people text. An ordinary word (letters, digits,
//! apostrophes, hyphens), a number or a dotted abbreviation loses the full stops, commas,
//! semicolons and colons after it, so sentences run on with one space between them, and a
//! sentence starts in lower case unless its first word keeps a capital for its own sake. Any
//! other word (an emoticon, a `:name:` code, a URL, a path, a file name, code, an emoji) stays as
//! Clean wrote it, case included, but for the full stop that ends its sentence. Last, a phrase that
//! people type as letters is written that way ([`SHORTHAND`]).

use crate::smart;
use crate::vocab::VocabMatcher;
use std::borrow::Cow;

/// The marks Casual takes off the end of an ordinary word.
const MARKS: &[char] = &['.', ',', ';', ':'];

/// Marks that end a sentence and stay.
const KEPT: &[char] = &['?', '!', '\u{2026}'];

/// Characters that open a word before its letters: `"hey` and `(maybe`.
const OPENERS: &[char] = &[
    '"', '\u{201c}', '\'', '\u{2018}', '(', '[', '\u{bf}', '\u{a1}',
];

/// Characters that close a word after its letters: `way."` and `(later).`.
const CLOSERS: &[char] = &['"', '\u{201d}', '\'', '\u{2019}', ')', ']'];

/// Abbreviations whose full stop stays.
const KEEP_STOP_AFTER: &[&str] = &[
    "etc", "mr", "mrs", "ms", "dr", "prof", "st", "jr", "sr", "vs", "inc", "ltd", "co", "approx",
    "ave", "blvd", "rd", "apt", "ste", "dept", "oz", "lb", "lbs", "ft",
];

/// Titles: the name after one is inside the sentence, and one that starts a sentence keeps its
/// capital.
const TITLES: &[&str] = &["mr", "mrs", "ms", "dr", "prof", "st"];

/// What people say in full and type as letters, always in lower case. Only exclamations that have
/// one short form everybody reads.
const SHORTHAND: &[(&[&str], &str)] = &[
    (&["what", "the", "fuck"], "wtf"),
    (&["what", "the", "hell"], "wth"),
    (&["shut", "the", "fuck", "up"], "stfu"),
    (&["oh", "my", "god"], "omg"),
];

/// Casual's text for `clean`, the Clean text of a dictation. Text in another language comes out
/// as Clean wrote it, and so does any text these rules would empty or change in more than they
/// may (see [`keeps_what_was_said`]).
pub(crate) fn write(clean: &str, vocabulary: &VocabMatcher) -> String {
    if smart::looks_foreign(clean) {
        return clean.to_owned();
    }
    let casual = relax(clean, vocabulary);
    if casual.is_empty() || !keeps_what_was_said(clean, &casual) {
        return clean.to_owned();
    }
    shorten(clean, &casual)
}

/// `casual` with each phrase of [`SHORTHAND`] as its letters. `clean` has the same words and still
/// says where a sentence ends, and a phrase never runs over that.
fn shorten(clean: &str, casual: &str) -> String {
    let (said, words) = (split(clean), split(casual));
    let mut out = String::with_capacity(casual.len());
    let mut i = 0;
    while let Some(word) = words.get(i) {
        out.push_str(word.gap);
        if let Some((phrase, letters)) = SHORTHAND
            .iter()
            .find(|(phrase, _)| says(&said[i..], phrase))
        {
            i += phrase.len();
            out.push_str(parts(word.text).lead);
            out.push_str(letters);
            out.push_str(parts(words[i - 1].text).tail);
        } else {
            i += 1;
            out.push_str(word.text);
        }
    }
    out
}

/// Whether `words` open with `phrase`, on one line and with nothing but a comma between its words.
fn says(words: &[Word<'_>], phrase: &[&str]) -> bool {
    words.len() >= phrase.len()
        && phrase.iter().enumerate().all(|(i, wanted)| {
            let Parts { lead, core, tail } = parts(words[i].text);
            core.eq_ignore_ascii_case(wanted)
                && !words[i].code
                && (i == 0 || lead.is_empty() && !words[i].gap.contains('\n'))
                && (i + 1 == phrase.len() || matches!(tail, "" | ","))
        })
}

/// A word of the text and the whitespace before it.
struct Word<'a> {
    gap: &'a str,
    text: &'a str,
    /// The word starts a sentence or a line.
    starts: bool,
    /// The word is part of code: a call such as `foo(x, y);`, from its name to its `)`.
    code: bool,
}

/// A word split into the quotes and brackets that open it, its core, and the punctuation,
/// quotes and brackets after the core.
struct Parts<'a> {
    lead: &'a str,
    core: &'a str,
    tail: &'a str,
}

fn parts(word: &str) -> Parts<'_> {
    let rest = word.trim_start_matches(OPENERS);
    let core =
        rest.trim_end_matches(|c| MARKS.contains(&c) || KEPT.contains(&c) || CLOSERS.contains(&c));
    Parts {
        lead: &word[..word.len() - rest.len()],
        core,
        tail: &rest[core.len()..],
    }
}

/// Whether a core may lose marks and case: a word of letters, digits, apostrophes and hyphens,
/// a number ("$12.50", "7:30", "1,200", "15%"), or a dotted abbreviation ("p.m", "U.S").
fn is_ordinary(core: &str) -> bool {
    let word = core.starts_with(char::is_alphanumeric)
        && core
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}' | '-'));
    let number = core
        .trim_start_matches(['$', '\u{20ac}', '\u{a3}'])
        .trim_end_matches('%')
        .split(['.', ',', ':'])
        .all(|group| !group.is_empty() && group.bytes().all(|b| b.is_ascii_digit()));
    word || number || is_dotted(core)
}

/// A word whose full stop is its own: the "etc" of "etc.", the "a.m" of "a.m.".
pub(crate) fn is_abbreviation(core: &str) -> bool {
    KEEP_STOP_AFTER
        .iter()
        .any(|known| core.eq_ignore_ascii_case(known))
        || is_dotted(core)
}

/// "e.g", "U.S", "p.m", "Ph.D": letters in groups of one or two between dots.
fn is_dotted(core: &str) -> bool {
    core.contains('.')
        && core.split('.').all(|group| {
            (1..=2).contains(&group.chars().count()) && group.chars().all(char::is_alphabetic)
        })
}

/// "J" of "J. R. Miller".
fn is_initial(core: &str) -> bool {
    let mut chars = core.chars();
    chars.next().is_some_and(char::is_uppercase) && chars.next().is_none()
}

/// "report.pdf." and "&&.": a word that ends in one full stop. An ellipsis is not one.
fn ends_in_stop(word: &str) -> bool {
    word.strip_suffix('.')
        .is_some_and(|rest| !rest.is_empty() && !rest.ends_with('.'))
}

/// Whether a full stop at the end of a word ends a sentence: no word comes after it on its line,
/// or the next one starts with a capital, as Clean writes a sentence's first word.
fn stop_ends_sentence(next: Option<&Word<'_>>) -> bool {
    next.is_none_or(|next| starts_with_capital(next.text))
}

fn starts_with_capital(word: &str) -> bool {
    word.chars()
        .find(|c| c.is_alphanumeric())
        .is_some_and(char::is_uppercase)
}

/// The word after the `i`th, when it is on the same line.
fn next_on_line<'w, 'a>(words: &'w [Word<'a>], i: usize) -> Option<&'w Word<'a>> {
    words.get(i + 1).filter(|next| !next.gap.contains('\n'))
}

/// Whether an ordinary core's tail is not punctuation to drop: it holds an emoticon (":)",
/// ";)"), or the core is a drive letter ("C:").
fn keeps_marks(core: &str, tail: &str) -> bool {
    let emoticon = tail.char_indices().any(|(at, _)| {
        tail[at..].starts_with([':', ';']) && tail[at + 1..].starts_with([')', ']'])
    });
    emoticon || core.chars().count() == 1 && tail.starts_with(':')
}

/// The tail Casual writes after an ordinary core, or `None` when it keeps its marks (see
/// [`keeps_marks`]). `name_follows` says a capitalised word comes next on the line, so an
/// initial's full stop belongs to a name ("J. Smith"), not to the sentence ("plan B.").
fn relax_tail<'a>(core: &str, tail: &'a str, name_follows: bool) -> Option<Cow<'a, str>> {
    if keeps_marks(core, tail) {
        return None;
    }
    if tail.contains("..") || !tail.contains(MARKS) {
        return Some(Cow::Borrowed(tail));
    }
    let mut keep_stop = is_dotted(core)
        || is_initial(core) && name_follows
        || KEEP_STOP_AFTER.contains(&core.to_lowercase().as_str());
    let mut out = String::with_capacity(tail.len());
    for c in tail.chars() {
        if c == '.' && keep_stop {
            out.push(c);
            keep_stop = false;
        } else if !MARKS.contains(&c) {
            out.push(c);
        }
    }
    Some(Cow::Owned(out))
}

/// What Casual writes for `word`, and whether the word may lose its first capital. `next` is
/// the word after it on its line.
fn relax_word<'a>(
    word: &Word<'a>,
    list_marker: bool,
    next: Option<&Word<'_>>,
) -> (Cow<'a, str>, bool) {
    let text = word.text;
    if list_marker {
        return (Cow::Borrowed(text), false);
    }
    let Parts { lead, core, tail } = parts(text);
    if !word.code && is_ordinary(core) {
        let name_follows = next.is_some_and(|next| starts_with_capital(next.text));
        match relax_tail(core, tail, name_follows) {
            Some(Cow::Borrowed(_)) => return (Cow::Borrowed(text), true),
            Some(Cow::Owned(new_tail)) => {
                return (Cow::Owned(format!("{lead}{core}{new_tail}")), true);
            }
            None => {}
        }
    }
    if ends_in_stop(text) && stop_ends_sentence(next) {
        return (Cow::Borrowed(&text[..text.len() - 1]), false);
    }
    (Cow::Borrowed(text), false)
}

fn relax(text: &str, vocabulary: &VocabMatcher) -> String {
    let words = split(text);
    let mut out = String::with_capacity(text.len());
    for (i, word) in words.iter().enumerate() {
        if !out.is_empty() {
            out.push_str(word.gap);
        }
        let line_start = i == 0 || word.gap.contains('\n');
        let next = next_on_line(&words, i);
        let marker = line_start && next.is_some() && is_list_marker(word.text);
        let (relaxed, ordinary) = relax_word(word, marker, next);
        let lower = ordinary && word.starts && !keeps_capital(&words, word.text, vocabulary);
        push_word(&mut out, &relaxed, lower);
    }
    out
}

fn split(text: &str) -> Vec<Word<'_>> {
    let mut words: Vec<Word<'_>> = Vec::with_capacity(text.len() / 5 + 1);
    let mut rest = text;
    let mut depth = 0usize;
    while let Some(start) = rest.find(|c: char| !c.is_whitespace()) {
        let end = rest[start..]
            .find(char::is_whitespace)
            .map_or(rest.len(), |len| start + len);
        let gap = &rest[..start];
        let text = &rest[start..end];
        // A word with no letter or digit, such as an emoji or a "-" bullet, hands the start of
        // its sentence to the word after it.
        let starts = words.last().is_none_or(|prev| {
            gap.contains('\n')
                || ends_sentence(prev.text)
                || prev.starts && !prev.text.contains(char::is_alphanumeric)
        });
        let code = depth > 0 || opens_call(text);
        if code {
            depth = (depth + text.matches('(').count()).saturating_sub(text.matches(')').count());
        }
        words.push(Word {
            gap,
            text,
            starts,
            code,
        });
        rest = &rest[end..];
    }
    words
}

/// "foo(x,": a bracket right after a name.
fn opens_call(word: &str) -> bool {
    word.char_indices().any(|(at, c)| {
        c == '('
            && word[..at]
                .chars()
                .next_back()
                .is_some_and(|before| before.is_alphanumeric() || before == '_')
    })
}

/// Whether the word after `word` starts a sentence, as Clean saw it: Clean capitalised it. A
/// title or an initial ends none.
fn ends_sentence(word: &str) -> bool {
    let body = word.trim_end_matches(CLOSERS);
    if body.ends_with(['!', '?', ':', '\u{2026}']) {
        return true;
    }
    body.strip_suffix('.').is_some_and(|stem| {
        let stem = bare(stem);
        !TITLES.contains(&stem.to_lowercase().as_str()) && !is_initial(stem)
    })
}

/// "1." at the start of a line of a numbered list.
fn is_list_marker(word: &str) -> bool {
    word.strip_suffix('.')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `word` without the punctuation around it, apostrophes and dots inside kept.
fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

/// "Sarah" of "Sarah's".
fn stem(word: &str) -> &str {
    let bare = bare(word);
    bare.strip_suffix("'s")
        .or_else(|| bare.strip_suffix("\u{2019}s"))
        .unwrap_or(bare)
}

/// Whether the first word of a sentence keeps its capital: "I" in any form, a word with a
/// capital inside (an acronym, "McDonald's"), a title, an initial, a word of a vocabulary
/// term, or a word the recognizer capitalised inside a sentence somewhere in the text.
fn keeps_capital(words: &[Word<'_>], word: &str, vocabulary: &VocabMatcher) -> bool {
    let bare = bare(word);
    let own = stem(word);
    bare == "I"
        || bare.starts_with("I'")
        || bare.starts_with("I\u{2019}")
        || bare.chars().skip(1).any(char::is_uppercase)
        || TITLES.contains(&bare.to_lowercase().as_str())
        || is_initial(bare) && parts(word).tail.starts_with('.')
        || vocabulary.has_term_word(own)
        || words.iter().any(|other| {
            !other.starts && starts_with_capital(other.text) && same_word(stem(other.text), own)
        })
}

fn same_word(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

/// Writes `word`, with its first letter in lower case when `lower` says so and the word
/// starts with a letter.
fn push_word(out: &mut String, word: &str, lower: bool) {
    match word.char_indices().find(|(_, c)| c.is_alphanumeric()) {
        Some((at, c)) if lower && c.is_uppercase() => {
            out.push_str(&word[..at]);
            out.extend(c.to_lowercase());
            out.push_str(&word[at + c.len_utf8()..]);
        }
        _ => out.push_str(word),
    }
}

/// Whether `casual` says what `clean` says: the same whitespace and the same words, each one
/// written as [`may_write`] allows.
fn keeps_what_was_said(clean: &str, casual: &str) -> bool {
    let (from, to) = (split(clean), split(casual));
    from.len() == to.len()
        && from
            .iter()
            .zip(&to)
            .enumerate()
            .all(|(i, (word, written))| {
                word.gap == written.gap && may_write(word, written.text, next_on_line(&from, i))
            })
}

/// Whether Casual may write `word` as `to`: unchanged; without the full stop that ends its
/// sentence; or, for an ordinary word outside code, with marks gone from after its core (never
/// an emoticon's or a drive letter's) and, when it starts a sentence, its first letter in lower
/// case.
fn may_write(word: &Word<'_>, to: &str, next: Option<&Word<'_>>) -> bool {
    let from = word.text;
    if from == to || ends_in_stop(from) && stop_ends_sentence(next) && from[..from.len() - 1] == *to
    {
        return true;
    }
    let Parts { lead, core, tail } = parts(from);
    if word.code || !is_ordinary(core) || keeps_marks(core, tail) {
        return false;
    }
    let head = &from[..lead.len() + core.len()];
    let mut lowered = String::with_capacity(head.len());
    push_word(&mut lowered, head, true);
    let Some(rest) = to
        .strip_prefix(head)
        .or_else(|| to.strip_prefix(lowered.as_str()).filter(|_| word.starts))
    else {
        return false;
    };
    let mut kept = rest.chars().peekable();
    for c in tail.chars() {
        if kept.peek() == Some(&c) {
            kept.next();
        } else if !MARKS.contains(&c) {
            return false;
        }
    }
    kept.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::keeps_what_was_said;

    /// What Casual wrote for the review's inputs before it left words with other symbols alone:
    /// the check sees each change.
    #[test]
    fn the_check_sees_a_symbol_lost_from_a_word() {
        for (clean, casual) in [
            (
                "Visit https://r.co/go/:) for the surprise.",
                "visit https://r.co/go/) for the surprise",
            ),
            (
                "Try https://example.org/wiki/Category: for me.",
                "try https://example.org/wiki/Category for me",
            ),
            (
                "Can you just type C: and press enter?",
                "can you just type C and press enter?",
            ),
            (
                "Can you paste foo(x, y); into the console?",
                "can you paste foo(x y) into the console?",
            ),
            (
                "Use the smiley:) when you get home.",
                "use the smiley) when you get home",
            ),
            ("Oops;) I already told her!", "oops) I already told her!"),
            ("Add:wave: after my name.", "add:wave after my name"),
            ("Send:heart: to the group!", "send:heart to the group!"),
            (
                "Please use the token abc.def:ghi; xyz.",
                "please use the token abc.def:ghi xyz",
            ),
            (
                "Report.pdf is different from report.pdf.",
                "report.pdf is different from report.pdf",
            ),
            ("Ask J. R. Miller.", "ask J r miller"),
        ] {
            assert!(
                !keeps_what_was_said(clean, casual),
                "{clean:?} -> {casual:?}"
            );
        }
    }
}
