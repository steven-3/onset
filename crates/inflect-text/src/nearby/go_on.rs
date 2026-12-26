//! A dictation into the middle of a sentence is a part of that sentence: no capital at its start,
//! no full stop where the text goes on behind it, and a space on both sides.

use crate::casual::is_abbreviation;
use crate::learn::{is_calendar_word, is_function_word, is_ordinary, plain_letters};
use inflect_core::needs_space_before;
use std::borrow::Cow;

/// `text` as it goes between `before`, the text up to the cursor, and `after`, the text behind it.
pub fn go_on<'a>(text: &'a str, before: &str, after: &str) -> Cow<'a, str> {
    let line = before
        .rsplit(['\n', '\r', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap_or_default();
    let after = after
        .split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .next()
        .unwrap_or_default();
    let mut out = Cow::Borrowed(text);
    // More than one sentence stays as it is, apart from its edges.
    if in_a_sentence(line)
        && let Some(start) = in_lower_case(text)
    {
        out = Cow::Owned(start);
    }
    let next = after.chars().find(|c| !c.is_whitespace());
    let goes_on = next.is_some_and(|c| c.is_lowercase() || ",;.!?)".contains(c));
    // "Etc." keeps its own full stop, unless one stands there already.
    let of_the_word = next != Some('.')
        && out
            .split_whitespace()
            .next_back()
            .and_then(|word| word.strip_suffix('.'))
            .is_some_and(is_abbreviation);
    if goes_on && out.ends_with('.') && !out.ends_with("..") && !of_the_word {
        out.to_mut().pop();
    }
    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
        let mut buffer = [0; 4];
        let first = after.chars().next();
        if let Some(first) = first.filter(|c| c.is_alphanumeric())
            && needs_space_before(out.chars().next_back(), first.encode_utf8(&mut buffer))
        {
            out.to_mut().push(' ');
        }
    }
    out
}

/// Whether the sentence that `line` ends in is not over: it ends in a word or in a mark after
/// which it goes on.
fn in_a_sentence(line: &str) -> bool {
    let line = line.trim_end();
    let Some(last) = line.chars().next_back() else {
        return false;
    };
    // One word on its own is a name, a label or a greeting, and a bullet is no text.
    let words = line
        .split_whitespace()
        .filter(|w| w.contains(char::is_alphabetic))
        .count();
    (words >= 2 && (last.is_alphanumeric() || matches!(last, '\'' | '’')))
        || (words >= 1 && matches!(last, ',' | ';' | '(' | '–' | '—'))
}

/// `text` with its first word in lower case, or `None` when that word keeps its capital.
fn in_lower_case(text: &str) -> Option<String> {
    let first = text.chars().next().filter(|c| c.is_uppercase())?;
    let word = text.split_whitespace().next()?;
    let word = word.trim_end_matches(|c: char| !c.is_alphanumeric());
    if word.chars().skip(1).any(char::is_uppercase) {
        return None;
    }
    let plain = plain_letters(word.split(['\'', '’']).next()?);
    let common = is_ordinary(&plain) || is_function_word(&plain);
    if plain == "i" || !common || is_calendar_word(&plain) {
        return None;
    }
    // "Will Smith": a name goes on with a capital.
    let second = text.split_whitespace().nth(1).unwrap_or_default();
    if second.starts_with(char::is_uppercase)
        && second != "I"
        && !second.starts_with("I'")
        && (plain == "will" || !is_function_word(&plain))
    {
        return None;
    }
    Some(first.to_lowercase().chain(text.chars().skip(1)).collect())
}

#[cfg(test)]
mod tests {
    use super::go_on;

    #[test]
    fn a_sentence_that_is_under_way_goes_on() {
        for (before, text, after, right) in [
            (
                "I think we should ",
                "Move it to Friday.",
                "",
                "move it to Friday.",
            ),
            (
                "I think we should",
                "Move it to Friday.",
                "",
                "move it to Friday.",
            ),
            ("The keys, ", "And the lamp.", "", "and the lamp."),
            ("Please bring ", "The keys.", " and the lamp", "the keys"),
            ("Please bring ", "The keys.", "and the lamp", "the keys "),
            ("Please bring ", "The keys.", ".", "the keys"),
        ] {
            assert_eq!(go_on(text, before, after), right, "{before:?} {after:?}");
        }
    }

    #[test]
    fn a_new_sentence_stays_one() {
        for (before, text, after) in [
            ("", "Move it to Friday.", ""),
            ("That is all. ", "Move it to Friday.", ""),
            ("That is all.\n", "Move it to Friday.", ""),
            ("One line without an end\n", "Move it to Friday.", ""),
            ("~/work/fish % ", "Move it to Friday.", ""),
            ("- ", "Move it to Friday.", ""),
            ("Note: ", "Move it to Friday.", ""),
            ("Kaitlyn ", "Move it to Friday.", ""),
            ("I heard that ", "I was wrong.", ""),
            ("I heard that ", "Kaitlyn was wrong.", ""),
            ("I heard that ", "Will Smith was there.", ""),
            ("I heard that ", "GitHub is down.", ""),
            ("That is all. ", "Move it to Friday.", "\nand the next line"),
            ("That is all. ", "Move it to Friday.", " Then we go."),
            ("I wonder ", "How...", ""),
        ] {
            let kept = go_on(text, before, after);
            let expected = if text == "How..." { "how..." } else { text };
            assert_eq!(kept, expected, "{before:?} {after:?}");
        }
    }
}
