//! The lines of a prompt as the rules write them: one for each sentence of the dictation, without
//! the talk that leads into it, an ask stated as an instruction, and steps in their order. Filler,
//! repeats and what the speaker took back are gone by then (`fillers/`). Only what that step leaves
//! and a request shows is settled here.

use super::ask::{is_lettered, item_text};
use super::words::{Word, is_a_finite_verb, is_order, key, number_word, words_of};
use crate::accept::{
    asks_for_an_action, capitalized, ends_in_a_title, lower_words, so_says_what_for,
    split_sentences, without_opener, word_spans,
};
use crate::fillers::joins_with_a_comma;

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
    pub follows: bool,
    /// Said beside the rest: "Also, ...", "One more thing, ...".
    pub aside: bool,
    /// The second part of a long sentence as it went on: "and the bus stops at the door." Only a
    /// list needs the sentence in two.
    pub goes_on: Option<String>,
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
            goes_on: None,
        }
    }

    pub fn words(&self) -> usize {
        self.text.split_whitespace().count()
    }

    /// Writes the line behind the one before it: as the sentence went on, or with its "but".
    pub fn add_to(&self, text: &mut String) {
        match &self.goes_on {
            Some(goes_on) if text.ends_with('.') => {
                text.pop();
                text.push_str(", ");
                text.push_str(goes_on);
            }
            _ => {
                text.push(' ');
                text.push_str(&self.joined);
            }
        }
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
    let last = said.len().saturating_sub(1);
    for (at, (marker, sentence)) in said.into_iter().enumerate() {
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
                goes_on: line.goes_on.take(),
                ..Line::new(corrected)
            };
            continue;
        }
        // "I need two things. Make it blue, and send me the file."
        let counted = out
            .last()
            .is_some_and(|line| line.topic && counted(&line.text).is_some());
        // "I only want the date changed. That's all. No new library.": it says that this is enough.
        if at < last
            && says_that_is_enough(sentence)
            && let Some(before) = out.last_mut().filter(|line| {
                !line.step
                    && lower_words(&line.text)
                        .iter()
                        .any(|word| matches!(word.as_str(), "just" | "only"))
            })
        {
            before.text = format!("{} {}", before.text, ended(sentence));
            before.joined = format!("{} {}", before.joined, ended(sentence));
            continue;
        }
        let mut first_part = false;
        for part in split_long(sentence, if counted { 0 } else { LONG }) {
            let second_part = std::mem::take(&mut first_part);
            // "Do we need it? Yes. Keep it."
            let answers = out.last().is_some_and(|before| before.text.ends_with('?'));
            let Some(mut line) = line(part, out.is_empty(), answers) else {
                continue;
            };
            // "Try it on a copy. Not on the real one." and a correction no rule could carry out:
            // one line, so nobody reads half of it.
            let corrects = super::takes_back(part);
            if (corrects || leans(&line.text))
                && let Some(before) = out
                    .last_mut()
                    .filter(|before| !before.step && !before.topic)
            {
                let more = if corrects { &ended(part) } else { &line.joined };
                before.text = format!("{} {more}", before.text);
                before.joined = format!("{} {more}", before.joined);
                continue;
            }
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
            let says_little = !lower_words(&line.text)
                .iter()
                .skip(1)
                .any(|word| is_a_finite_verb(word))
                || line.text.starts_with("I ")
                || super::check::opens_with_a_pronoun(&line.text);
            if line.words() <= 3
                && says_little
                && announced_count(&line.text).is_none()
                // "Then a toast." comes next.
                && !line.follows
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
            if second_part {
                line.goes_on = Some(goes_on(part, &line.text));
            }
            first_part = true;
            out.push(line);
        }
    }
    number_steps(out)
}

/// "That's all.", "That's it."
fn says_that_is_enough(sentence: &str) -> bool {
    matches!(
        lower_words(sentence).join(" ").as_str(),
        "that's all" | "that's it" | "that is all" | "that is it"
    )
}

/// How a sentence went on where it is cut: "and the bus stops at the door."
fn goes_on(part: &str, text: &str) -> String {
    let said = ended(part);
    if said.to_lowercase().ends_with(&text.to_lowercase()) {
        return said;
    }
    let joins = part.split(' ').next().unwrap_or("and");
    format!("{joins} {}", decapitalized(text))
}

