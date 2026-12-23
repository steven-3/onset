//! Sentences the recognizer joined with commas. Someone who dictates without long pauses gets
//! "the lamp is broken, it came on Friday, could you send a new one": three sentences. Written
//! prose has an end mark there. No word changes, so a wrong end mark costs little, and still one
//! is set only between two sides that can each stand alone.

use crate::fillers::{is_auxiliary, opens_with_a_verb};
use crate::format;
use crate::letter::sign_off_start;

/// Subjects a clause opens with, with and without their verb.
const SUBJECTS: &[&str] = &[
    "he", "he'd", "he'll", "he's", "i", "i'd", "i'll", "i'm", "i've", "it", "it'll", "it's", "she",
    "she'd", "she'll", "she's", "that's", "there's", "they", "they'd", "they'll", "they're",
    "they've", "we", "we'd", "we'll", "we're", "we've", "you", "you'd", "you'll", "you're",
    "you've",
];
const POINTERS: &[&str] = &["that", "there", "these", "this", "those"];
const DETERMINERS: &[&str] = &[
    "a", "an", "her", "his", "my", "our", "some", "the", "their", "these", "this", "those", "your",
];
/// A part that opens with one of these waits for the main clause after its comma.
const WAITS: &[&str] = &[
    "about", "after", "although", "as", "at", "because", "before", "besides", "by", "during",
    "even", "for", "from", "given", "how", "if", "in", "instead", "of", "on", "once", "over",
    "since", "though", "through", "to", "under", "unless", "until", "what", "whatever", "when",
    "whenever", "where", "wherever", "whether", "which", "while", "who", "why", "with", "without",
];
/// Words no clause ends on.
const NOT_LAST: &[&str] = &[
    "a", "an", "from", "going", "gonna", "gotta", "he", "hello", "hey", "hi", "i", "into", "its",
    "like", "my", "of", "our", "she", "the", "their", "they", "to", "wanna", "we", "with", "your",
];
const JOINS: &[&str] = &["and", "but", "or", "so"];
/// Verbs whose object may be the clause after the comma: "I think, we should".
const TAKES_A_CLAUSE: &[&str] = &[
    "ask", "asked", "believe", "guess", "hope", "know", "mean", "means", "said", "say", "saying",
    "says", "see", "sure", "tell", "that", "think", "thought", "told", "wrote",
];
const PAST: &[&str] = &[
    "broke", "came", "fell", "forgot", "found", "gave", "got", "left", "made", "paid", "ran",
    "said", "sent", "told", "took", "went", "wrote",
];
/// Openings of a new sentence that are no subject with its verb.
const OPENINGS: &[&str] = &[
    "also",
    "another thing",
    "as for",
    "feel free",
    "let me know",
    "let us know",
    "looking forward",
    "on a different note",
    "on another note",
    "one more thing",
    "one other thing",
    "one thing",
    "regarding",
    "thank you for",
    "thanks for",
];

/// As [`format::asks`], but "do it like that one" is an order.
fn asks(sentence: &str) -> bool {
    let mut words = sentence.split_whitespace();
    let order = words
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("do"))
        && words.next().is_some_and(|word| {
            ["it", "that", "the", "these", "this", "those"].contains(&word.to_lowercase().as_str())
        });
    !order && format::asks(sentence)
}

struct Word<'a> {
    start: usize,
    raw: &'a str,
    lower: String,
}

impl Word<'_> {
    fn ends_with_comma(&self) -> bool {
        self.raw.ends_with(',')
    }
}

fn split(sentence: &str) -> Vec<Word<'_>> {
    let mut from = 0;
    let mut out = Vec::new();
    for chunk in sentence.split_inclusive(char::is_whitespace) {
        let raw = chunk.trim_end();
        if !raw.is_empty() {
            out.push(Word {
                start: from,
                raw,
                lower: raw
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .replace('’', "'")
                    .to_lowercase(),
            });
        }
        from += chunk.len();
    }
    out
}

