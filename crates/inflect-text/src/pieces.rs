//! Splits a text into the pieces a language model edits one at a time. A small model does well
//! on a few sentences; a long text it copies back or squeezes.

use crate::accept::split_sentences;

/// A piece ends at the first sentence end past this many words.
const ENOUGH: usize = 15;
/// A sentence that would take a piece past this many words starts the next one.
const MOST: usize = 40;

/// One piece of a text and the spaces or line breaks after it. The pieces of a text, put back
/// together, are the text. Where a piece ends depends only on what is before it and on the
/// sentence after it, so the first pieces stay the same while the text grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece<'a> {
    pub text: &'a str,
    pub gap: &'a str,
}

pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut ends = Vec::new();
    let (mut from, mut end, mut words) = (0, 0, 0);
    for sentence in split_sentences(text) {
        let count = sentence.text.split_whitespace().count();
        if words > 0 && (words >= ENOUGH || words + count > MOST) {
            ends.push(end);
            (from, words) = (end, 0);
        }
        let start = end;
        end += sentence.marker.len() + sentence.text.len() + sentence.gap.len();
        words += count;
        // Speech without a full stop goes on for a hundred words.
        while words > MOST {
            let last = from.max(start);
            let Some(pause) = pause_after(&text[last..end]) else {
                break;
            };
            from = last + pause;
            ends.push(from);
            words = text[from..end].split_whitespace().count();
        }
    }
    // Not `end`: a list marker alone at the end of a text is no sentence.
    ends.push(text.len());

    let mut out: Vec<Piece<'_>> = Vec::new();
    let mut from = text.len() - text.trim_start().len();
    for end in ends {
        let rest = &text[from.min(end)..end];
        let body = rest.trim_end();
        // The spaces after a piece reach to the next word.
        let next = text.len() - text[end..].trim_start().len();
        if !body.is_empty() {
            out.push(Piece {
                text: body,
                gap: &text[from + body.len()..next],
            });
        }
        from = next;
    }
    out
}

/// Where to split a long sentence: after the last comma among its words from `ENOUGH` to `MOST`.
fn pause_after(sentence: &str) -> Option<usize> {
    let mut at = 0;
    let mut found = None;
    for (count, word) in sentence.split_inclusive(' ').enumerate().take(MOST) {
        at += word.len();
        if count + 1 >= ENOUGH && word.trim_end().ends_with(',') {
            found = Some(at);
        }
    }
    found.filter(|&at| at < sentence.len())
}

/// `edit`, what became of `piece`, so that the piece after it reads on: a piece that ended a
/// sentence still does, and one cut inside a sentence does not start or end one now.
pub fn fit_between(piece: &str, edit: &str) -> String {
    const MARKS: &[char] = &['.', '?', '!', '…', ':', ';', '"', '”', ')'];
    let edit = edit.trim();
    let Some(last) = piece.chars().last() else {
        return edit.to_owned();
    };
    let mut out = if last == ',' {
        format!("{},", edit.trim_end_matches(['.', ',']))
    } else {
        edit.to_owned()
    };
    if MARKS.contains(&last) && !out.ends_with(MARKS) {
        // A question that lost its mark and was still accepted is an instruction now.
        out.push(if last == '?' { '.' } else { last });
    }
    let first = |text: &str| text.split_whitespace().next().map(str::to_lowercase);
    if piece.starts_with(char::is_lowercase) && first(piece) == first(&out) {
        let word = piece.split_whitespace().next().unwrap_or_default();
        let end = out.find(char::is_whitespace).unwrap_or(out.len());
        out.replace_range(..end, word);
    }
    out
}