/// A sentence that says nothing without the one before it: "Not all of them", "Only for admins",
/// "Or in blue", "Otherwise nobody finds it", "On the phone too".
fn leans(text: &str) -> bool {
    let words = lower_words(text);
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    if text.ends_with('?') && word(0) != "or" || is_order(text) {
        return false;
    }
    let says_itself = words.iter().any(|word| {
        is_a_finite_verb(word)
            || matches!(
                word.as_str(),
                "i" | "we"
                    | "you"
                    | "it"
                    | "they"
                    | "he"
                    | "she"
                    | "i'd"
                    | "i'm"
                    | "there's"
                    | "nothing"
                    | "everything"
                    | "nobody"
                    | "everybody"
            )
            || ["'re", "'s", "'ll", "'ve"]
                .iter()
                .filter_map(|end| word.strip_suffix(end))
                .any(|who| {
                    matches!(
                        who,
                        "we" | "you" | "they" | "it" | "he" | "she" | "that" | "i"
                    )
                })
    }) || super::check::asks(text);
    // "I need a plan for the rain. A real one."
    let one_of_those = matches!(word(0), "a" | "an" | "the")
        && words
            .iter()
            .take(4)
            .any(|word| matches!(word.as_str(), "one" | "ones"));
    match word(0) {
        _ if one_of_those => !says_itself,
        // "Or we build a small one": the next way to do it stands by itself.
        "or" => !matches!(
            word(1),
            "i" | "we" | "you" | "they" | "it" | "should" | "can" | "could" | "what" | "is"
        ),
        // "Otherwise go ahead" is an order of its own.
        "otherwise" => !is_order(&words[1..].join(" ")),
        "not" | "except" | "especially" | "unless" | "including" | "like" => true,
        "which" => true,
        "so" => so_says_what_for(&words[1..]),
        "even" => matches!(word(1), "if" | "when" | "though" | "on" | "in" | "for"),
        "only" | "just" => {
            // "Only if that's fine, run it on production."
            !super::check::asks(text)
                && (!says_itself
                    || matches!(word(1), "if" | "when" | "for" | "on" | "in" | "because"))
        }
        "about" | "around" | "roughly" | "maybe" | "probably" | "ideally" | "mostly" | "mainly"
        | "at" | "on" | "in" | "for" | "with" | "without" | "from" | "by" | "to" | "between"
        | "every" => !says_itself && words.len() <= 7,
        _ => false,
    }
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
            // "Okay. Step one, ..."
            if items == 0 && out.is_empty() && without_lead_in(line, false).1.is_empty() {
                continue;
            }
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
    // "I like B more" needs the letters.
    let lettered = text.lines().filter(|line| is_lettered(line)).count() > 1;
    (items > 1 && (lettered || around <= super::ONE_LINE)).then_some(out)
}

fn ends_in_an_abbreviation(text: &str) -> bool {
    let last = text.split_whitespace().next_back().unwrap_or_default();
    ["e.g.", "i.e.", "vs.", "approx."]
        .iter()
        .any(|short| last.eq_ignore_ascii_case(short))
        || ends_in_a_title(text)
}

