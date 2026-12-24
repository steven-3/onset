//! The lines of a prompt as the rules write them: one for each sentence of the dictation, without
//! the talk that leads into it, an ask stated as an instruction, steps in their order, and a
//! correction in place of what it corrects.

use super::ask::item_text;
use super::words::{Word, is_a_finite_verb, is_order, key, number_word, words_of};
use crate::accept::{
    asks_for_an_action, capitalized, lower_words, split_sentences, without_opener, word_spans,
};

/// One line of a prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Line {
    pub text: String,
    /// The same with the "but" that joined it to the sentence before, for a request of one line.
    pub joined: String,
    /// A step or a list item, which keeps its number and its words.
    pub step: bool,
    /// Names what the lines after it are about and says nothing else ("The calendar.").
    pub topic: bool,
    /// Said with a "then" before it: it comes after the line before it.
    follows: bool,
    /// Said beside the rest: "Also, ...", "One more thing, ...".
    pub aside: bool,
}

impl Line {
    fn new(text: String) -> Self {
        Self {
            joined: text.clone(),
            text,
            step: false,
            topic: false,
            follows: false,
            aside: false,
        }
    }

    pub fn words(&self) -> usize {
        self.text.split_whitespace().count()
    }
}

/// A sentence longer than this is split where a new part of the request starts.
const LONG: usize = 28;

pub(super) fn lines(text: &str) -> Vec<Line> {
    // The number or the dash of a list item, and its words.
    let mut said: Vec<(&str, String)> = Vec::new();
    let mut open = false;
    for sentence in split_sentences(text) {
        let listed = !sentence.marker.is_empty();
        let goes_on = open
            || said.last().is_some_and(|(item, before)| {
                (!item.is_empty() && !listed && !before.ends_with('\n'))
                    || ends_in_an_abbreviation(before)
            });
        match said.last_mut() {
            Some((_, before)) if goes_on && !listed => {
                before.push(' ');
                before.push_str(sentence.text);
            }
            _ => said.push((sentence.marker.trim(), sentence.text.to_owned())),
        }
        open = said
            .last()
            .is_some_and(|(_, text)| text.matches('"').count() % 2 == 1);
        if sentence.gap.contains('\n')
            && let Some((marker, item)) = said.last_mut()
            && !marker.is_empty()
        {
            item.push('\n');
        }
    }

    let mut out: Vec<Line> = Vec::new();
    for (marker, sentence) in said {
        let sentence = sentence.trim_end();
        if !marker.is_empty() {
            out.push(Line {
                step: marker.starts_with(|c: char| c.is_ascii_digit()),
                ..Line::new(finished(without_lead_in(sentence, false).1))
            });
            continue;
        }
        if let Some(line) = out.last_mut().filter(|line| !line.step)
            && let Some(corrected) = corrected(&line.text, sentence)
        {
            *line = Line {
                follows: line.follows,
                aside: line.aside,
                ..Line::new(corrected)
            };
            continue;
        }
        // "I need two things. Make it blue, and send me the file."
        let counted = out
            .last()
            .is_some_and(|line| line.topic && counted(&line.text).is_some());
        for part in split_long(sentence, if counted { 0 } else { LONG }) {
            let Some(line) = line(part, out.is_empty()) else {
                continue;
            };
            // "Save them all. Because I lost one last week."
            if gives_a_reason(&line.text)
                && let Some(before) = out
                    .last_mut()
                    .filter(|before| !before.step && !before.topic)
            {
                *before = Line::new(format!("{} {}", before.text, line.text));
                continue;
            }
            // "I'd call this done. Almost.", "And then nothing. No error, nothing."
            if line.words() <= 3
                && !line.topic
                && !super::words::wishes(&line.text)
                && !line.text.starts_with("There")
                && line.text.ends_with('.')
                && let Some(before) = out
                    .last_mut()
                    .filter(|before| !before.step && !before.topic)
            {
                *before = Line::new(format!("{} {}", before.text, line.text));
                continue;
            }
            // "The login. When the password is wrong ...": the topic leads into what is said.
            if out.len() > 1
                && let Some(topic) = out.last_mut().filter(|line| line.topic)
            {
                let name = topic.text.trim_end_matches(['.', ':']).to_owned();
                *topic = Line::new(format!("{name}: {}", decapitalized(&line.text)));
                continue;
            }
            out.push(line);
        }
    }
    number_steps(out)
}

/// "Because it is gone." belongs to the line before it. "Because it is gone, build a new one."
/// says something itself.
fn gives_a_reason(text: &str) -> bool {
    lower_words(text)
        .first()
        .is_some_and(|word| matches!(word.as_str(), "because" | "cause"))
        && !super::check::asks(text)
}

/// A dictation that is a list by the speaker's own words ("one, fix the header, two, ship it"),
/// with little around it, keeps that layout. Its items lose their talk.
pub(super) fn spoken_list(text: &str) -> Option<String> {
    let (mut items, mut around) = (0, 0);
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let item = item_text(line);
        if item.len() == line.trim().len() {
            around += line.split_whitespace().count();
            out.push_str(line);
            continue;
        }
        items += 1;
        let from = line.find(item)?;
        let said = finished(item);
        out.push_str(&line[..from]);
        out.push_str(if item.ends_with(['.', '!', '?', ':']) {
            &said
        } else {
            said.trim_end_matches('.')
        });
        out.push_str(&line[from + item.len()..]);
    }
    (items > 1 && around <= super::ONE_LINE).then_some(out)
}

