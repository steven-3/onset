//! Lays a dictated mail out as a mail: the greeting on a line of its own, the body in
//! paragraphs, and the sign-off with the name under it. Rules only, so a mail has its shape
//! without a language model, and no word is added: a mail without a greeting gets none.
//!
//! The words before the body and after it never go to a model. It edits the body, and the lines
//! are put around what comes back, so no edit can lose them.

use crate::common_words::is_common_english_word;
use crate::format::ensure_end_punctuation;
use crate::own_name::OwnName;
use crate::smart::{Formatting, looks_english};
use std::ops::Range;

/// A dictation read as a mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Letter {
    /// The greeting. Where nothing is laid out, as it was said, with the space after it.
    greeting: String,
    body: String,
    /// The lines of the sign-off.
    sign_off: Vec<String>,
    /// "P.S. Bring the keys."
    postscript: String,
    /// It is written as a mail. If not, it is the sentences that were said.
    laid_out: bool,
}

/// A body of this many sentences or fewer is one paragraph.
const SHORT: usize = 3;

impl Letter {
    /// Reads `text`, which the Professional rules wrote. In a mail (`to_mail`), a greeting with
    /// more than two sentences after it or a sign-off is enough; anywhere else a letter has both.
    /// `own_name` tells "Thanks, Robin" by Robin from thanks to Robin.
    pub fn read(text: &str, to_mail: bool, own_name: Option<&OwnName>) -> Self {
        let whole = text.trim();
        let (text, postscript) = whole.split_at(postscript_start(whole));
        let text = text.trim_end();
        let words = words(text);
        let greeting = greeting(&words);
        let from = greeting.as_ref().map_or(0, |greeting| greeting.len);
        let sign_off = sign_off(&words, from, greeting.as_ref(), own_name);
        let start = words.get(from).map_or(text.len(), |word| word.at.start);
        let said = &text[start..];
        let laid_out = !said.is_empty()
            && looks_english(text)
            && match (&greeting, &sign_off) {
                (Some(_), Some(end)) => to_mail || end.is_sure(),
                (Some(_), None) => to_mail && sentences(said).len() >= SHORT,
                (None, Some(end)) => to_mail && end.is_sure(),
                (None, None) => false,
            };
        if !laid_out {
            return Self {
                greeting: whole[..start].to_owned(),
                body: whole[start..].to_owned(),
                sign_off: Vec::new(),
                postscript: String::new(),
                laid_out,
            };
        }
        let end = sign_off
            .as_ref()
            .map_or(text.len(), |end| words[end.first].at.start);
        Self {
            greeting: greeting.map(|greeting| greeting.line).unwrap_or_default(),
            body: ensure_end_punctuation(&capitalized(text[start..end].trim()), Formatting::Smart),
            sign_off: sign_off.map(|end| end.lines).unwrap_or_default(),
            postscript: postscript.to_owned(),
            laid_out,
        }
    }

    /// What a model may edit.
    pub fn body(&self) -> &str {
        &self.body
    }

    /// The whole text, with `body` for the words between the greeting and the sign-off.
    pub fn write(&self, body: &str) -> String {
        let body = body.trim();
        if !self.laid_out {
            return format!("{}{body}", self.greeting);
        }
        let mut parts = Vec::new();
        if !self.greeting.is_empty() {
            parts.push(self.greeting.clone());
        }
        if !body.is_empty() {
            parts.push(paragraphs(body));
        }
        if !self.sign_off.is_empty() {
            parts.push(self.sign_off.join("\n"));
        }
        if !self.postscript.is_empty() {
            parts.push(self.postscript.clone());
        }
        parts.join("\n\n")
    }
}

/// Where a "P.S." after the end of the mail starts, or the end of the text.
fn postscript_start(text: &str) -> usize {
    let words = words(text);
    (1..words.len())
        .find(|&at| (words[at].is("P.S") || words[at].is("PS")) && words[at - 1].pauses())
        .map_or(text.len(), |at| words[at].at.start)
}

/// `text`, laid out when it reads as a mail.
pub fn lay_out_letter(text: &str, to_mail: bool, own_name: Option<&OwnName>) -> String {
    let letter = Letter::read(text, to_mail, own_name);
    letter.write(letter.body())
}

