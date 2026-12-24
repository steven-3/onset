//! Words the speaker gives someone to say ("you can just say, Hey, I moved the box") in
//! quotation marks. The recognizer shows them: a capital in the middle of a sentence, on a word
//! that is no name, after a verb of saying.

use crate::accept::split_sentences;
use crate::common_words::is_common_english_word;
use crate::letter::sign_off_start;
use crate::run_ons::breaks;

/// "say" and its like. Only what the listener is to say goes on past its sentence.
const SAY: &[&str] = &["say", "reply", "write", "answer"];
const SAID: &[&str] = &[
    "said", "says", "saying", "asked", "asks", "replied", "wrote", "answered",
];
const TOLD: &[&str] = &["tell", "told", "ask", "asked"];
const THEM: &[&str] = &["him", "her", "them", "me", "us"];
/// Words that open what someone says to someone, and name nobody.
const SPOKEN_FIRST: &[&str] = &[
    "hello", "hey", "hi", "no", "okay", "please", "sorry", "thanks", "yes",
];
/// Ordinary words that recognizers write with a capital anywhere.
const ALWAYS_CAPITAL: &[&str] = &[
    "i",
    "i'd",
    "i'll",
    "i'm",
    "i've",
    "friday",
    "monday",
    "saturday",
    "sunday",
    "thursday",
    "tuesday",
    "wednesday",
    "april",
    "august",
    "december",
    "february",
    "january",
    "july",
    "june",
    "march",
    "may",
    "november",
    "october",
    "september",
];

fn lower(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .replace('’', "'")
        .to_lowercase()
}

/// `text` with quotation marks around the words someone is to say, or `None` without any.
pub(crate) fn quote_said_words(text: &str) -> Option<String> {
    if text.contains(['"', '“', '”']) {
        return None;
    }
    // The name under a mail is not part of what someone is to say.
    let (text, signed) = text.split_at(sign_off_start(text));
    let sentences = split_sentences(text);
    let mut out = String::with_capacity(text.len() + 8);
    let mut changed = false;
    let mut at = 0;
    while at < sentences.len() {
        let sentence = &sentences[at];
        out.push_str(sentence.marker);
        match quoted(sentence.text) {
            Some((quoted, goes_on)) => {
                changed = true;
                out.push_str(&quoted);
                // "Hey, I moved the box. Can you check it?"
                let next = sentences.get(at + 1).filter(|next| {
                    goes_on
                        && !sentence.gap.contains('\n')
                        && next.text.ends_with('?')
                        && asks_for_something(next.text)
                });
                if let Some(next) = next {
                    out.pop();
                    out.push_str(sentence.gap);
                    out.push_str(next.text);
                    out.push('"');
                    out.push_str(next.gap);
                    at += 2;
                    continue;
                }
            }
            None => out.push_str(sentence.text),
        }
        out.push_str(sentence.gap);
        at += 1;
    }
    out.push_str(signed);
    changed.then_some(out)
}

/// "Can you check it": what someone is told to say to someone may go on so.
fn asks_for_something(sentence: &str) -> bool {
    let mut words = sentence.split_whitespace().map(lower);
    let first = words.next().unwrap_or_default();
    let second = words.next().unwrap_or_default();
    matches!(first.as_str(), "can" | "could" | "would" | "will") && second == "you"
}

/// `sentence` with its quotations in marks, and whether the last one ends it and may go on in
/// the next.
fn quoted(sentence: &str) -> Option<(String, bool)> {
    let words: Vec<(usize, &str)> = sentence
        .split_inclusive(' ')
        .scan(0, |from, chunk| {
            let at = *from;
            *from += chunk.len();
            Some((at, chunk.trim_end()))
        })
        .collect();
    let mut out = String::with_capacity(sentence.len() + 4);
    let mut copied = 0;
    let mut goes_on = false;
    let mut at = 1;
    while at < words.len() {
        let Some(greets) = opens(&words, at) else {
            at += 1;
            continue;
        };
        // "Say, Please ship it, or say, Please wait": the first ends before the second.
        let next = (at + 2..words.len()).find(|&k| {
            matches!(lower(words[k].1).as_str(), "and" | "or")
                && words[k - 1].1.ends_with(',')
                && (k + 1..words.len().min(k + 4)).any(|j| opens(&words, j).is_some())
        });
        // Sentences the recognizer joined with commas: what is said ends with its own.
        let own = breaks(sentence)
            .into_iter()
            .filter(|&comma| comma > words[at].0)
            .find(|&comma| !greets || !asks_for_something(&sentence[comma + 1..]));
        let end = next
            .map(|k| words[k - 1].0 + words[k - 1].1.len())
            .into_iter()
            .chain(own.map(|comma| comma + 1))
            .min()
            .unwrap_or(sentence.len());
        out.push_str(&sentence[copied..words[at].0]);
        if !words[at - 1].1.ends_with(',') {
            out.truncate(out.trim_end().len());
            out.push_str(", ");
        }
        out.push('"');
        out.push_str(&crate::accept::capitalized(&sentence[words[at].0..end]));
        out.push('"');
        copied = end;
        goes_on = end == sentence.len() && greets && SAY.contains(&lower(words[at - 1].1).as_str());
        at = words.partition_point(|word| word.0 < end).max(at + 1);
    }
    out.push_str(&sentence[copied..]);
    (copied > 0).then_some((out, goes_on))
}