fn ends_in_an_abbreviation(text: &str) -> bool {
    let last = text.split_whitespace().next_back().unwrap_or_default();
    ["e.g.", "i.e.", "vs.", "etc.", "approx."]
        .iter()
        .any(|short| last.eq_ignore_ascii_case(short))
}

/// One sentence as a line, or `None` when it says nothing.
fn line(sentence: &str, first: bool) -> Option<Line> {
    let (joined, text) = without_lead_in(sentence, first);
    let count = (first || sentence.trim_end().ends_with(':'))
        && (announces_a_count(text) || announces_with_words(text));
    if text.is_empty() || (says_nothing(text) && !count && !(first && is_an_answer(text))) {
        return None;
    }
    let about = if first { subject(text) } else { None };
    let named = count.then(|| count_named(text));
    let topic = count || about.is_some() || is_topic(text, first);
    let text = about.or(named).unwrap_or_else(|| text.to_owned());
    let text = text.as_str();
    let spoken = lower_words(sentence);
    let after_that = spoken
        .windows(2)
        .take(3)
        .any(|two| two == ["after", "that"]);
    let then = |word: &String| matches!(word.as_str(), "then" | "finally" | "afterwards" | "next");
    Some(Line {
        text: finished(text),
        joined: finished(if topic { text } else { joined }),
        step: false,
        topic,
        follows: after_that || spoken.iter().take(2).any(then),
        aside: spoken.iter().take(2).any(|word| word == "also")
            || spoken
                .windows(2)
                .take(3)
                .any(|two| two == ["more", "thing"] || two == ["other", "thing"]),
    })
}

/// The words of a line as people type them.
fn finished(text: &str) -> String {
    let text = without_the_corrected(&without_repeat(text));
    let text = without_talk(&without_restart(&text));
    let text = without_a_tag(&text);
    let text = without_looking_at(as_an_instruction(&text).trim());
    ended(&capitalized(text.trim()))
}

/// What a sentence starts with while the speaker goes from one thing to the next. Longest first.
const LEAD_INS: &[&str] = &[
    "and the other thing is that",
    "and the other thing is",
    "and another thing is that",
    "and another thing is",
    "and the first thing is",
    "and the second thing is",
    "and the third thing is",
    "and the last thing is",
    "the other thing is that",
    "the other thing is",
    "another thing is that",
    "another thing is",
    "the first thing is",
    "the second thing is",
    "the third thing is",
    "the last thing is",
    "one more thing",
    "one thing though",
    "just one thing",
    "one thing is",
    "secondly",
    "second",
    "third",
    "fourth",
    "lastly",
    "first of all",
    "by the way",
    "you know what",
    "let me see",
    "let's see",
    "what else",
    "let me think",
    "and then",
    "and yeah",
    "but yeah",
    "so yeah",
    "oh and",
    "i mean",
    "and",
    "but",
    "so",
    "oh",
    "okay",
    "ok",
    "well",
    "yeah",
    "yes",
    "yep",
    "hey",
    "hmm",
    "alright",
    "anyway",
    "also",
    "actually",
    "right",
    "now",
    "like",
];

/// Lead-ins that are more than talk unless a comma sets them off ("now it works", "right now").
const NEEDS_A_COMMA: &[&str] = &[
    "right",
    "now",
    "like",
    "well",
    "yeah",
    "yes",
    "yep",
    "hey",
    "i mean",
    "actually",
    "second",
    "third",
    "fourth",
    "what else",
];

/// `sentence` without its lead-in, once with a last "but" or "so" before it and once without.
/// The first "yeah" of a dictation may answer a question.
fn without_lead_in(sentence: &str, first: bool) -> (&str, &str) {
    let (mut rest, mut joined) = (sentence.trim(), sentence.trim());
    let mut moved = false;
    loop {
        let spans = word_spans(rest);
        let words = lower_words(rest);
        if spans.len() != words.len() || spans.first().is_none_or(|&(from, _)| from > 0) {
            return (joined, rest);
        }
        let found = LEAD_INS.iter().find_map(|phrase| {
            let phrase_words: Vec<&str> = phrase.split(' ').collect();
            let count = phrase_words.len();
            let same = words.len() >= count && phrase_words.iter().zip(&words).all(|(a, b)| a == b);
            let end = spans.get(count - 1)?.1;
            let after = &rest[end..];
            let next = words.get(count).map_or("", String::as_str);
            let comma = after.starts_with(',');
            let alone = !after.contains(char::is_alphanumeric);
            // "So far", "so that", "but not", "also mark it", "and/or", "like-minded".
            let ties = match *phrase {
                "so" => {
                    let asks = rest.trim_end().ends_with('?');
                    let says_how = matches!(
                        next,
                        "far"
                            | "good"
                            | "bad"
                            | "close"
                            | "much"
                            | "many"
                            | "long"
                            | "as"
                            | "be"
                            | "that"
                            | "basically"
                    );
                    let asks_you = words.get(count + 1).is_some_and(|word| word == "you");
                    says_how || (!asks && !comma && !asks_you && is_a_finite_verb(next))
                }
                // "Yeah, so the login page" answers nothing.
                "yeah" | "yes" | "yep" => first && !moved && next != "so",
                "well" | "right" => next == "now",
                _ => false,
            };
            let set_off = comma
                || alone
                || (after.starts_with(' ') && !NEEDS_A_COMMA.contains(phrase))
                || (*phrase == "like"
                    && (matches!(next, "when" | "if")
                        || number_word(next).is_some()
                        || next.starts_with(|c: char| c.is_ascii_digit())));
            (same && set_off && !ties).then_some((*phrase, end))
        });
        let Some((phrase, end)) = found else {
            return (joined, rest);
        };
        let before = rest;
        moved = true;
        rest = rest[end..].trim_start_matches([',', ' ', '.', '!', '?', '…', ':', '-']);
        joined = if matches!(phrase, "but" | "so") && !first {
            before
        } else {
            rest
        };
    }
}

