//! Smart formatting writes spoken lists, numbers, formatting commands and spelled-out words
//! the way the speaker meant them. Every rule decides without a model, so Clean mode gets it
//! at no cost, and every rule leaves the text alone when its cue is ambiguous: a wrong change
//! costs the speaker more than a missed one.

mod code;
mod commands;
mod counts;
mod cues;
mod english;
mod halves;
mod lists;
mod names;
mod numbers;
mod runs;
mod sound_alikes;
mod spelling;
pub(crate) mod words;

use crate::known_names::write_names;
use crate::vocab::VocabMatcher;
pub(crate) use code::{is_code, keeps_its_case, place_of};
pub(crate) use counts::Figures;
use cues::{Cues, cues};
pub(crate) use english::{is_foreign_word, is_spoken_english_word, looks_english};
use inflect_core::CodePlace;
use std::borrow::Cow;

/// How much the rules do with what the speaker dictated.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Formatting {
    /// The vocabulary, and the mode's spacing, sentence capitals and end mark. For a dictation in
    /// another language than English, where "um" and "er" are words.
    Foreign,
    /// Filler removal, vocabulary and the mode's spacing, capitals and punctuation.
    Plain,
    /// Plain, plus lists, numbers, formatting commands and spelled-out words.
    #[default]
    Smart,
}

impl Formatting {
    /// The formatting for a dictation in `language`, a tag such as `en-US`. No language means
    /// nobody said, and then the rules guess from the words.
    pub fn for_language(smart_formatting: bool, language: Option<&str>) -> Self {
        let english = language.is_none_or(|lang| {
            lang.get(..2)
                .is_some_and(|code| code.eq_ignore_ascii_case("en"))
        });
        if !english {
            Self::Foreign
        } else if smart_formatting {
            Self::Smart
        } else {
            Self::Plain
        }
    }
}

/// A rule: its name, the cue words it reads, and a function that returns the rewritten text,
/// or nothing when it found no cue.
type Rule = (&'static str, Cues, fn(&str, Figures) -> Option<String>);

/// The rules that run after filler removal and vocabulary, in order.
const SHAPERS: &[Rule] = &[
    ("breaks", Cues::BREAKS, |text, _| {
        commands::format_breaks(text)
    }),
    ("quotes", Cues::QUOTES, |text, _| {
        commands::format_quotes(text)
    }),
    // Before the numbers, whose figures depend on what is a list.
    ("lists", Cues::LISTS, |text, _| lists::format_lists(text)),
    ("numbers", Cues::NUMBERS, numbers::format_numbers),
];

/// The formatting a dictation gets. The rules read English cues, so a dictation that does not
/// read as English gets plain formatting. Decided once, on the transcript.
pub(crate) fn for_text(text: &str, formatting: Formatting) -> Formatting {
    if formatting == Formatting::Smart && !english::looks_english(text) {
        Formatting::Plain
    } else {
        formatting
    }
}

/// Whether a dictation reads as another language than English. See [`english::looks_foreign`].
pub(crate) fn looks_foreign(text: &str) -> bool {
    english::looks_foreign(text)
}

/// Code said out loud, as code, or nothing when there is none: "config dot py". Decided on the
/// transcript as heard, since every other rule reads words and may take "dash dash" for a stutter.
pub(crate) fn write_code(text: &str, formatting: Formatting, place: CodePlace) -> Option<String> {
    (formatting == Formatting::Smart && cues(text).has(Cues::CODE) && !looks_foreign(text))
        .then(|| code::write(text, place))
        .flatten()
}

/// The command a dictation into a terminal or a coding assistant is from its first word to its
/// last. It is typed as it is, so no other rule may change it.
pub(crate) fn command_line(text: &str, formatting: Formatting, place: CodePlace) -> Option<String> {
    (formatting == Formatting::Smart)
        .then(|| code::command_line(text, place))
        .flatten()
}

/// What the rules before filler removal made of the transcript: the text, and the words the
/// speaker spelled out, in lower case, which the vocabulary must keep.
pub(crate) struct Respelled<'a> {
    pub text: Cow<'a, str>,
    pub spelled: Vec<String>,
}