/// Where the commas of `sentence` stand that could be full stops.
pub(crate) fn breaks(sentence: &str) -> Vec<usize> {
    let words = split(sentence);
    let mut out = Vec::new();
    let mut from = 0;
    // The sentence opened with "if it rains," and its main clause is still to come.
    let mut waiting = false;
    let mut quoted = false;
    for at in 0..words.len() {
        quoted ^= words[at].raw.matches(['"', '“', '”', '`']).count() % 2 == 1;
        if !words[at].ends_with_comma() {
            continue;
        }
        let part = &words[from..=at];
        from = at + 1;
        let joined = JOINS.contains(&part[0].lower.as_str());
        let opens_with = part[usize::from(joined && part.len() > 1)].lower.as_str();
        // "What I want is when you open it, it should ring", "and if it rains, we stay".
        let within = part.windows(2).any(|pair| {
            matches!(pair[0].lower.as_str(), "and" | "but" | "is" | "so" | "that")
                && matches!(pair[1].lower.as_str(), "if" | "once" | "when" | "while")
        });
        if within || WAITS.contains(&opens_with) || (opens_with == "the" && is_more(part)) {
            waiting = true;
            continue;
        }
        let whole = stands_alone(part);
        if waiting {
            waiting = !whole || joined;
        }
        if !quoted && whole && !waiting && opens_a_sentence(&words[at + 1..]) {
            out.push(words[at].start + words[at].raw.len() - 1);
        }
    }
    out
}