/// A word of the text and the marks around it.
struct Word<'a> {
    /// Where the word and its marks stand.
    at: Range<usize>,
    core: &'a str,
    trail: &'a str,
}

impl Word<'_> {
    fn is(&self, word: &str) -> bool {
        self.core.eq_ignore_ascii_case(word)
    }

    fn is_any(&self, words: &[&str]) -> bool {
        words.iter().any(|word| self.is(word))
    }

    fn is_capitalized(&self) -> bool {
        self.core.starts_with(char::is_uppercase)
    }

    /// "Mr." and "Dr.": the mark is part of the word.
    fn is_short_title(&self) -> bool {
        self.trail == "." && self.is_any(&["dr", "jr", "mr", "mrs", "ms", "prof", "sr"])
    }

    fn pauses(&self) -> bool {
        !self.is_short_title()
            && self
                .trail
                .contains([',', '.', '!', '?', ';', ':', '…', '—', '–'])
    }

    fn ends_sentence(&self) -> bool {
        !self.is_short_title() && self.trail.contains(['.', '!', '?', '…'])
    }
}

fn words(text: &str) -> Vec<Word<'_>> {
    let mut out = Vec::with_capacity(text.len() / 5 + 1);
    let mut from = 0;
    for chunk in text.split_inclusive(char::is_whitespace) {
        let raw = chunk.trim_end();
        if !raw.is_empty() {
            // "Hi Dana & Marcus,"
            let core = if raw == "&" {
                raw
            } else {
                raw.trim_matches(|c: char| !c.is_alphanumeric())
            };
            let lead = raw.find(core).unwrap_or(0);
            out.push(Word {
                at: from..from + raw.len(),
                core,
                trail: &raw[lead + core.len()..],
            });
        }
        from += chunk.len();
    }
    out
}

struct Greeting {
    /// How many words it takes.
    len: usize,
    /// "Hi Dana,"
    line: String,
    /// The names in it, in lower case.
    names: Vec<String>,
}

const GROUPS: &[&str] = &[
    "all",
    "both",
    "everybody",
    "everyone",
    "folks",
    "friends",
    "guys",
    "team",
    "there",
    "y'all",
];
const TITLES: &[&str] = &["dr", "miss", "mr", "mrs", "ms", "prof", "professor"];
/// Words that open a sentence and never name someone.
const OPENERS: &[&str] = &[
    "a",
    "after",
    "all",
    "an",
    "any",
    "are",
    "as",
    "at",
    "attached",
    "can",
    "checking",
    "could",
    "did",
    "do",
    "following",
    "for",
    "from",
    "got",
    "great",
    "have",
    "he",
    "here",
    "here's",
    "hope",
    "hoping",
    "how",
    "i",
    "i'd",
    "i'll",
    "i'm",
    "i've",
    "if",
    "in",
    "is",
    "it",
    "it's",
    "just",
    "let",
    "let's",
    "my",
    "no",
    "on",
    "our",
    "please",
    "quick",
    "she",
    "so",
    "sorry",
    "thank",
    "thanks",
    "that",
    "the",
    "there",
    "these",
    "they",
    "this",
    "wanted",
    "we",
    "we'd",
    "we'll",
    "we're",
    "we've",
    "what",
    "when",
    "where",
    "who",
    "why",
    "will",
    "would",
    "yes",
    "you",
    "your",
];

/// Verbs that may have the name before them as their subject.
const VERBS: &[&str] = &[
    "are", "can", "could", "did", "had", "has", "have", "is", "may", "might", "should", "was",
    "were", "will", "would",
];
const SUBJECTS: &[&str] = &[
    "a",
    "an",
    "any",
    "anyone",
    "everybody",
    "everyone",
    "he",
    "her",
    "his",
    "i",
    "it",
    "my",
    "our",
    "she",
    "someone",
    "that",
    "the",
    "their",
    "there",
    "these",
    "they",
    "this",
    "those",
    "we",
    "you",
    "your",
];

fn lower(word: &str) -> String {
    word.replace('’', "'").to_lowercase()
}

/// `word` names someone: a capital, letters only, and no word that opens a sentence.
fn is_name(word: &Word<'_>) -> bool {
    word.is_capitalized()
        && word
            .core
            .chars()
            .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’' | '.'))
        && !OPENERS.contains(&lower(word.core).as_str())
}