/// Sentences that say nothing of the request.
fn says_nothing(text: &str) -> bool {
    const NOTHING: &[&str] = &[
        "that's it",
        "that's all",
        "that's about it",
        "that is it",
        "that is all",
        "thanks",
        "thank you",
        "thank you so much",
        "thanks a lot",
        "thanks so much",
        "that's it thanks",
        "that's it thank you",
        "that's all thanks",
        "what else",
        "yep",
        "yeah",
        "yes",
        "okay",
        "ok",
        "right",
        "sorry",
        "let me think",
        "let me see",
        "you know what",
        "quick question",
        "hello",
        "hey",
        "hi",
        "hi there",
        "hey there",
        "hi claude",
        "hey claude",
        "this is a longer one",
        "this is a long one",
        "this is a quick one",
        "this is a short one",
        "please",
        "one more thing",
        "i don't know",
    ];
    let words = lower_words(text);
    // "What was I going to say?"
    let looks_for_words = words.len() <= 7
        && words.last().is_some_and(|word| word == "say")
        && matches!(
            (words[0].as_str(), words.get(1).map(String::as_str)),
            ("what", Some("else" | "was"))
        );
    NOTHING.contains(&words.join(" ").as_str()) || looks_for_words || announces_a_count(text)
}

/// "Two things.", "I have a few requests.": the lines after it say which.
pub(super) fn announces_a_count(text: &str) -> bool {
    counted(text).is_some_and(|about| about.is_empty())
}

/// "Some issues with the print view.": it also says what the lines after it are about.
pub(super) fn announces_with_words(text: &str) -> bool {
    counted(text).is_some_and(|about| {
        (2..=8).contains(&about.len())
            && !about
                .iter()
                .any(|word| is_a_finite_verb(word) || matches!(word.as_str(), "and" | "but" | "if"))
            && !text.contains(',')
    })
}

/// What follows "two things" or "a few bugs" at the start of `text`.
fn counted(text: &str) -> Option<Vec<String>> {
    const COUNTS: &[&str] = &[
        "a few",
        "a couple of",
        "a couple",
        "some",
        "few",
        "two",
        "three",
        "four",
        "five",
        "2",
        "3",
        "4",
        "5",
    ];
    let said = lower_words(text).join(" ");
    let said = [
        "i have ",
        "i need ",
        "i want ",
        "i've got ",
        "there are ",
        "there's ",
        "here are ",
        "here's ",
        "just ",
    ]
    .iter()
    .find_map(|start| said.strip_prefix(start))
    .unwrap_or(&said);
    COUNTS.iter().find_map(|count| {
        let mut words = said
            .strip_prefix(count)?
            .strip_prefix(' ')?
            .split(' ')
            .skip_while(|word| matches!(*word, "small" | "more" | "other"));
        matches!(
            words.next()?,
            "things"
                | "points"
                | "requests"
                | "bugs"
                | "issues"
                | "problems"
                | "changes"
                | "questions"
                | "notes"
                | "ideas"
        )
        .then(|| words.map(str::to_owned).collect())
    })
}

/// "Two things.", of "I have two things."
fn count_named(text: &str) -> String {
    let at = lower_words(text).len().min(4);
    let words = words_of(text);
    let from = words
        .iter()
        .take(at)
        .position(|word| {
            !matches!(
                word.lower.as_str(),
                "i" | "i've"
                    | "have"
                    | "need"
                    | "want"
                    | "got"
                    | "there"
                    | "there's"
                    | "here"
                    | "here's"
                    | "are"
                    | "just"
            )
        })
        .unwrap_or(0);
    text[words[from].start..].to_owned()
}

/// "This is about the backup.", "I was thinking about the onboarding.": what it is about.
fn subject(text: &str) -> Option<String> {
    let rest = [
        "this is about ",
        "this one is about ",
        "this one's about ",
        "it's about ",
        "i was thinking about ",
        "i've been thinking about ",
        "about ",
        "the thing with ",
    ]
    .iter()
    .find_map(|start| strip_start(text, start))?;
    // "And it's a bit longer", "and this is a quick one".
    let rest = match rest.split_once(" and ") {
        Some((thing, about))
            if lower_words(about).len() <= 6
                && lower_words(about).iter().any(|word| {
                    matches!(
                        word.as_str(),
                        "long" | "longer" | "quick" | "short" | "small" | "complicated"
                    )
                }) =>
        {
            thing
        }
        _ => rest,
    };
    let short = lower_words(rest).len() <= 5 && lower_words(rest).len() >= 2;
    let named = !lower_words(rest).iter().any(|word| is_a_finite_verb(word));
    let starts = ["the ", "my ", "our "]
        .iter()
        .any(|word| strip_start(rest, word).is_some());
    (short && named && starts).then(|| rest.to_owned())
}

/// "Yes." alone at the start may answer what the assistant asked.
fn is_an_answer(text: &str) -> bool {
    matches!(
        lower_words(text).join(" ").as_str(),
        "yep" | "yeah" | "yes" | "okay" | "ok" | "right" | "thanks" | "thank you"
    )
}