/// Puts right what the recognizer wrote in pieces or for another word, whatever the formatting:
/// product names ("post hog"), numbers with their unit ("$14 50 cents"), hundreds ("two fifty
/// five") and words that sound like the one meant ("we cell shoes", "push the comet"), but none
/// the vocabulary reads. Runs before the vocabulary, which may overrule a name.
pub(crate) fn repair<'a>(
    text: &'a str,
    vocabulary: &VocabMatcher,
    place: CodePlace,
    fired: &mut Vec<&'static str>,
) -> Cow<'a, str> {
    let found = cues(text);
    let mut out = Cow::Borrowed(text);
    let english = looks_english(text);
    if english
        && found.has(Cues::NAMES)
        && let Some(changed) = names::fix_names(&out)
    {
        out = Cow::Owned(changed);
    }
    // A sentence full of names holds few English words: "Generate the drizzle migration".
    if (english || !looks_foreign(text))
        && let Some(changed) = write_names(&out, vocabulary)
    {
        out = Cow::Owned(changed);
    }
    if !english {
        return out;
    }
    // Digits beside a number word.
    if found.has(Cues::DIGITS)
        && found.has(Cues::NUMBERS)
        && let Some(changed) = halves::join_halves(&out)
    {
        fired.push("halves");
        out = Cow::Owned(changed);
    }
    if (found.has(Cues::UNITS) || found.has(Cues::DIGITS))
        && let Some(changed) = numbers::join_units(&out)
    {
        out = Cow::Owned(changed);
    }
    if let Some(changed) = sound_alikes::right_words(&out, place, |word| vocabulary.reads(word)) {
        out = Cow::Owned(changed);
    }
    out
}

/// Applies the rules that must read the transcript before filler removal, which takes the
/// doubled letters of a spelling ("S E E K") and the doubled number of a year ("twenty twenty
/// four") for a stutter: spelled words, the pause after a list marker, a list item said again,
/// codes and phone numbers, then spoken years.
pub(crate) fn respell<'a>(
    text: &'a str,
    formatting: Formatting,
    fired: &mut Vec<&'static str>,
) -> Respelled<'a> {
    let mut spelled = Vec::new();
    if formatting != Formatting::Smart {
        return Respelled {
            text: Cow::Borrowed(text),
            spelled,
        };
    }
    let found = cues(text);
    let mut text = Cow::Borrowed(text);
    if found.has(Cues::SPELLING)
        && let Some(respelled) = spelling::respell(&text)
    {
        fired.push("spelling");
        spelled = respelled.words;
        text = Cow::Owned(respelled.text);
    }
    if found.has(Cues::LISTS)
        && let Some(changed) = lists::keep_marker_pauses(&text)
    {
        fired.push("lists");
        text = Cow::Owned(changed);
    }
    if found.has(Cues::LISTS)
        && let Some(changed) = lists::drop_corrected(&text)
    {
        fired.push("lists");
        text = Cow::Owned(changed);
    }
    if found.has(Cues::RUNS)
        && let Some(changed) = runs::join_runs(&text)
    {
        fired.push("runs");
        text = Cow::Owned(changed);
    }
    if found.has(Cues::YEARS)
        && let Some(changed) = numbers::format_spoken_years(&text)
    {
        fired.push("years");
        text = Cow::Owned(changed);
    }
    Respelled { text, spelled }
}

/// The words the speaker spelled out right after saying them: what was said, and what they
/// spelled.
pub(crate) fn spelled_words(text: &str) -> Vec<(String, String)> {
    if !looks_english(text) || !cues(text).has(Cues::SPELLING) {
        return Vec::new();
    }
    spelling::respell(text).map_or_else(Vec::new, |found| found.pairs)
}

/// Applies the spoken formatting commands, numbers and lists.
pub(crate) fn shape<'a>(
    text: &'a str,
    formatting: Formatting,
    figures: Figures,
    fired: &mut Vec<&'static str>,
) -> Cow<'a, str> {
    run(text, formatting, figures, SHAPERS, fired)
}

/// Applies the shaping rules for a language model to rewrite: as [`shape`], with every list
/// item ended with a full stop when `end_items` says the rewrite ends them so.
pub(crate) fn shape_for_model(
    text: &str,
    formatting: Formatting,
    figures: Figures,
    end_items: bool,
) -> Cow<'_, str> {
    let mut fired = Vec::new();
    let shaped = shape(text, formatting, figures, &mut fired);
    if end_items && fired.contains(&"lists") {
        Cow::Owned(lists::end_items(&shaped))
    } else {
        shaped
    }
}

/// Runs `rules` in order and appends the name of each one that changed the text to `fired`.
fn run<'a>(
    text: &'a str,
    formatting: Formatting,
    figures: Figures,
    rules: &[Rule],
    fired: &mut Vec<&'static str>,
) -> Cow<'a, str> {
    if formatting != Formatting::Smart {
        return Cow::Borrowed(text);
    }
    // The rules make no cue word another rule reads, so the cues of the input hold for all.
    let found = cues(text);
    let mut text = Cow::Borrowed(text);
    for (name, cue, rule) in rules {
        if found.has(*cue)
            && let Some(changed) = rule(&text, figures)
            && changed != *text
        {
            fired.push(name);
            text = Cow::Owned(changed);
        }
    }
    text
}