/// "Hi Dana,", "Good morning everyone.", "Dear Mr. Whitlock," or "Hey," at the start.
fn greeting(words: &[Word<'_>]) -> Option<Greeting> {
    let first = words.first()?;
    let second = words.get(1);
    if first.is("to")
        && ["whom", "it", "may", "concern"]
            .iter()
            .enumerate()
            .all(|(k, said)| words.get(k + 1).is_some_and(|word| word.is(said)))
        && words[4].pauses()
    {
        return Some(line_of(words, 5, Vec::new()));
    }
    let mut at = if first.is_any(&["hi", "hey", "hello", "dear", "greetings"]) {
        1
    } else if first.is("good")
        && first.trail.is_empty()
        && second.is_some_and(|word| word.is_any(&["morning", "afternoon", "evening"]))
    {
        2
    } else {
        return None;
    };
    let formal = first.is("dear");
    let mut names = Vec::new();
    // "Hi, Dana, we" greets Dana; "Hello, Dana wrote to me" does not.
    let last = &words[at - 1];
    if last.ends_sentence()
        || (last.pauses()
            && !words
                .get(at)
                .is_some_and(|word| is_name(word) && word.trail.starts_with(',')))
    {
        return (!formal && !last.trail.contains('?')).then(|| line_of(words, at, names));
    }
    // "Dear hiring manager,": whoever it is, up to the pause.
    if formal && let Some(end) = (at..words.len().min(at + 4)).find(|&k| words[k].pauses()) {
        let title = |k: usize| TITLES.contains(&lower(words[k].core).as_str());
        if !title(end) && words[end].trail.starts_with([',', '.', ':']) {
            names.extend(words[at..=end].iter().map(|word| lower(word.core)));
            return Some(line_of(words, end + 1, names));
        }
    }
    let from = at;
    while at < words.len().min(from + 8) {
        let word = &words[at];
        let said = lower(word.core);
        let title = TITLES.contains(&said.as_str());
        let group = GROUPS.contains(&said.as_str());
        let again = said == "again" && at == from;
        let after_name = at > from;
        let joins = matches!(said.as_str(), "and" | "&")
            && after_name
            && words.get(at + 1).is_some_and(is_name)
            && word.trail.is_empty();
        // "Hi Dana Great news": an ordinary word with no pause after it opens the first sentence.
        let named = (is_name(word)
            || (!after_name
                && word.is_capitalized()
                && said.len() > 2
                && word.trail.starts_with(',')))
            && (!after_name
                || word.pauses()
                || words[at - 1].is_any(&["and", "&"])
                || TITLES.contains(&lower(words[at - 1].core).as_str())
                || !is_common_english_word(&said));
        // "hey dana, we": a name the recognizer does not know as one.
        let unknown = !after_name
            && word.trail.starts_with(',')
            && word.core.chars().all(char::is_alphabetic)
            && said.len() > 2
            && !crate::smart::is_spoken_english_word(&said)
            && !is_common_english_word(&said);
        if !(title || group || again || joins || named || unknown) {
            break;
        }
        if !joins && !again && !group && !title {
            names.push(said);
        }
        at += 1;
        let pause = !title && word.pauses();
        // "Hi Dana, Marcus, and Lee,": the names go on.
        let more = word.trail == ","
            && words.get(at).is_some_and(|next| {
                (is_name(next) && next.trail == "," && !next.is("and"))
                    || (next.is("and")
                        && words
                            .get(at + 1)
                            .is_some_and(|name| is_name(name) && name.pauses()))
            });
        if pause && !more {
            break;
        }
    }
    let end = words.get(at.checked_sub(1)?)?;
    // "Hi Dana I wanted to ask" greets; "Hello Dana wrote to me" does not.
    let opens = |next: &Word<'_>| {
        next.is_capitalized() || end.is_any(GROUPS) || OPENERS.contains(&lower(next.core).as_str())
    };
    if !end.pauses() && !words.get(at).is_none_or(opens) {
        return None;
    }
    // "Hi Dana and Marcus are coming", but "Hi Dana are you coming". "Hi there is a leak" may
    // greet no one.
    if let (false, Some(next)) = (end.pauses(), words.get(at))
        && (VERBS.contains(&lower(next.core).as_str()) || lower(next.core).ends_with("n't"))
        && !words.get(at + 1).is_some_and(|subject| {
            if end.is("there") {
                subject.is_any(&["i", "we", "you"])
            } else {
                subject.is_any(SUBJECTS) || subject.is_capitalized()
            }
        })
    {
        return None;
    }
    (at > from && !end.trail.contains('?') && !end.is_any(&["and", "&"]))
        .then(|| line_of(words, at, names))
}