/// "The calendar.", "The login page.": up to five words that name a thing. Later in a dictation
/// one word can ("Sorting.").
fn is_topic(text: &str, first: bool) -> bool {
    let words = lower_words(text);
    let starts = |word: &str| matches!(word, "the" | "my" | "our");
    if let [word] = &words[..] {
        return !first && text.ends_with('.') && word.ends_with("ing") && !word.ends_with("thing");
    }
    let plural =
        |word: &String| word.ends_with('s') && !word.ends_with("ss") && !word.ends_with("'s");
    let past = |word: &String| {
        word.ends_with("ed")
            || matches!(
                word.as_str(),
                "went"
                    | "broke"
                    | "came"
                    | "ran"
                    | "got"
                    | "left"
                    | "fell"
                    | "died"
                    | "hung"
                    | "froze"
                    | "lost"
            )
    };
    (2..=5).contains(&words.len())
        && text.ends_with('.')
        && starts(&words[0])
        // "The page flickers", "the menus overlap" and "the deploy went out" say something.
        && (words.len() == 2 || !words[1..].iter().any(|word| plural(word) || past(word)))
        && !words.iter().any(|word| is_a_finite_verb(word) || matches!(word.as_str(), "it" | "i" | "it's"))
        && !words[1..].iter().any(|word| matches!(word.as_str(), "one" | "other" | "same" | "way"))
}

/// "We ship the small one, right?" asks nothing: only the speaker knows. "It is on by default,
/// right?" does.
fn without_a_tag(text: &str) -> String {
    let words = lower_words(text);
    let own = words.first().is_some_and(|word| {
        matches!(
            word.as_str(),
            "i" | "i'm"
                | "i've"
                | "i'd"
                | "we"
                | "we're"
                | "we've"
                | "my"
                | "our"
                | "if"
                | "when"
                | "because"
                | "obviously"
        )
    });
    match text.trim_end().strip_suffix(", right?") {
        Some(says)
            if own && !says.contains('?') && !words.iter().any(|word| word.starts_with("you")) =>
        {
            ended(says)
        }
        _ => text.to_owned(),
    }
}

/// "Which file, which file decides" and "the totals, the totals should be on top". "Try Outlook
/// Outlook is odd" lost its pause with an "um".
fn without_repeat(text: &str) -> String {
    let words = words_of(text);
    for three in words.windows(3) {
        let (one, two) = (&three[0], &three[1]);
        if one.text == two.text
            && one.text.starts_with(char::is_uppercase)
            && is_a_finite_verb(&three[2].lower)
            && text[one.end..two.start].trim().is_empty()
        {
            return format!("{}, {}", &text[..one.end], &text[two.start..]);
        }
    }
    for count in (2..=4).rev().filter(|count| words.len() > count * 2) {
        let (one, two) = (&words[..count], &words[count..2 * count]);
        let same = one.iter().zip(two).all(|(a, b)| a.lower == b.lower);
        if same && text[one[count - 1].end..two[0].start].trim() == "," {
            return text[two[0].start..].to_owned();
        }
    }
    text.to_owned()
}

/// Talk inside a sentence: "it does like three queries", "it keeps like jumping", "they feel, I
/// don't know, heavy", and "the date picker, it opens".
fn without_talk(text: &str) -> String {
    let mut text = text.to_owned();
    for aside in [", yeah,", ", i don't know,", ", you know,"] {
        while let Some(at) = text.replace('’', "'").to_ascii_lowercase().find(aside)
            && text.is_ascii()
        {
            let joins = text[..at].ends_with(" and") || text[..at].ends_with(" but");
            let with = if aside == ", yeah," && !joins {
                ","
            } else {
                ""
            };
            text.replace_range(at..at + aside.len(), with);
        }
    }
    let words = words_of(&text);
    let mut cuts: Vec<(usize, usize, &str)> = Vec::new();
    // "It basically has 40 rows", "they feel kind of heavy".
    for at in 1..words.len().saturating_sub(1) {
        let before = words[at - 1].lower.as_str();
        let count = match (words[at].lower.as_str(), words[at + 1].lower.as_str()) {
            ("basically" | "honestly", _) => 1,
            ("kind" | "sort", "of")
                if matches!(
                    before,
                    "is" | "are"
                        | "was"
                        | "were"
                        | "it's"
                        | "that's"
                        | "they're"
                        | "look"
                        | "looks"
                        | "feel"
                        | "feels"
                        | "seem"
                        | "seems"
                        | "just"
                ) =>
            {
                2
            }
            _ => continue,
        };
        if let Some(next) = words.get(at + count)
            && text[words[at].start..next.start].split_whitespace().count() == count
        {
            let paused = |gap: &str| gap.trim() == ",";
            let set_off = paused(&text[words[at - 1].end..words[at].start])
                && paused(&text[words[at + count - 1].end..next.start]);
            cuts.push(if set_off {
                let with = if is_a_finite_verb(before) { " " } else { ", " };
                (words[at - 1].end, next.start, with)
            } else {
                (words[at].start, next.start, "")
            });
        }
    }
    for at in 1..words.len().saturating_sub(1) {
        let (before, word, after) = (&words[at - 1], &words[at], &words[at + 1]);
        let apart = text[before.end..word.start].trim().is_empty()
            && text[word.end..after.start].trim().is_empty();
        if word.lower != "like" {
            continue;
        }
        let paused = |gap: &str| gap.trim() == ",";
        if paused(&text[before.end..word.start]) && paused(&text[word.end..after.start]) {
            cuts.push((before.end, after.start, " "));
            continue;
        }
        if !apart {
            continue;
        }
        // "The like blue color", "a like small button".
        let points = |word: &str| {
            matches!(
                word,
                "it" | "this"
                    | "that"
                    | "these"
                    | "those"
                    | "the"
                    | "a"
                    | "an"
                    | "my"
                    | "our"
                    | "your"
                    | "me"
                    | "us"
                    | "them"
                    | "him"
                    | "her"
                    | "some"
                    | "all"
                    | "every"
            )
        };
        let of_a_noun = matches!(
            before.lower.as_str(),
            "a" | "an" | "the" | "my" | "our" | "your" | "some" | "any"
        ) && !points(&after.lower);
        // "I can like run the tests", "and like make it blue".
        let of_a_verb = matches!(
            before.lower.as_str(),
            "to" | "can"
                | "could"
                | "just"
                | "then"
                | "and"
                | "gonna"
                | "should"
                | "will"
                | "also"
                | "please"
        ) && is_order(&after.lower)
            && words.get(at + 2).is_some_and(|next| points(&next.lower));
        if of_a_noun || of_a_verb {
            cuts.push((word.start, after.start, ""));
            continue;
        }
        let counts =
            after.lower.chars().all(|c| c.is_ascii_digit()) || number_word(&after.lower).is_some();
        let measures = matches!(
            before.lower.as_str(),
            "does"
                | "is"
                | "it's"
                | "that's"
                | "are"
                | "was"
                | "were"
                | "takes"
                | "took"
                | "get"
                | "gets"
                | "got"
                | "has"
                | "have"
                | "had"
                | "about"
                | "for"
                | "after"
                | "it"
        );
        if counts && measures {
            cuts.push((word.start, word.end, "about"));
        } else if after.lower.ends_with("ing")
            && after.lower.len() > 5
            && matches!(
                before.lower.as_str(),
                "keeps" | "keep" | "is" | "are" | "was"
            )
        {
            cuts.push((word.start, after.start, ""));
        }
    }
    let restart = subject_said_twice(&text, &words);
    cuts.sort_unstable();
    for (from, to, with) in cuts.into_iter().rev().chain(restart) {
        text.replace_range(from..to, with);
    }
    text
}