/// One sentence as a line, or `None` when it says nothing.
fn line(sentence: &str, first: bool, answers: bool) -> Option<Line> {
    let (joined, text) = without_lead_in(sentence, first || answers);
    let count = (first || sentence.trim_end().ends_with(':'))
        && (announces_a_count(text) || announces_with_words(text));
    if text.is_empty()
        || (says_nothing(text) && !count && !((first || answers) && is_an_answer(text)))
    {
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
    // "But then we have to wait" says what is wrong with it.
    let but_then = spoken.iter().take(2).eq(["but", "then"]);
    let nth_thing = spoken.windows(3).take(4).any(|three| {
        three[0] == "the"
            && matches!(three[1].as_str(), "second" | "third" | "fourth")
            && three[2] == "thing"
    });
    Some(Line {
        text: finished(text),
        joined: if topic {
            finished(text)
        } else {
            joined_to_the_last(joined, text)
        },
        step: false,
        topic,
        follows: after_that
            || nth_thing
            || (!but_then && spoken.iter().take(2).any(then))
            || spoken
                .windows(3)
                .take(2)
                .any(|three| three == ["at", "the", "end"]),
        // "It also has a map" goes on about it.
        aside: spoken
            .iter()
            .take(2)
            .find(|word| !matches!(word.as_str(), "and" | "but" | "so" | "oh" | "okay"))
            .is_some_and(|word| word == "also")
            || spoken
                .windows(2)
                .take(4)
                .any(|two| two == ["more", "thing"] || two == ["other", "thing"]),
        goes_on: None,
    })
}

/// "So can you fix that" is "So fix that", as "Can you fix that" is "Fix that".
fn joined_to_the_last(joined: &str, text: &str) -> String {
    let word = joined.strip_suffix(text).map_or("", str::trim);
    let asks = matches!(lower_words(word).as_slice(), [one] if one == "so" || one == "but")
        && text.starts_with(char::is_lowercase);
    if !asks {
        return finished(joined);
    }
    let said = finished(text);
    let mut rest = said.chars();
    let first = rest.next().map(|c| c.to_ascii_lowercase());
    let own_capital = said.starts_with("I ") || said.starts_with("I'");
    if own_capital {
        return format!("{} {said}", capitalized(word));
    }
    format!(
        "{} {}{}",
        capitalized(word),
        first.map(String::from).unwrap_or_default(),
        rest.as_str()
    )
}

/// The words of a line as people type them.
fn finished(text: &str) -> String {
    let text = without_the_corrected(&without_repeat(text));
    let text = without_talk(&without_restart(&text));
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
    "wait one more thing",
    "wait one last thing",
    "one more thing",
    "one last thing",
    "quick thing",
    "quick one",
    "quick question",
    "good morning",
    "good afternoon",
    "good evening",
    "hey so",
    "hi so",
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
    "hello",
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
    "hello",
    "good morning",
    "good afternoon",
    "good evening",
    "i mean",
    "let me think",
    "let me see",
    "let's see",
    "actually",
    "second",
    "third",
    "fourth",
    "what else",
    "quick thing",
    "quick one",
    "quick question",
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
                    says_how
                        || so_says_what_for(&words[count..])
                        || (!asks && !comma && !asks_you && is_a_finite_verb(next))
                }
                // "Yeah, so the login page" answers nothing.
                "yeah" | "yes" | "yep" => first && !moved && next != "so",
                "well" | "right" => next == "now",
                // "Make it blue. Actually, make it green": the word says which one holds.
                "actually" => !first,
                // "Hello, world" is a text.
                "hello" => next == "world",
                _ => false,
            };
            let set_off = comma
                || alone
                || (after.starts_with(' ') && !NEEDS_A_COMMA.contains(phrase))
                || (*phrase == "like" && matches!(next, "when" | "if"));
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
        "that's it for now",
        "that's all",
        "that's all for now",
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
        "here's what i'm thinking",
        "here's what i am thinking",
        "here is what i'm thinking",
        "here's the thing",
        "here's my idea",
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
        "next",
        "next one",
        "next thing",
        "can you check something for me",
        "can you do something for me",
        "can you help me with something",
    ];
    let words = lower_words(text);
    // "What was I going to say?"
    let looks_for_words = words.len() <= 7
        && words.last().is_some_and(|word| word == "say")
        && matches!(
            (words[0].as_str(), words.get(1).map(String::as_str)),
            ("what", Some("else" | "was"))
        );
    NOTHING.contains(&words.join(" ").as_str())
        || looks_for_words
        || only_counts(text)
        || only_warns_of_the_length(&words)
        || only_greets(&words)
}

/// "This is going to be a bit long."
fn only_warns_of_the_length(words: &[String]) -> bool {
    let says = |at: usize| words.get(at).map_or("", String::as_str);
    words.len() <= 9
        && (says(0) == "this" && matches!(says(1), "is" | "will" | "might")
            || matches!(says(0), "it's" | "this'll") && says(1) == "going")
        && words
            .last()
            .is_some_and(|word| matches!(word.as_str(), "long" | "longer" | "quick" | "short"))
}

/// "Good morning.", "I hope you're doing well."
fn only_greets(words: &[String]) -> bool {
    match words {
        [good, time] => {
            good == "good" && matches!(time.as_str(), "morning" | "afternoon" | "evening")
        }
        [i, hope, .., well] => i == "i" && hope == "hope" && well == "well" && words.len() <= 6,
        _ => false,
    }
}