/// Whether words that are said open at `at`, and whether they open with a greeting.
fn opens(words: &[(usize, &str)], at: usize) -> Option<bool> {
    let raw = words[at].1;
    let before = words[at - 1].1;
    let word = lower(raw);
    let pause = before.ends_with(',');
    let verb = lower(before);
    let two_before = at.checked_sub(2).map(|k| lower(words[k].1));
    let says = SAY.contains(&verb.as_str())
        || SAID.contains(&verb.as_str())
        || (THEM.contains(&verb.as_str())
            && two_before
                .as_deref()
                .is_some_and(|verb| TOLD.contains(&verb)));
    // "I must say, this is good", "that is to say".
    let aside = two_before
        .as_deref()
        .is_some_and(|word| matches!(word, "must" | "to" | "let's" | "gotta" | "i'd"));
    if !says || at + 1 >= words.len() || (aside && !SPOKEN_FIRST.contains(&word.as_str())) {
        return None;
    }
    let capital = raw.starts_with(char::is_uppercase);
    let spoken = SPOKEN_FIRST.contains(&word.as_str());
    let ordinary = is_common_english_word(&word) && !ALWAYS_CAPITAL.contains(&word.as_str());
    let shown = (capital && (spoken || (pause && ordinary)))
        || (pause && spoken && raw.ends_with(',') && !matches!(word.as_str(), "no" | "yes"));
    // "You can say, like, hey, I moved it" less its "like".
    let greets = matches!(word.as_str(), "hey" | "hi" | "hello");
    // "Say hello, say hello to Rosa" and "say hello, and then sit down" are done with the hello.
    let next = words
        .get(at + 1)
        .map_or_else(String::new, |word| lower(word.1));
    let done = matches!(next.as_str(), "say" | "and" | "then" | "but" | "or" | "so");
    let shown = shown
        || (greets
            && verb == "say"
            && raw.ends_with(',')
            && !aside
            && !done
            && at + 3 < words.len());
    shown.then_some(greets)
}

#[cfg(test)]
mod tests {
    use super::quote_said_words;

    #[test]
    fn words_for_someone_to_say_get_quotation_marks() {
        for (said, written) in [
            (
                "Just say, Hey, the gate is stuck. Can you open it from inside? They know me.",
                "Just say, \"Hey, the gate is stuck. Can you open it from inside?\" They know me.",
            ),
            (
                "Just say, hey, we are closed.",
                "Just say, \"Hey, we are closed.\"",
            ),
            (
                "He said, Please wait outside.",
                "He said, \"Please wait outside.\"",
            ),
            (
                "Tell them, We are closed on Monday.",
                "Tell them, \"We are closed on Monday.\"",
            ),
            (
                "Reply and say, Please ship now, or say, Please wait.",
                "Reply and say, \"Please ship now,\" or say, \"Please wait.\"",
            ),
        ] {
            assert_eq!(quote_said_words(said).as_deref(), Some(written));
        }
    }

    #[test]
    fn a_capital_that_is_a_name_or_an_aside_opens_no_quotation() {
        for said in [
            "She said, I can come at ten.",
            "I must say, The garden looks good.",
            "They say Friday works.",
            "He said, Marcus is late.",
            "He told me the van is full. Can you help?",
            "As I said, the van is full.",
            "He said, \"Please wait.\"",
            "Tell her Hanna called.",
            "Say hello, say hello to Rosa.",
            "Say hi, and then sit down with us.",
        ] {
            assert_eq!(quote_said_words(said), None, "{said}");
        }
    }
}