/// "The date picker, it opens on ..." has its subject twice: where the second is, and what
/// stands for it.
fn subject_said_twice(text: &str, words: &[Word<'_>]) -> Option<(usize, usize, &'static str)> {
    if !matches!(words.first()?.lower.as_str(), "the" | "my" | "our") {
        return None;
    }
    let at = (2..words.len().min(8))
        .find(|&at| text[words[at - 1].end..words[at].start].contains(','))?;
    if words[..at].iter().any(|word| is_a_finite_verb(&word.lower)) {
        return None;
    }
    let from = words[at - 1].end;
    let next = words.get(at + 1)?;
    let subject = |word: &str| matches!(word, "i" | "you" | "we" | "the" | "a" | "is" | "one");
    match words[at].lower.as_str() {
        "it" | "they" | "that"
            if !subject(&next.lower)
                && (is_a_finite_verb(&next.lower) || words[at].lower != "that") =>
        {
            Some((from, words[at].end, ""))
        }
        "it's" | "that's" => Some((from, words[at].end, " is")),
        "they're" => Some((from, words[at].end, " are")),
        _ => None,
    }
}

/// "The print view, forget the print view": the topic is named again in what is said of it.
/// "They should be, there should just be one": the first try is not finished.
fn without_restart(text: &str) -> String {
    let Some((topic, rest)) = text.split_once(", ") else {
        return text.to_owned();
    };
    let named = lower_words(topic);
    let says = lower_words(rest);
    if let [_, would, be] = &named[..]
        && matches!(
            would.as_str(),
            "should" | "would" | "could" | "can" | "must" | "will"
        )
        && be == "be"
        && says.iter().take(4).any(|word| word == would)
    {
        return rest.to_owned();
    }
    let starts = named
        .first()
        .is_some_and(|w| matches!(w.as_str(), "the" | "my" | "our"));
    let again = (2..=5).contains(&named.len())
        && says
            .windows(named.len())
            .position(|run| run == named)
            .is_some_and(|at| at <= 2);
    if starts && again {
        rest.to_owned()
    } else {
        text.to_owned()
    }
}

/// "Can you rename it?" is "Rename it.", and "please" is left to people.
fn as_an_instruction(text: &str) -> String {
    const FRAMES: &[&str] = &[
        "can you ",
        "could you ",
        "would you ",
        "i was wondering if you could ",
        "i would like you to ",
        "i'd like you to ",
        "i need you to ",
        "i want you to ",
        "go ahead and ",
        "please ",
    ];
    let mut text = if FRAMES
        .iter()
        .any(|frame| strip_start(text, frame).is_some())
    {
        without_opener(text)
    } else {
        text.to_owned()
    };
    const ASKS: &[&str] = &["can you ", "could you ", "would you "];
    if let Some(ask) = ASKS.iter().find_map(|frame| strip_start(&text, frame))
        && is_an_ask(ask)
    {
        text = format!("{}.", capitalized(ask.trim_end_matches(['?', '.'])));
    }
    // "Can we move this file?" is one too. "Can we use one component for both?" asks.
    if let Some(ask) = ["can we ", "could we "]
        .iter()
        .find_map(|frame| strip_start(&text, frame))
        && is_an_ask(ask)
        && !matches!(
            lower_words(ask)[0].as_str(),
            "use"
                | "have"
                | "get"
                | "keep"
                | "do"
                | "go"
                | "make"
                | "find"
                | "try"
                | "support"
                | "handle"
                | "allow"
        )
    {
        text = format!("{}.", capitalized(ask.trim_end_matches(['?', '.'])));
    }
    if let Some(rest) = strip_start(&text, "i'd say ").filter(|rest| is_order(rest)) {
        text = capitalized(rest);
    }
    for frame in ASKS {
        // "Maybe it is decoded twice, could you check that?"
        let lower = text.to_ascii_lowercase();
        if let Some(at) = lower.find(&format!(", {frame}"))
            && (asks_for_an_action(&text[at + 2..]) || is_an_ask(&text[at + 2 + frame.len()..]))
        {
            let ask = &text[at + 2 + frame.len()..];
            text = format!("{}, {}", &text[..at], ask);
            if text.ends_with('?') {
                text.pop();
                text.push('.');
            }
        }
    }
    let lower = text.to_ascii_lowercase();
    if lower.contains("please") {
        for (with, without) in [
            (", please,", ","),
            (", please.", "."),
            (" please.", "."),
            (", please ", ", "),
            (" please ", " "),
        ] {
            while let Some(at) = text.to_ascii_lowercase().find(with) {
                text.replace_range(at..at + with.len(), without);
            }
        }
    }
    text
}

/// What follows "can you" is a task: "turn that into one query". "Filter by date" may be a
/// question about what is possible.
fn is_an_ask(ask: &str) -> bool {
    let words = lower_words(ask);
    let object = words.get(1).map_or("", String::as_str);
    let in_sight = matches!(
        object,
        "the"
            | "this"
            | "that"
            | "these"
            | "those"
            | "it"
            | "them"
            | "my"
            | "our"
            | "me"
            | "us"
            | "all"
            | "every"
            | "what"
            | "where"
            | "why"
            | "how"
            | "out"
            | "over"
            | "through"
    ) || matches!(
        words.first().map(String::as_str),
        Some("add" | "write" | "create" | "fix" | "implement")
    );
    let whether =
        |word: &String| matches!(word.as_str(), "somehow" | "ever" | "even" | "still" | "or");
    is_order(ask) && object != "by" && in_sight && !words.iter().any(whether)
}

fn strip_start<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let head = text.get(..start.len())?;
    head.replace('’', "'")
        .eq_ignore_ascii_case(start)
        .then(|| &text[start.len()..])
}