/// "Two more things." before them. "I need three ideas." asks for them.
fn only_counts(text: &str) -> bool {
    let words = lower_words(text);
    announces_a_count(text)
        && words
            .last()
            .is_some_and(|word| matches!(word.as_str(), "things" | "points"))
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

/// How many points come after `text`, when it says so: "two bugs", "so that's really two things",
/// "two changes though". `Some(None)` is "a few things".
pub(super) fn announced_count(text: &str) -> Option<Option<usize>> {
    let said = lower_words(text).join(" ");
    let said = [
        "that's really ",
        "that's ",
        "so that's really ",
        "so that's ",
    ]
    .iter()
    .find_map(|start| said.strip_prefix(start))
    .unwrap_or(&said);
    let said = said.strip_suffix(" though").unwrap_or(said);
    if !announces_a_count(said) && !announces_with_words(said) {
        return None;
    }
    Some(
        said.split(' ')
            .find_map(|word| number_word(word).unwrap_or(word).parse().ok()),
    )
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

/// "Two things.", of "I have two things." What is wanted keeps its "I want".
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
    if matches!(words[from].lower.as_str(), "need" | "want") {
        return text.to_owned();
    }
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

/// "The calendar.", "The notes on the login page.": a few words that name a thing. Later in a dictation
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
    // "The comments feature", "the settings page".
    let of_software = words.last().is_some_and(|word| {
        matches!(
            word.as_str(),
            "feature"
                | "page"
                | "form"
                | "list"
                | "table"
                | "button"
                | "screen"
                | "view"
                | "section"
                | "menu"
                | "field"
                | "panel"
                | "app"
                | "site"
                | "editor"
                | "dialog"
                | "window"
                | "tab"
                | "bar"
                | "box"
                | "flow"
                | "part"
                | "version"
                | "email"
        )
    });
    (2..=8).contains(&words.len())
        && text.ends_with('.')
        && starts(&words[0])
        // "The page flickers", "the menus overlap" and "the deploy went out" say something.
        && (words.len() == 2 || (words.len() == 3 && of_software) || !words[1..].iter().any(|word| plural(word) || past(word)))
        && !words.iter().any(|word| is_a_finite_verb(word) || matches!(word.as_str(), "it" | "i" | "it's"))
        && !words[1..].iter().any(|word| matches!(word.as_str(), "one" | "other" | "same" | "way"))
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
        if same
            && text[one[count - 1].end..two[0].start].trim() == ","
            // "It keeps, it keeps failing" names nothing.
            && (one.iter().any(|word| is_a_finite_verb(&word.lower))
                || names_no_more(text, &words[2 * count - 1..]))
        {
            return text[two[0].start..].to_owned();
        }
    }
    text.to_owned()
}