fn is_more(part: &[Word<'_>]) -> bool {
    part.get(1).is_some_and(|word| {
        matches!(
            word.lower.as_str(),
            "better" | "earlier" | "faster" | "less" | "longer" | "more" | "sooner"
        )
    })
}

/// `part` has a verb of its own, and does not end on one that waits for the next clause.
fn stands_alone(part: &[Word<'_>]) -> bool {
    let last = &part[part.len() - 1].lower;
    // "I want to", "the lid should be", "it's sort of": the speaker broke off.
    let broken_off = is_auxiliary(last) || NOT_LAST.contains(&last.as_str());
    if part.len() < 3 || broken_off || TAKES_A_CLAUSE.contains(&last.as_str()) {
        return false;
    }
    let word = |k: usize| part.get(k).map_or("", |word| word.lower.as_str());
    let first = usize::from(matches!(word(0), "and" | "but" | "so" | "also" | "then"));
    // "Sorry for the late reply" and "quick update on the move".
    let short_form = matches!(
        (word(first), word(first + 1)),
        ("sorry" | "thanks", "for" | "about")
            | ("thank", "you")
            | ("quick", "update" | "question" | "note")
    ) && part.len() > 3;
    short_form
        || opens_with_a_verb(word(first), Some(word(first + 1)))
        || matches!(word(first), "please" | "let" | "let's" | "feel")
        || part[first..].iter().enumerate().any(|(k, word)| {
            let lower = word.lower.as_str();
            is_auxiliary(lower)
                || lower.ends_with("n't")
                || (SUBJECTS.contains(&lower) && first + k + 1 < part.len())
                || (k > 0 && (PAST.contains(&lower) || (lower.len() > 4 && lower.ends_with("ed"))))
        })
}

/// A sentence of its own may open at the first of `rest`: at least three words, with a subject
/// and its verb, an order, or a question.
fn opens_a_sentence(rest: &[Word<'_>]) -> bool {
    let len = rest
        .iter()
        .position(Word::ends_with_comma)
        .map_or(rest.len(), |at| at + 1);
    let word = |k: usize| rest.get(k).map_or("", |word| word.lower.as_str());
    let starts = |phrase: &&str| {
        phrase
            .split(' ')
            .enumerate()
            .all(|(k, part)| word(k) == part)
    };
    if OPENINGS.iter().any(starts) {
        return rest.len() > 3;
    }
    if len < 3 {
        return false;
    }
    if word(0) == "please" {
        return len > 3
            && ![DETERMINERS, WAITS, JOINS, &["not"]]
                .concat()
                .contains(&word(1));
    }
    let part = &rest[..len];
    if SUBJECTS.contains(&word(0)) {
        return true;
    }
    if POINTERS.contains(&word(0)) && is_auxiliary(word(1)) {
        return true;
    }
    // "The gray one is too dark", not "the one that is broken" or "the one you are using".
    if DETERMINERS.contains(&word(0)) {
        return part[1..]
            .iter()
            .take(5)
            .take_while(|word| {
                !SUBJECTS.contains(&word.lower.as_str())
                    && !matches!(
                        word.lower.as_str(),
                        "that" | "where" | "which" | "who" | "whose"
                    )
            })
            .skip(1)
            .any(|word| is_auxiliary(&word.lower));
    }
    !word(0).ends_with("n't")
        && asks(
            &part
                .iter()
                .map(|word| word.raw)
                .collect::<Vec<_>>()
                .join(" "),
        )
}

/// `text` with an end mark at each such comma, or `None` without any.
pub(crate) fn end_run_ons(text: &str) -> Option<String> {
    // The commas of "best, Robin" are not sentence ends.
    let (text, signed) = text.split_at(sign_off_start(text));
    let mut out = String::with_capacity(text.len() + signed.len());
    let mut changed = false;
    for sentence in crate::accept::split_sentences(text) {
        out.push_str(sentence.marker);
        let at = if sentence.marker.is_empty() {
            breaks(sentence.text)
        } else {
            Vec::new()
        };
        let mut from = 0;
        for &comma in &at {
            let part = sentence.text[from..comma].trim_start();
            out.push_str(&capitalized_after(part, from));
            out.push_str(if asks(part) { "? " } else { ". " });
            from = comma + 1;
        }
        let rest = sentence.text[from..].trim_start();
        if at.is_empty() {
            out.push_str(rest);
        } else {
            changed = true;
            let body = rest.trim_end_matches('.');
            out.push_str(&capitalized_after(body, from));
            out.push_str(if body.len() < rest.len() && asks(body) {
                "?"
            } else {
                &rest[body.len()..]
            });
        }
        out.push_str(sentence.gap);
    }
    out.push_str(signed);
    changed.then_some(out)
}

fn capitalized_after(part: &str, from: usize) -> String {
    if from == 0 {
        part.to_owned()
    } else {
        crate::accept::capitalized(part)
    }
}

#[cfg(test)]
mod tests {
    use super::end_run_ons;

    #[test]
    fn sentences_joined_with_commas_get_their_end_marks() {
        for (said, written) in [
            (
                "The lamp is broken, it came on Friday, could you send a new one.",
                "The lamp is broken. It came on Friday. Could you send a new one?",
            ),
            (
                "We moved the shelves, feel free to look at them, let me know what you think.",
                "We moved the shelves. Feel free to look at them. Let me know what you think.",
            ),
            (
                "Sorry for the late reply, I was at the lake, the red boat is fine, the blue one is leaking.",
                "Sorry for the late reply. I was at the lake. The red boat is fine. The blue one is leaking.",
            ),
            (
                "The plumber came by, he said the pipe is old, would Tuesday morning work for you.",
                "The plumber came by. He said the pipe is old. Would Tuesday morning work for you?",
            ),
            (
                "If it rains, we can go inside, the hall is open.",
                "If it rains, we can go inside. The hall is open.",
            ),
        ] {
            assert_eq!(end_run_ons(said).as_deref(), Some(written));
        }
    }

    #[test]
    fn a_comma_inside_a_sentence_stays() {
        for said in [
            "If it's already open, you can come in.",
            "As soon as we know, I'll tell you.",
            "In the letter you sent, we found a mistake.",
            "You're coming on Friday, aren't you?",
            "I think, we should wait.",
            "When I looked at it, and I did look, it was fine.",
            "The more you wait, the more it is going to cost.",
            "He took the car, the one that is red.",
            "Dana, you can come in.",
            "We need eggs, milk, and the bread is gone.",
            "He said, \"The door is open, you can come in.\"",
            "I bought a lamp, a chair, and a table.",
            "Last week, we moved the shelves.",
            "What I want is when you open it, it should ring.",
            "I wanted to, I just couldn't.",
            "The lid should be, it is closing too fast.",
            "I'd like a chair, please, not a table.",
        ] {
            assert_eq!(end_run_ons(said), None, "{said}");
        }
    }
}