/// "I'm looking at the function a and it does three queries" is "The function a does three
/// queries", and a program that is needed is to be written.
fn without_looking_at(text: &str) -> String {
    const PROGRAMS: &[&str] = &[
        "script", "function", "tool", "program", "query", "test", "regex",
    ];
    if let Some(rest) = strip_start(text, "i'm looking at ")
        && let Some((thing, says)) = rest.split_once(" and it ")
        && !thing.contains([',', '.', ';'])
            | thing
                .split_whitespace()
                .any(|word| word.contains('.') && !word.ends_with('.'))
    {
        return format!("{thing} {says}");
    }
    if let Some(rest) = strip_start(text, "i need a ")
        && PROGRAMS
            .iter()
            .any(|name| lower_words(rest).iter().take(2).any(|word| word == name))
    {
        return format!("Write a {rest}");
    }
    text.to_owned()
}

/// What a sentence that only takes back a value makes of the line before it: "Make it 240 wide."
/// and "No wait, 260." are "Make it 260 wide.", and "put it on the left" and "Or no, on the right"
/// are "put it on the right".
fn corrected(line: &str, sentence: &str) -> Option<String> {
    const TAKES_BACK: &[&str] = &[
        "or actually no",
        "or actually",
        "actually wait",
        "or no wait",
        "oh no wait",
        "no no wait",
        "no wait",
        "wait no",
        "or no",
        "oh wait",
        "no sorry",
        "sorry",
        "actually no",
        "no",
        "or rather",
        "or better",
        "wait",
    ];
    let lead = without_lead_in(sentence, false).1;
    let words = words_of(lead);
    // "I get five of them. Or not five, more like three."
    if let Some(at) = words.iter().take(2).position(|word| word.lower == "not")
        && (at == 0 || words[0].lower == "or")
        && let Some(was) = words.get(at + 1)
        && lead[was.end..].starts_with(',')
    {
        let is = words[at + 2..].iter().find(|word| {
            !matches!(
                word.lower.as_str(),
                "but" | "more" | "like" | "rather" | "about"
            )
        })?;
        let old = words_of(line);
        let mut same = old
            .iter()
            .filter(|word| key(&word.lower) == key(&was.lower));
        let (Some(place), None) = (same.next(), same.next()) else {
            return None;
        };
        return (is.end >= lead.trim_end_matches('.').len())
            .then(|| format!("{}{}{}", &line[..place.start], is.text, &line[place.end..]));
    }
    let start = TAKES_BACK.iter().find_map(|phrase| {
        let count = phrase.split(' ').count();
        let same = words.len() > count && phrase.split(' ').zip(&words).all(|(a, b)| a == b.lower);
        let comma = lead[words.get(count - 1)?.end..words.get(count)?.start].starts_with(',');
        (same && (comma || count > 1)).then_some(count)
    })?;
    // "Run the linter and push." and "Actually no, don't push, I'll do that."
    let said = words_of(line);
    if words[start].lower == "don't"
        && let Some(verb) = words.get(start + 1)
        && let [.., before, and, last] = &said[..]
        && and.lower == "and"
        && last.lower == verb.lower
    {
        return Some(format!(
            "{} {}",
            ended(&line[..before.end]),
            ended(&capitalized(&lead[words[start].start..]))
        ));
    }
    let rest = &words[start..];
    let new = lead[rest[0].start..].trim_end_matches(['.', '!']);
    // "Every 30 seconds, no, every minute is fine."
    let (rest, new) = match rest {
        [value @ .., is, fine]
            if is.lower == "is"
                && !value.is_empty()
                && matches!(
                    fine.lower.as_str(),
                    "fine" | "enough" | "okay" | "ok" | "better"
                ) =>
        {
            (value, &new[..value[value.len() - 1].end - value[0].start])
        }
        _ => (rest, new),
    };
    if new.contains(['?', '.']) && !new.contains(char::is_numeric) || rest.len() > 9 {
        return None;
    }
    let old = words_of(line);
    // "I want the export button on the right." and "No, put it in the menu."
    if old.len() <= 14
        && is_order(new)
        && rest.get(1).is_some_and(|word| word.lower == "it")
        && !rest[2..].is_empty()
        && !rest[2].is_number()
        && let Some(thing) = thing_of(line)
    {
        return Some(ended(&capitalized(&format!(
            "{} {thing} {new_rest}",
            rest[0].text,
            new_rest = &new[rest[2].start - rest[0].start..]
        ))));
    }
    let numbers: Vec<&Word<'_>> = old.iter().filter(|word| word.is_number()).collect();
    // "Make it 260", "260", "260 pixels".
    let made = match (
        rest[0].lower.as_str(),
        rest.get(1).map(|word| word.lower.as_str()),
    ) {
        ("make", Some("it" | "that")) => 2,
        ("let's", Some("say")) => 2,
        _ => 0,
    };
    let value = rest.get(made)?;
    if value.is_number() && rest.len() <= made + 2 && numbers.len() == 1 {
        let unit = rest
            .get(made + 1)
            .is_none_or(|unit| old.iter().any(|word| word.lower == unit.lower));
        if unit {
            let was = numbers[0];
            return Some(format!(
                "{}{}{}",
                &line[..was.start],
                value.text,
                &line[was.end..]
            ));
        }
    }
    // "On the right", "only in the api folder".
    let is_place = |word: &Word<'_>| {
        matches!(
            word.lower.as_str(),
            "on" | "at"
                | "in"
                | "to"
                | "under"
                | "above"
                | "below"
                | "after"
                | "before"
                | "from"
                | "by"
                | "with"
                | "every"
        )
    };
    let bound = usize::from(matches!(rest[0].lower.as_str(), "only" | "just"));
    if rest.get(bound).is_some_and(is_place) {
        let same = old.iter().rposition(|word| word.lower == rest[bound].lower);
        // "Everywhere, no, only in the api folder", "by email, no, just in the app".
        let other = || {
            let everywhere = old.len() - 1;
            if old[everywhere].lower == "everywhere" {
                return Some(everywhere);
            }
            let mut places = old.iter().enumerate().filter(|(_, word)| is_place(word));
            places
                .next()
                .filter(|_| places.next().is_none())
                .map(|(at, _)| at)
        };
        let at = same.or_else(|| other().filter(|_| rest[bound].lower != "every"))?;
        if at > 0 && old.len() - at <= 5 {
            return Some(ended(&format!("{}{new}", &line[..old[at].start])));
        }
    }
    None
}