/// Whether what was named ends with the first of `words`: "the totals should be on top" and "the
/// totals, that's for later". "The button, the button label and the icon" names three things.
fn names_no_more(text: &str, words: &[Word<'_>]) -> bool {
    let [last, next, ..] = words else {
        return true;
    };
    is_a_finite_verb(&next.lower)
        || text[last.end..next.start].contains([',', '.', ':'])
        || next.lower.len() > 4 && next.lower.ends_with("es") && !next.lower.ends_with("ses")
}

/// Talk that is left inside a sentence: "it does like 3 queries", "it keeps like jumping", and "the
/// date picker, it opens".
fn without_talk(text: &str) -> String {
    let mut text = without_thinking_aloud(text);
    let words = words_of(&text);
    let mut cuts: Vec<(usize, usize, &str)> = Vec::new();
    let is_a_number = |word: &Word<'_>| word.is_number() || number_word(&word.lower).is_some();
    // "Make it narrower. Like 240 pixels."
    if let [like, number, ..] = &words[..]
        && like.lower == "like"
        && is_a_number(number)
    {
        cuts.push((like.start, like.end, "About"));
    }
    for three in words.windows(3) {
        let [before, word, after] = three else {
            continue;
        };
        let apart = text[before.end..word.start].trim().is_empty()
            && text[word.end..after.start].trim().is_empty();
        if word.lower != "like" || !apart {
            continue;
        }
        let measures = matches!(
            before.lower.as_str(),
            "does"
                | "is"
                | "it's"
                | "that's"
                | "are"
                | "was"
                | "were"
                | "been"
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
                | "than"
                | "to"
                | "by"
                | "at"
                | "in"
                | "within"
                | "every"
                | "under"
                | "over"
                | "maybe"
                | "just"
                | "only"
        );
        let goes_on = matches!(
            before.lower.as_str(),
            "keeps" | "keep" | "is" | "are" | "was"
        );
        if measures && is_a_number(after) {
            // "It takes about, like, 5 minutes" said it already.
            let with = if before.lower == "about" { "" } else { "about" };
            let end = if with.is_empty() {
                after.start
            } else {
                word.end
            };
            cuts.push((word.start, end, with));
        } else if goes_on && after.lower.ends_with("ing") && after.lower.len() > 5 {
            cuts.push((word.start, after.start, ""));
        }
    }
    let subject = subject_said_twice(&text, &words);
    for (from, to, with) in cuts.into_iter().rev().chain(subject) {
        text.replace_range(from..to, with);
    }
    text
}

/// What somebody says between two pauses while looking for the next word.
const LOOKS_FOR_WORDS: &[&str] = &[
    "what was it again",
    "what was it",
    "what is it",
    "what is it called",
    "what's it called",
    "what was it called",
    "what do you call it",
    "what's the word",
    "how do you say",
    "how do i say this",
    "how do i say it",
    "how should i say",
    "let me think",
    "let me see",
    "let me check",
    "let's see",
    "give me a second",
];

/// "For the customer with, what was it, 80,000 rows" is "for the customer with 80,000 rows".
fn without_thinking_aloud(text: &str) -> String {
    let mut text = text.to_owned();
    loop {
        let lower = text.to_ascii_lowercase().replace('’', "'");
        // A curly apostrophe is longer than a straight one, and the places would not fit.
        if lower.len() != text.len() {
            return text;
        }
        let Some((at, end)) = LOOKS_FOR_WORDS.iter().find_map(|phrase| {
            let at = lower.find(&format!(", {phrase}, "))?;
            (!in_quotes(&text, at)).then_some((at, at + phrase.len() + 4))
        }) else {
            return text;
        };
        let (left, mut right) = (&text[..at], &text[end..]);
        // "With the, what's it called, the drill": one "the" is enough.
        let last = left.rsplit(' ').next().unwrap_or_default();
        if matches!(last, "the" | "a" | "an" | "my" | "our")
            && let Some(rest) = right.strip_prefix(last).and_then(|r| r.strip_prefix(' '))
        {
            right = rest;
        }
        let mark = if joins_with_a_comma(left, right, true, true) {
            ", "
        } else {
            " "
        };
        text = format!("{left}{mark}{right}");
    }
}

/// "The date picker, it opens on ..." has its subject twice: where the second is, and what
/// stands for it.
fn subject_said_twice(text: &str, words: &[Word<'_>]) -> Option<(usize, usize, &'static str)> {
    if !matches!(words.first()?.lower.as_str(), "the" | "my" | "our") {
        return None;
    }
    let at = (2..words.len().min(8))
        .find(|&at| text[words[at - 1].end..words[at].start].contains(','))?;
    // "The first time you open it, it is empty" and "the next day, it works" say when.
    let speaks_of_one = |word: &Word<'_>| {
        matches!(
            word.lower.as_str(),
            "i" | "you" | "we" | "they" | "it" | "he" | "she" | "more" | "less"
        )
    };
    let says_when = matches!(
        words[at - 1].lower.as_str(),
        "time"
            | "moment"
            | "minute"
            | "second"
            | "hour"
            | "day"
            | "week"
            | "month"
            | "year"
            | "morning"
            | "evening"
            | "night"
            | "way"
            | "guess"
    );
    if says_when
        || words[..at]
            .iter()
            .any(|word| is_a_finite_verb(&word.lower) || speaks_of_one(word))
    {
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
            .is_some_and(|at| {
                let words = words_of(rest);
                at <= 2 && words.len() == says.len() && {
                    names_no_more(rest, &words[at + named.len() - 1..])
                }
            });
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
        "i wanted to ask if you could ",
        "i wanted to ask if you can ",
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
    // "Can we move the meeting?" is one too. "Can we delete the old folder?" may ask whether that
    // is safe, and "can we use one component for both?" whether it works.
    if let Some(ask) = strip_start(&text, "can we ")
        && let words = lower_words(ask)
        && is_an_ask(ask)
        && matches!(words[0].as_str(), "move" | "rename" | "put" | "fix")
        && !words
            .iter()
            .any(|word| matches!(word.as_str(), "without" | "if" | "when" | "before"))
    {
        text = format!("{}.", capitalized(ask.trim_end_matches(['?', '.'])));
    }
    for frame in ASKS {
        // "Maybe it is decoded twice, could you check that?"
        let lower = text.to_ascii_lowercase();
        if let Some(at) = lower.find(&format!(", {frame}"))
            && !in_quotes(&text, at)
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
    for (with, without) in [
        (", please,", ","),
        (", please.", "."),
        (" please.", "."),
        (", please ", ", "),
        (" please ", " "),
    ] {
        let mut from = 0;
        while let Some(at) = text[from..].to_ascii_lowercase().find(with) {
            let at = from + at;
            // The words of a label are not said to anybody.
            if in_quotes(&text, at) {
                from = at + with.len();
            } else {
                text.replace_range(at..at + with.len(), without);
                from = at;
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
        Some("add" | "write" | "create" | "fix" | "implement" | "draft" | "make")
    ) || (words.first().is_some_and(|word| word == "have")
        && words.get(1).is_some_and(|word| word == "a")
        && words.get(2).is_some_and(|word| word == "look"));
    let whether =
        |word: &String| matches!(word.as_str(), "somehow" | "ever" | "even" | "still" | "or");
    (is_order(ask) || ask.to_lowercase().starts_with("have a look"))
        && object != "by"
        && in_sight
        && !words.iter().any(whether)
}

fn in_quotes(text: &str, at: usize) -> bool {
    text[..at].matches('"').count() % 2 == 1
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
        && let words = lower_words(rest)
        && let Some(at) = words
            .iter()
            .take(2)
            .position(|word| PROGRAMS.contains(&word.as_str()))
        // "I need a test user" is no test to write.
        && words.get(at + 1).is_none_or(|next| {
            matches!(next.as_str(), "that" | "which" | "to" | "for" | "in" | "with" | "so" | "and")
        })
    {
        return format!("Write a {rest}");
    }
    text.to_owned()
}

/// What the step for corrections leaves standing and a request shows for certain: a value that is
/// denied, "everywhere", a last order called off, "every minute is fine", and "put it in the menu"
/// said of the thing before. Where more was said than that, every word stays.
fn corrected(line: &str, sentence: &str) -> Option<String> {
    const TAKES_BACK: &[&str] = &[
        "or actually no",
        "actually no",
        "or no wait",
        "oh no wait",
        "no no wait",
        "no wait",
        "wait no",
        "no sorry",
        "sorry no",
        "or no",
        "no",
    ];
    let lead = without_lead_in(sentence, false).1;
    let words = words_of(lead);
    let old = words_of(line);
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
    let rest = &words[start..];
    let new = lead[rest[0].start..].trim_end_matches(['.', '!']);
    // "Run the linter and push." and "Actually no, don't push, I'll do that."
    if rest[0].lower == "don't"
        && let Some(verb) = rest.get(1)
        && let [.., before, and, last] = &old[..]
        && and.lower == "and"
        && last.lower == verb.lower
    {
        return Some(format!(
            "{} {}",
            ended(&line[..before.end]),
            ended(&capitalized(&lead[rest[0].start..]))
        ));
    }
    if new.contains('?') || rest.len() > 9 || line.contains('?') {
        return None;
    }
    // "Rename it everywhere, no, only in the api folder."
    if matches!(rest[0].lower.as_str(), "only" | "just")
        && let [.., before, last] = &old[..]
        && last.lower == "everywhere"
        && !denies(&old)
    {
        return Some(ended(&format!("{} {new}", &line[..before.end])));
    }
    // "Every 30 seconds, no, every minute is fine."
    if let [every, value @ .., is, fine] = rest
        && every.lower == "every"
        && (1..=2).contains(&value.len())
        && is.lower == "is"
        && matches!(
            fine.lower.as_str(),
            "fine" | "enough" | "okay" | "ok" | "better"
        )
        && let Some(at) = old.iter().rposition(|word| word.lower == "every")
        && old.len() - at <= 3
        && !denies(&old)
    {
        let value = &new[..value[value.len() - 1].end - every.start];
        return Some(ended(&format!("{}{value}", &line[..old[at].start])));
    }
    // "I want the export button on the right." and "No, put it in the menu."
    let [verb, it, to, ..] = rest else {
        return None;
    };
    let moves = matches!(verb.lower.as_str(), "put" | "move" | "place") && is_place(&to.lower);
    let stays = matches!(verb.lower.as_str(), "keep" | "leave")
        && matches!(to.lower.as_str(), "as" | "alone" | "where" | "there");
    if it.lower != "it" || !(moves || stays) || denies(&old) || new.contains([',', '.']) {
        return None;
    }
    let (from, thing) = thing_of(line, &old)?;
    let before = &old[..from];
    let after = &old[from + thing.split_whitespace().count()..];
    // Nothing goes but where the thing was to be.
    let says_only_where = before.iter().all(|word| {
        matches!(
            word.lower.as_str(),
            "i" | "i'd" | "want" | "like" | "put" | "move" | "place"
        )
    }) && after
        .iter()
        .take_while(|word| !is_place(&word.lower) || word.lower == "to")
        .all(|word| {
            matches!(
                word.lower.as_str(),
                "to" | "be" | "should" | "go" | "goes" | "sit" | "is"
            )
        })
        && after
            .iter()
            .filter(|word| is_place(&word.lower) && word.lower != "to")
            .count()
            == 1
        && after.len() <= 6;
    let changes = stays && from == 1 && before[0].lower == "change" && after.len() <= 5;
    (!line.contains(',')
        && !old
            .iter()
            .any(|word| matches!(word.lower.as_str(), "and" | "but"))
        && (says_only_where || changes))
        .then(|| {
            ended(&capitalized(&format!(
                "{} {thing} {}",
                verb.text,
                &new[to.start - verb.start..]
            )))
        })
}

fn is_place(word: &str) -> bool {
    matches!(
        word,
        "on" | "at"
            | "in"
            | "into"
            | "to"
            | "under"
            | "above"
            | "below"
            | "next"
            | "after"
            | "before"
            | "behind"
    )
}

fn denies(words: &[Word<'_>]) -> bool {
    words.iter().any(|word| {
        matches!(word.lower.as_str(), "not" | "never" | "no" | "nothing")
            || word.lower.ends_with("n't")
    })
}

/// "The export button" of "I want the export button to be on the right", and where it starts.
fn thing_of<'a>(line: &'a str, words: &[Word<'_>]) -> Option<(usize, &'a str)> {
    let from = words
        .iter()
        .position(|word| matches!(word.lower.as_str(), "the" | "my" | "our"))?;
    let ends = |word: &Word<'_>| {
        is_a_finite_verb(&word.lower)
            || is_place(&word.lower)
            || matches!(
                word.lower.as_str(),
                "from" | "and" | "with" | "so" | "be" | "of" | "for" | "as"
            )
    };
    let count = words[from + 1..].iter().position(ends)?;
    let last = &words[from + count];
    (1..=4)
        .contains(&count)
        .then_some((from, &line[words[from].start..last.end]))
}

/// "Rename it everywhere, no wait, only in the api folder": the correction is in the same sentence.
fn without_the_corrected(text: &str) -> String {
    let words = words_of(text);
    for at in 1..words.len() {
        let paused = |at: usize| {
            words
                .get(at + 1)
                .is_some_and(|next| text[words[at].end..next.start].contains(','))
        };
        if !matches!(
            words[at].lower.as_str(),
            "no" | "sorry" | "wait" | "or" | "actually"
        ) || !paused(at - 1)
        {
            continue;
        }
        let talk = |word: &Word<'_>| {
            matches!(
                word.lower.as_str(),
                "no" | "sorry" | "wait" | "or" | "actually"
            )
        };
        let value = at + words[at..].iter().take_while(|word| talk(word)).count();
        let ends = (value..words.len()).find(|&k| k + 1 == words.len() || paused(k));
        if let Some(last) = ends
            && let Some(made) = corrected(
                text[..words[at - 1].end].trim(),
                &text[words[at].start..words[last].end],
            )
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
    // "With the second one it's cheap, but we have to move everybody": all of it is said of the
    // second one, and "if it's empty, hide the list, and show a hint" of an empty list.
    let framed = opens_with_a_frame(sentence);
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
                let ends_it = words[next..]
                    .iter()
                    .zip(["at", "the", "end"])
                    .filter(|(word, end)| word.lower == *end)
                    .count()
                    == 3;
                next += if ends_it { 3 } else { 0 };
                let after = &rest[words.get(next)?.start..];
                let frame_of_its_own = matches!(words[next].lower.as_str(), "if" | "when");
                // "If it's the search, then wait a moment, and don't search at all": all of it hangs
                // on the search. "The first is 480, the second is 610, and the third is 545" is one
                // row.
                let hangs = words[..at]
                    .iter()
                    .any(|word| matches!(word.lower.as_str(), "if" | "when" | "unless"));
                let of_a_row = words[..at].iter().any(|word| word.lower == "second")
                    && words[next..]
                        .iter()
                        .take(3)
                        .any(|word| word.lower == "third");
                let own = !of_a_row
                    && ((!framed && !hangs) || frame_of_its_own)
                    && (is_order(after)
                        || asks_for_an_action(after)
                        || (matches!(
                            words[next].lower.as_str(),
                            "it" | "i" | "they" | "we" | "the" | "if" | "when"
                        ) && words[next..]
                            .iter()
                            .take(6)
                            .any(|word| is_a_finite_verb(&word.lower))));
                (joins && own && words.len() - at > 4).then_some(word.start)
            });
        let Some(at) = at else { break };
        parts.push(rest[..at].trim_end_matches([' ', ',']));
        rest = &rest[at..];
    }
    parts.push(rest);
    parts
}

/// The sentence starts with what the rest of it is said of: "with B", "if", "for the big ones".
fn opens_with_a_frame(sentence: &str) -> bool {
    lower_words(without_lead_in(sentence, false).1)
        .first()
        .is_some_and(|word| {
            is_place(word)
                || matches!(
                    word.as_str(),
                    "with"
                        | "without"
                        | "if"
                        | "when"
                        | "whenever"
                        | "while"
                        | "once"
                        | "as"
                        | "for"
                        | "from"
                        | "until"
                        | "unless"
                        | "since"
                        | "because"
                        | "during"
                        | "every"
                        | "by"
                )
        })
}

/// Steps the speaker put in order, each on its own line: "first run it, then check it, and then
/// push it", in one sentence or in several.
fn number_steps(lines: Vec<Line>) -> Vec<Line> {
    if lines.iter().any(|line| line.step) {
        return lines;
    }
    let mut out = Vec::with_capacity(lines.len());
    let mut at = 0;
    while at < lines.len() {
        let parts = steps_in(&lines[at].text);
        // "Boil it, then turn it down, then add the salt, right?" asks whether that is the order.
        if !lines[at].text.ends_with('?') && are_to_do(&parts) {
            out.extend(parts.into_iter().map(step));
            at += 1;
        } else if let Some((steps, next)) = steps_from(&lines, at) {
            out.extend(steps.into_iter().map(step));
            at = next;
        } else {
            out.push(lines[at].clone());
            at += 1;
        }
    }
    out
}

/// "It fails, then it passes, then it fails" tells what happened.
fn are_to_do(parts: &[String]) -> bool {
    parts.len() >= 3 && parts.iter().filter(|part| is_order(part)).count() * 2 > parts.len()
}

/// The steps that start with the line at `at` and go on to the last "then", each with what is said
/// about it, and the line after them.
fn steps_from(lines: &[Line], at: usize) -> Option<(Vec<String>, usize)> {
    let text = &lines[at].text;
    let words = lower_words(text);
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    let announced = at > 0 && {
        let before = lower_words(&lines[at - 1].text).join(" ");
        [
            "step by step",
            "the following",
            "in this order",
            "in that order",
        ]
        .iter()
        .any(|order| before.ends_with(order))
    };
    let opens = word(0) == "first"
        || (word(0) == "start" && matches!(word(1), "by" | "with"))
        || (announced && is_order(text));
    if !opens || text.ends_with('?') {
        return None;
    }
    let row = lines[at + 1..]
        .iter()
        .take_while(|line| !line.aside && !line.topic)
        .count();
    let last = (at + 1..=at + row).rev().find(|&k| lines[k].follows)?;
    let mut steps: Vec<String> = Vec::new();
    let mut said_about = 0;
    for (k, line) in lines.iter().enumerate().take(last + 1).skip(at) {
        // "Only if that's fine, open the paint" is a step, "if that fails, stop" is not.
        let on_condition = line.text.starts_with("Only ") && super::check::asks(&line.text);
        let own = on_condition
            || (is_order(&line.text)
                && !super::check::rules_out(&line.text)
                && !super::points::points_back(&line.text));
        match steps.last_mut() {
            Some(step) if k > at && !line.follows && !own => {
                line.add_to(step);
                said_about += 1;
            }
            _ => steps.extend(steps_in(&line.text)),
        }
    }
    if last - at >= 12 || !are_to_do(&steps) {
        return None;
    }
    // "If they fail, stop." goes with "Then run the tests.", and where every step has its own
    // remark ("The old ones don't count."), so does the last.
    let mut next = last + 1;
    while let Some(line) = lines.get(next).filter(|line| {
        let remark = said_about > 1 && !super::check::asks(&line.text) && !line.text.ends_with('?');
        !line.aside
            && !line.topic
            && next < last + 3
            && (super::points::points_back(&line.text) || (next == last + 1 && remark))
    }) {
        line.add_to(steps.last_mut()?);
        next += 1;
    }
    Some((steps, next))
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

pub(super) fn decapitalized(text: &str) -> String {
    let word = text.split_whitespace().next().unwrap_or_default();
    let plain = word.chars().skip(1).all(|c| c.is_lowercase() || c == '\'')
        && crate::common_words::is_common_english_word(&word.to_lowercase());
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if plain && word != "I" => first.to_lowercase().chain(chars).collect(),
        _ => text.to_owned(),
    }
}