fn line_of(words: &[Word<'_>], len: usize, names: Vec<String>) -> Greeting {
    let mut line = String::new();
    for (k, word) in words[..len].iter().enumerate() {
        if k > 0 {
            line.push(' ');
        }
        if k == 0 {
            line.push_str(&capitalized(word.core));
        } else if word.is("and") {
            line.push_str("and");
        } else {
            line.push_str(word.core);
        }
        let title = TITLES.contains(&lower(word.core).as_str());
        if k + 1 == len {
            line.push(',');
        } else if title && word.trail.starts_with('.') {
            line.push('.');
        } else if k > 0 && word.trail.starts_with(',') {
            line.push(',');
        }
    }
    Greeting { len, line, names }
}

struct SignOff {
    /// The index of its first word.
    first: usize,
    /// "Best," and "Robin".
    lines: Vec<String>,
    named: bool,
    /// "Thanks" may also just thank someone.
    thanks: bool,
}

impl SignOff {
    fn is_sure(&self) -> bool {
        self.named || !self.thanks
    }
}

/// Longest first, so that "best regards" is not read as "regards".
const THANKS: &[&str] = &[
    "thank you very much",
    "thank you in advance",
    "thank you so much",
    "thanks in advance",
    "thanks very much",
    "thanks so much",
    "thank you again",
    "thanks again",
    "many thanks",
    "thanks a lot",
    "thank you",
    "thanks",
];
const FAREWELLS: &[&str] = &[
    "thanks and best regards",
    "thanks and kind regards",
    "thanks and regards",
    "thanks and best",
    "have a great weekend",
    "have a good weekend",
    "have a great day",
    "have a good one",
    "have a good day",
    "with best regards",
    "with kind regards",
    "with warm regards",
    "yours faithfully",
    "sincerely yours",
    "warmest regards",
    "yours sincerely",
    "kindest regards",
    "lots of love",
    "best regards",
    "best wishes",
    "kind regards",
    "warm regards",
    "all the best",
    "see you soon",
    "yours truly",
    "all my best",
    "speak soon",
    "talk soon",
    "take care",
    "with love",
    "my best",
    "respectfully",
    "sincerely",
    "cordially",
    "regards",
    "warmly",
    "cheers",
    "yours",
    "best",
    "love",
];
const HESITATIONS: &[&str] = &["um", "uh", "er", "erm", "hmm", "ah"];

/// The words after one of these belong to it: "at the Best Western", "is called Cheers".
const LEANS_ON: &[&str] = &[
    "a", "about", "am", "an", "and", "are", "as", "at", "be", "been", "being", "by", "called",
    "for", "from", "her", "his", "in", "into", "is", "its", "like", "my", "named", "near", "of",
    "on", "or", "our", "say", "saying", "says", "than", "that", "the", "their", "this", "to",
    "was", "watch", "watched", "were", "with", "your",
];
/// Ordinary words that are first names too.
const WORDS_AND_NAMES: &[&str] = &[
    "amber", "art", "baker", "bill", "chase", "cook", "dawn", "dean", "drew", "faith", "frank",
    "gene", "grace", "guy", "holly", "hope", "hunter", "jack", "jean", "joy", "lance", "lily",
    "mark", "mason", "max", "may", "miles", "nick", "pat", "penny", "pierce", "ray", "rob",
    "robin", "rose", "ruby", "sandy", "sky", "sue", "violet", "wade", "will",
];

/// The sign-off phrase that starts at word `at`: how many words it takes, and whether it thanks.
fn farewell(words: &[Word<'_>], at: usize) -> Option<(usize, bool)> {
    let matches = |phrase: &str| {
        let mut said = 0;
        let whole = phrase.split(' ').enumerate().all(|(k, part)| {
            said = k + 1;
            words.get(at + k).is_some_and(|word| word.is(part))
        });
        let joined = whole
            && words[at..at + said - 1]
                .iter()
                .all(|word| word.trail.is_empty());
        joined.then_some(said)
    };
    let find = |list: &[&str]| list.iter().find_map(|phrase| matches(phrase));
    find(FAREWELLS)
        .map(|len| (len, false))
        .or_else(|| find(THANKS).map(|len| (len, true)))
}

/// Where the sign-off at the end of `words` starts, how long its phrase is, whether it thanks,
/// and where the name after it starts. No word before `from` is part of it.
fn find_sign_off(words: &[Word<'_>], from: usize) -> Option<(usize, usize, bool, usize)> {
    // The phrase and a name with a company after it.
    let earliest = words.len().saturating_sub(10).max(from);
    let mut first = earliest;
    let mut found: Option<(usize, usize, bool, usize)> = None;
    while first < words.len() {
        let Some((len, thanks)) = farewell(words, first) else {
            first += 1;
            continue;
        };
        let before = first.checked_sub(1).map(|at| &words[at]);
        let mut name = first + len;
        while words.get(name).is_some_and(|word| word.is_any(HESITATIONS)) {
            name += 1;
        }
        let paused_after = words[first..name].iter().any(Word::pauses);
        // "Best" and "Love" open the names of shops and films too: "from Best Buy".
        let one_word = len == 1 && !thanks;
        // Speech the recognizer wrote without a mark: "by noon thank you Lena".
        let unmarked = !one_word && !words[..first].iter().any(Word::pauses);
        let paused = before.is_none_or(|word| word.pauses() || word.is_any(HESITATIONS));
        let capital = words[first].is_capitalized()
            && (!one_word || (name < words.len() && words[name - 1].trail.contains(',')));
        let leans = words[..first]
            .iter()
            .rfind(|word| !word.is_any(HESITATIONS))
            .is_some_and(|word| !word.pauses() && word.is_any(LEANS_ON));
        let is_a_thing = one_word
            && !paused_after
            && words.get(name).is_some_and(|word| {
                let said = lower(word.core);
                crate::learn::is_ordinary(&said) && !WORDS_AND_NAMES.contains(&said.as_str())
            });
        let opens = (paused || capital || unmarked) && !leans && !is_a_thing;
        // The last one counts: "Thanks. Best, Robin."
        if opens
            && is_signature(&words[name..], words[name - 1].pauses(), thanks)
            && (name < words.len() || found.is_none())
        {
            found = Some((first, len, thanks, name));
        }
        first += len;
    }
    found
}

/// The words after a sign-off phrase are nothing, or the name of who writes.
fn is_signature(words: &[Word<'_>], paused: bool, thanks: bool) -> bool {
    let Some(first) = words.first() else {
        return true;
    };
    let particle = |word: &Word<'_>| word.is_any(&["and", "de", "la", "van", "von", "der", "del"]);
    let initial = |word: &Word<'_>| word.core.len() == 1 && word.is_capitalized();
    let name_len = words
        .iter()
        .position(|word| word.trail.contains(',') || (word.pauses() && !initial(word)))
        .map_or(words.len(), |at| at + 1);
    let lone_lower = words.len() == 1
        && paused
        && !thanks
        && first.core.len() > 2
        && first.core.chars().all(char::is_alphabetic)
        && !is_common_english_word(&lower(first.core));
    let is_name = |word: &Word<'_>| {
        is_name(word)
            || (word.is_capitalized() && WORDS_AND_NAMES.contains(&lower(word.core).as_str()))
    };
    let named = name_len <= 3
        && !first.is_any(GROUPS)
        && words[..name_len]
            .iter()
            .enumerate()
            .all(|(k, word)| is_name(word) || initial(word) || (k > 0 && particle(word)));
    // "Robin Hale, Blue Harbor Bakery."
    let rest = &words[name_len..];
    let titled = rest.len() <= 5
        && rest
            .iter()
            .enumerate()
            .all(|(k, word)| k + 1 == rest.len() || word.trail.is_empty())
        && rest.first().is_none_or(Word::is_capitalized);
    (named && titled || lone_lower)
        && words[..name_len.min(words.len() - 1)]
            .iter()
            .all(|word| !word.ends_sentence() || initial(word))
}

fn sign_off(
    words: &[Word<'_>],
    from: usize,
    greeting: Option<&Greeting>,
    own_name: Option<&OwnName>,
) -> Option<SignOff> {
    let Some((first, len, thanks, name)) = find_sign_off(words, from) else {
        return signed_alone(words, from, greeting, own_name);
    };
    let signed = &words[name..];
    let before = first.checked_sub(1).map(|at| &words[at]);
    if signed.is_empty() {
        // "Thanks." alone, and "Have a good weekend." only says so.
        if first == from && greeting.is_none()
            || !before.is_some_and(Word::ends_sentence)
            || words[first].is("have")
        {
            return None;
        }
    } else if thanks {
        // "Hi Paul, no problem. Thanks, Paul." thanks Paul. Without a greeting nobody can tell.
        let said = lower(signed[0].core);
        if greeting.is_none_or(|greeting| greeting.names.contains(&said))
            && !own_name.is_some_and(|name| name.is(signed[0].core))
        {
            return None;
        }
    }
    let phrase: Vec<&str> = words[first..first + len].iter().map(|w| w.core).collect();
    let mut lines = vec![format!("{},", capitalized(&phrase.join(" ")))];
    let mut line = String::new();
    for (k, word) in signed.iter().enumerate() {
        if !line.is_empty() {
            line.push(' ');
        }
        if k == 0 {
            line.push_str(&capitalized(word.core));
        } else {
            line.push_str(word.core);
        }
        if word.is_short_title() || (word.core.len() == 1 && word.trail.starts_with('.')) {
            line.push('.');
        }
        if word.trail.contains(',') {
            lines.push(std::mem::take(&mut line));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    Some(SignOff {
        first,
        named: !signed.is_empty(),
        lines,
        thanks,
    })
}

/// "See you then. Robin." and "Thanks for all your help, Robin.": the name without a sign-off
/// phrase, where it is the name on the account or cannot be who the mail goes to.
fn signed_alone(
    words: &[Word<'_>],
    from: usize,
    greeting: Option<&Greeting>,
    own_name: Option<&OwnName>,
) -> Option<SignOff> {
    let at = words.len().checked_sub(1).filter(|&at| at > from)?;
    let (name, before) = (&words[at], &words[at - 1]);
    let said = lower(name.core);
    let own = own_name.is_some_and(|own| own.is(name.core));
    let other = greeting.is_some_and(|greeting| !greeting.names.contains(&said))
        && is_name(name)
        && !GROUPS.contains(&said.as_str())
        && !crate::learn::is_ordinary(&said);
    if !(own || other) || name.trail.contains(['?', ',']) {
        return None;
    }
    let mut first = at;
    let mut lines = vec![name.core.to_owned()];
    if before.trail == "," {
        first = words[..at]
            .iter()
            .rposition(Word::ends_sentence)
            .map_or(from, |end| end + 1)
            .max(from);
        let closes =
            words[first].is_any(&["have", "hope", "looking", "see", "talk", "thank", "thanks"]);
        if !closes || at - first > 12 || words[first..at - 1].iter().any(Word::pauses) {
            return None;
        }
        let said: Vec<&str> = words[first..at].iter().map(|word| word.core).collect();
        lines.insert(0, format!("{},", capitalized(&said.join(" "))));
    } else if !before.ends_sentence() {
        return None;
    }
    Some(SignOff {
        first,
        lines,
        named: true,
        thanks: false,
    })
}

/// Where the name of who writes stands at the end of `text`: in a sign-off, or alone. It is not
/// the name the greeting has, unless the sign-off can only be the writer's. "Thanks, Dana" with
/// no greeting signs a mail (`to_mail`), and thanks Dana anywhere else.
pub(crate) fn signed_name(text: &str, to_mail: bool) -> Option<Range<usize>> {
    let text = text[..postscript_start(text)].trim_end();
    let words = words(text);
    let greeting = greeting(&words);
    let last = words.len().checked_sub(1).filter(|&at| at > 0)?;
    let (at, sure) = match find_sign_off(&words, 0) {
        Some((_, _, thanks, name)) => {
            if thanks && greeting.is_none() && !to_mail && name == last {
                return None;
            }
            (name, !thanks)
        }
        // "That works for me, Dana" speaks to Dana. Without a sign-off the name is a sentence of
        // its own, or stands after closing words in a mail to someone else.
        None => {
            let alone = words[last].is_capitalized() && words[last - 1].ends_sentence();
            let from = greeting.as_ref().map_or(0, |greeting| greeting.len);
            if !alone && signed_alone(&words, from, greeting.as_ref(), None).is_none() {
                return None;
            }
            (last, false)
        }
    };
    let name = words.get(at)?;
    let greeted = greeting.is_some_and(|greeting| greeting.names.contains(&lower(name.core)));
    let ends = at > 0 && words[at - 1].pauses();
    (sure || (ends && !greeted)).then_some(name.at.start..text.len())
}

/// Where a named sign-off at the end of `text` starts, or the end of the text.
pub(crate) fn sign_off_start(text: &str) -> usize {
    let words = words(text);
    find_sign_off(&words, 1)
        .filter(|&(_, _, _, name)| name < words.len())
        .map_or(text.len(), |(first, ..)| words[first].at.start)
}

fn capitalized(text: &str) -> String {
    crate::accept::capitalized(text)
}

/// The body in paragraphs. Breaks the speaker asked for stay as they are, and a list stays with
/// the sentence that announces it.
fn paragraphs(body: &str) -> String {
    if !body.contains('\n') {
        return prose(body);
    }
    let is_item = |line: &str| {
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        digits > 0 && line[digits..].starts_with(". ") || line.starts_with("- ")
    };
    if !body.lines().any(is_item) {
        return body.to_owned();
    }
    body.split("\n\n")
        .map(|block| match block.split_once('\n') {
            Some((intro, rest)) if !is_item(intro) => format!("{}\n{rest}", prose(intro)),
            Some(_) => block.to_owned(),
            None => prose(block),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Written with a full stop that may end no sentence. A paragraph never starts after one.
const ABBREVIATIONS: &[&str] = &[
    "a.m", "approx", "ave", "co", "dept", "e.g", "etc", "ft", "i.e", "inc", "ltd", "mt", "p.m",
    "st", "vs",
];

/// The sentences of a line. A full stop after a title or an initial ends none, and closing
/// quotation marks belong to the sentence before them.
fn sentences(text: &str) -> Vec<&str> {
    let words = words(text);
    let mut out = Vec::new();
    let mut from = 0;
    for (at, word) in words.iter().enumerate() {
        let title = word.trail == "."
            && (TITLES.contains(&lower(word.core).as_str())
                || (word.core.len() == 1 && word.is_capitalized() && !word.is("I"))
                || word.is_any(ABBREVIATIONS)
                || (word.is("no")
                    && words
                        .get(at + 1)
                        .is_some_and(|next| next.core.starts_with(|c: char| c.is_ascii_digit()))));
        if at + 1 == words.len() || (word.ends_sentence() && !title) {
            out.push(&text[from..word.at.end]);
            from = words.get(at + 1).map_or(text.len(), |next| next.at.start);
        }
    }
    out
}

/// Sentences on one line, with an empty line where the subject changes.
fn prose(text: &str) -> String {
    let sentences = sentences(text);
    if sentences.len() <= SHORT {
        return text.to_owned();
    }
    let heads: Vec<Vec<String>> = sentences.iter().map(|s| head(s)).collect();
    let closing = closing_from(&heads);
    let mut out = String::with_capacity(text.len() + 16);
    // How many sentences the paragraph has.
    let mut held = 0;
    for (at, sentence) in sentences.iter().enumerate() {
        let breaks = at > 0
            && (at == closing
                || (at == 1 && is_courtesy(&heads[0]))
                || changes_the_subject(&heads[at], held)
                || (held > SHORT
                    && at + 1 < closing
                    && !changes_the_subject(&heads[at + 1], held)
                    && !leans_on_the_last(&heads[at])
                    && !shares_a_word(sentences[at - 1], sentence)));
        if breaks {
            out.push_str("\n\n");
            held = 0;
        } else if at > 0 {
            out.push(' ');
        }
        out.push_str(sentence);
        held += 1;
    }
    out
}

/// The first words of a sentence in lower case, without the "oh" or "and" it starts with.
fn head(sentence: &str) -> Vec<String> {
    let mut head: Vec<String> = sentence
        .split_whitespace()
        .take(8)
        .map(|word| lower(word.trim_matches(|c: char| !c.is_alphanumeric())))
        .collect();
    while head.len() > 1 && matches!(head[0].as_str(), "oh" | "and" | "okay" | "ok") {
        head.remove(0);
    }
    head
}

fn starts_with(head: &[String], phrase: &str) -> bool {
    let mut words = head.iter();
    phrase
        .split(' ')
        .all(|part| words.next().is_some_and(|word| word == part))
}

const NEW_SUBJECT: &[&str] = &[
    "another question",
    "another thing",
    "as far as",
    "as for",
    "by the way",
    "in addition",
    "in other news",
    "last thing",
    "moving on",
    "on a different note",
    "on a separate note",
    "on a side note",
    "on another note",
    "one last thing",
    "one more thing",
    "one other thing",
    "regarding",
    "separately",
    "speaking of",
    "the other thing",
    "when it comes to",
    "with regard to",
    "with regards to",
];

fn changes_the_subject(head: &[String], held: usize) -> bool {
    NEW_SUBJECT.iter().any(|cue| starts_with(head, cue))
        || (starts_with(head, "on the") && head.iter().skip(3).take(3).any(|word| word == "side"))
        || (held > 1
            && head.len() > 3
            && matches!(
                head.first().map(String::as_str),
                Some("also" | "additionally" | "finally" | "lastly" | "meanwhile")
            ))
}

/// "I hope you're doing well."
fn is_courtesy(head: &[String]) -> bool {
    [
        "i hope",
        "hope you",
        "hope this",
        "hope all",
        "hope everything",
        "how are you",
        "how have you been",
    ]
    .iter()
    .any(|cue| starts_with(head, cue))
}

const CLOSING: &[&str] = &[
    "any questions",
    "don't hesitate",
    "feel free to call",
    "feel free to contact",
    "feel free to email",
    "feel free to reach",
    "feel free to text",
    "happy to",
    "have a good",
    "have a great",
    "have a nice",
    "hope to",
    "i appreciate",
    "i hope to",
    "i look forward",
    "i'm looking forward",
    "if you have any",
    "if you need anything",
    "just let me know",
    "let me know",
    "let us know",
    "looking forward",
    "please don't hesitate",
    "please feel free",
    "please let me",
    "please let us",
    "please reach out",
    "see you",
    "talk to you",
    "tell me what",
    "tell me when",
    "tell me which",
    "thank you",
    "thanks",
    "we look forward",
];

/// The index of the sentence that starts the closing words: the last one, or the last two.
fn closing_from(heads: &[Vec<String>]) -> usize {
    let closes = |head: &Vec<String>| CLOSING.iter().any(|cue| starts_with(head, cue));
    heads.len()
        - heads
            .iter()
            .rev()
            .take(2)
            .take_while(|head| closes(head))
            .count()
}

/// A sentence that goes on about the one before: "It says", "They want", "But", "I started on it".
fn leans_on_the_last(head: &[String]) -> bool {
    let first = head.first().map_or("", String::as_str);
    let first = first.split('\'').next().unwrap_or(first);
    matches!(
        first,
        "but"
            | "because"
            | "he"
            | "her"
            | "his"
            | "if"
            | "it"
            | "its"
            | "or"
            | "she"
            | "so"
            | "that"
            | "their"
            | "then"
            | "there"
            | "these"
            | "they"
            | "this"
            | "those"
            | "which"
    ) || head.get(1).is_some_and(|word| word == "just")
        || head
            .iter()
            .take(5)
            .any(|word| matches!(word.as_str(), "it" | "it's" | "them"))
}

/// Both sentences name the same thing.
fn shares_a_word(one: &str, other: &str) -> bool {
    let stems = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|word| word.len() > 3)
            .map(lower)
            .filter(|word| !COMMON_IN_MAILS.contains(&word.as_str()))
            .map(|word| word.chars().take(5).collect())
            .collect()
    };
    let one = stems(one);
    stems(other).iter().any(|word| one.contains(word))
}

/// Longer words that say nothing of the subject.
const COMMON_IN_MAILS: &[&str] = &[
    "about", "also", "been", "could", "from", "have", "here", "into", "just", "like", "much",
    "need", "really", "should", "some", "that", "them", "then", "there", "they", "this", "very",
    "want", "were", "what", "when", "which", "will", "with", "would", "your",
];