/// "The export button" of "I want the export button to be on the right".
fn thing_of(line: &str) -> Option<&str> {
    let words = words_of(line);
    let from = words
        .iter()
        .position(|word| matches!(word.lower.as_str(), "the" | "my" | "our"))?;
    let ends = |word: &Word<'_>| {
        is_a_finite_verb(&word.lower)
            || matches!(
                word.lower.as_str(),
                "to" | "on"
                    | "in"
                    | "at"
                    | "under"
                    | "into"
                    | "from"
                    | "and"
                    | "with"
                    | "so"
                    | "be"
                    | "of"
                    | "for"
                    | "as"
                    | "above"
                    | "below"
                    | "next"
            )
    };
    let count = words[from + 1..].iter().position(ends)?;
    let last = &words[from + count];
    let thing = &line[words[from].start..last.end];
    ((1..=4).contains(&count) && !thing.contains(',')).then_some(thing)
}

/// "Set it to 20 minutes, no, sorry, 30 minutes, and only for admins": the correction is in the
/// same sentence.
fn without_the_corrected(text: &str) -> String {
    let words = words_of(text);
    for (at, word) in words.iter().enumerate().skip(1) {
        let comma = |at: usize| {
            words
                .get(at + 1)
                .is_some_and(|next| text[words[at].end..next.start].contains(','))
        };
        // "Send it by email, no, ..." and "send it by email and no, ...".
        let joined = at > 1
            && matches!(words[at - 1].lower.as_str(), "and" | "but")
            && word.lower == "no"
            && comma(at);
        if !matches!(
            word.lower.as_str(),
            "no" | "sorry" | "wait" | "or" | "actually"
        ) || !(comma(at - 1) || joined)
        {
            continue;
        }
        let before = words[at - 1 - usize::from(joined)].end;
        let talk = |word: &Word<'_>| {
            matches!(
                word.lower.as_str(),
                "no" | "sorry" | "wait" | "or" | "actually" | "rather"
            )
        };
        let value = at + words[at..].iter().take_while(|word| talk(word)).count();
        let ends = (value..words.len()).find(|&k| {
            words
                .get(k + 1)
                .is_none_or(|next| text[words[k].end..next.start].contains([',', '.']))
        });
        if let Some(last) = ends
            && let Some(made) = corrected(text[..before].trim(), &text[word.start..words[last].end])
        {
            return format!("{}{}", made.trim_end_matches('.'), &text[words[last].end..]);
        }
    }
    text.to_owned()
}

/// Where a long sentence goes from one part of the request to the next: ", and make it".
fn split_long(sentence: &str, most: usize) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = sentence;
    if sentence.contains('"') || sentence.ends_with('?') {
        return vec![sentence];
    }
    while rest.split_whitespace().count() > most {
        let words = words_of(rest);
        let at = words
            .iter()
            .enumerate()
            .skip(most.clamp(3, 7))
            .find_map(|(at, word)| {
                let joins = matches!(word.lower.as_str(), "and" | "but")
                    && rest[words[at - 1].end..word.start].starts_with(',');
                let mut next = at + 1;
                while words.get(next).is_some_and(|w| {
                    matches!(w.lower.as_str(), "then" | "also" | "please" | "maybe")
                }) {
                    next += 1;
                }
                let after = &rest[words.get(next)?.start..];
                let own = is_order(after)
                    || asks_for_an_action(after)
                    || (matches!(
                        words[next].lower.as_str(),
                        "it" | "i" | "they" | "we" | "the" | "if" | "when"
                    ) && words[next..]
                        .iter()
                        .take(6)
                        .any(|word| is_a_finite_verb(&word.lower)));
                (joins && own && words.len() - at > 4).then_some(word.start)
            });
        let Some(at) = at else { break };
        parts.push(rest[..at].trim_end_matches([' ', ',']));
        rest = &rest[at..];
    }
    parts.push(rest);
    parts
}

/// Steps the speaker put in order, each on its own line: "first run it, then check it, and then
/// push it", in one sentence or in several.
fn number_steps(lines: Vec<Line>) -> Vec<Line> {
    if lines.iter().any(|line| line.step) {
        return lines;
    }
    let mut out = Vec::with_capacity(lines.len());
    let starts = |line: &Line| lower_words(&line.text).first().cloned().unwrap_or_default();
    let mut at = 0;
    while at < lines.len() {
        let parts = steps_in(&lines[at].text);
        // "It fails, then it passes, then it fails" tells what happened.
        let to_do = |parts: &[String]| {
            parts.len() >= 3 && parts.iter().filter(|part| is_order(part)).count() * 2 > parts.len()
        };
        if to_do(&parts) {
            out.extend(parts.into_iter().map(step));
            at += 1;
            continue;
        }
        if starts(&lines[at]) == "first" && !lines[at].text.ends_with('?') {
            let last = (at + 1..lines.len()).rev().find(|&k| lines[k].follows);
            let run: Vec<String> = last.map_or_else(Vec::new, |last| {
                lines[at..=last]
                    .iter()
                    .flat_map(|line| steps_in(&line.text))
                    .collect()
            });
            if let Some(last) = last.filter(|last| to_do(&run) && last - at < 12) {
                out.extend(run.into_iter().map(step));
                at = last + 1;
                continue;
            }
        }
        out.push(lines[at].clone());
        at += 1;
    }
    out
}

fn step(text: String) -> Line {
    Line {
        step: true,
        ..Line::new(text)
    }
}

/// The steps of one sentence, split where a "then" starts the next.
fn steps_in(text: &str) -> Vec<String> {
    let words = words_of(text);
    let mut cuts = vec![0];
    for (at, word) in words.iter().enumerate().skip(1) {
        // "And at the end run the tests" is a step after others only.
        let at_the_end = cuts.len() > 1
            && words[at - 1].lower == "and"
            && (matches!(word.lower.as_str(), "finally" | "lastly")
                || words[at..]
                    .iter()
                    .zip(["at", "the", "end"])
                    .filter(|(word, end)| word.lower == *end)
                    .count()
                    == 3);
        if word.lower != "then" && !at_the_end {
            continue;
        }
        let from = if words[at - 1].lower == "and" {
            at - 1
        } else {
            at
        };
        // "If it is green, then merge it" is one step.
        let clause = &words[*cuts.last().unwrap_or(&0)..from];
        let condition = clause
            .iter()
            .rev()
            .take(8)
            .any(|w| matches!(w.lower.as_str(), "if" | "when"));
        if from > 0
            && (from < at || text[words[from - 1].end..words[from].start].starts_with(','))
            && !condition
        {
            cuts.push(from);
        }
    }
    let ends = cuts.iter().skip(1).copied().chain([words.len()]);
    cuts.iter()
        .zip(ends)
        .filter_map(|(&from, to)| {
            let mut from = from;
            while words.get(from).is_some_and(|word| {
                matches!(
                    word.lower.as_str(),
                    "and" | "then" | "first" | "finally" | "lastly" | "afterwards"
                )
            }) {
                from += 1;
            }
            // "Then you bump the number."
            if words.get(from).is_some_and(|word| word.lower == "you")
                && words
                    .get(from + 1)
                    .is_some_and(|word| is_order(&text[word.start..]))
            {
                from += 1;
            }
            (from < to).then(|| {
                let end = words.get(to).map_or(text.len(), |next| next.start);
                ended(&capitalized(
                    text[words[from].start..end].trim_end_matches([' ', ',']),
                ))
            })
        })
        .collect()
}

/// `text` with a mark at its end.
pub(super) fn ended(text: &str) -> String {
    let text = text.trim_end_matches([' ', ',', ';', '-']);
    let closed = text.trim_end_matches(['"', '”', ')', '`']);
    if closed.ends_with(['.', '!', '?', ':', '…']) || text.is_empty() {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

fn decapitalized(text: &str) -> String {
    let word = text.split_whitespace().next().unwrap_or_default();
    let plain = word.chars().skip(1).all(|c| c.is_lowercase() || c == '\'')
        && crate::common_words::is_common_english_word(&word.to_lowercase());
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if plain && word != "I" => first.to_lowercase().chain(chars).collect(),
        _ => text.to_owned(),
    }
}
