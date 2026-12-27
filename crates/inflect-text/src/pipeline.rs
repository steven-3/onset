use crate::accept::cut_spoken_fluff;
use crate::fillers::{Depth, from_speech, without_what_was_taken_back};
use crate::format::format_for;
use crate::request::PromptDraft;
use crate::run_ons::end_run_ons;
use crate::said_words::quote_said_words;
use crate::smart::{self, Figures, Formatting};
use crate::vocab::{VocabMatchResult, VocabMatcher};
use inflect_core::{CodePlace, Mode, ModeKind, Result, VocabEntry, VocabId};
use std::borrow::Cow;

/// The words of a dictation, as far as they are known.
#[derive(Debug, Clone, Copy)]
pub enum Spoken<'a> {
    /// As the recognizer heard them. The rules leave out what the speaker took back.
    Heard(&'a str),
    /// As they were meant: a language model has left that out already. What still reads like a
    /// correction is none.
    Meant(&'a str),
}

impl<'a> Spoken<'a> {
    pub fn text(self) -> &'a str {
        match self {
            Self::Heard(text) | Self::Meant(text) => text,
        }
    }

    /// The same, with `text` in place of its own.
    pub fn with<'b>(self, text: &'b str) -> Spoken<'b> {
        match self {
            Self::Heard(_) => Spoken::Heard(text),
            Self::Meant(_) => Spoken::Meant(text),
        }
    }

    fn without_what_was_taken_back(self) -> Cow<'a, str> {
        match self {
            Self::Heard(text) => without_what_was_taken_back(text),
            Self::Meant(text) => Cow::Borrowed(text),
        }
    }
}

impl<'a> From<&'a str> for Spoken<'a> {
    fn from(text: &'a str) -> Self {
        Self::Heard(text)
    }
}

pub fn polish_with_rules(
    text: &str,
    mode: &Mode,
    vocab: &[VocabEntry],
    formatting: Formatting,
) -> Result<String> {
    if text.trim().is_empty() {
        return Ok(if matches!(mode.kind, ModeKind::Raw) {
            text.to_owned()
        } else {
            String::new()
        });
    }
    let matcher = VocabMatcher::compile_for_apply(vocab);
    polish_with_matcher(text, mode, &matcher, formatting)
}

pub fn polish_with_matcher(
    text: &str,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
) -> Result<String> {
    Ok(polish_with_matcher_with_hits(text, mode, matcher, formatting)?.text)
}

pub fn polish_with_matcher_with_hits(
    text: &str,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
) -> Result<VocabMatchResult> {
    let place = smart::place_of(&mode.kind);
    polish_for_place(text, mode, matcher, formatting, place)
}

/// [`polish_with_matcher_with_hits`] for a dictation into `place`, which decides how much of the
/// code said out loud is written as code.
pub fn polish_for_place<'a>(
    said: impl Into<Spoken<'a>>,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
    place: CodePlace,
) -> Result<VocabMatchResult> {
    let said = said.into();
    if matches!(mode.kind, ModeKind::Prompt) {
        let (draft, matched_ids) = prompt_draft_for_place(said, mode, matcher, formatting, place)?;
        return Ok(VocabMatchResult {
            text: draft.text(),
            matched_ids,
        });
    }
    polish_traced(said, mode, matcher, formatting, place, &mut Vec::new())
}

/// A dictation in the Prompt mode as the lines of a prompt, from the words every other step has
/// left. A command is written as it is typed and has none.
pub fn prompt_draft_for_place<'a>(
    said: impl Into<Spoken<'a>>,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
    place: CodePlace,
) -> Result<(PromptDraft, Vec<VocabId>)> {
    let mut fired = Vec::new();
    let words = polish_traced(said.into(), mode, matcher, formatting, place, &mut fired)?;
    let draft = if fired.contains(&"command") {
        PromptDraft::as_typed(words.text)
    } else {
        PromptDraft::new(&words.text, formatting)
    };
    Ok((draft, words.matched_ids))
}

/// The command a dictation into `place` is from its first word to its last. The rules write it
/// as it is typed, and there is nothing to ask a language model about it.
pub fn is_command_line<'a>(
    said: impl Into<Spoken<'a>>,
    mode: &Mode,
    formatting: Formatting,
    place: CodePlace,
) -> bool {
    let meant = said.into().without_what_was_taken_back();
    !matches!(mode.kind, ModeKind::Raw) && smart::command_line(&meant, formatting, place).is_some()
}

/// The names of the smart formatting rules that changed `text` on its way through the Clean or
/// Professional rules, in the order they ran. For the formatting scorer.
#[doc(hidden)]
pub fn smart_rules_fired(
    text: &str,
    mode: &Mode,
    matcher: &VocabMatcher,
) -> Result<Vec<&'static str>> {
    let mut fired = Vec::new();
    let place = smart::place_of(&mode.kind);
    polish_traced(
        Spoken::Heard(text),
        mode,
        matcher,
        Formatting::Smart,
        place,
        &mut fired,
    )?;
    Ok(fired)
}

fn polish_traced(
    said: Spoken<'_>,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
    place: CodePlace,
    fired: &mut Vec<&'static str>,
) -> Result<VocabMatchResult> {
    let text = said.text();
    if matches!(mode.kind, ModeKind::Raw) {
        if text.trim().is_empty() {
            return Ok(VocabMatchResult {
                text: text.to_owned(),
                matched_ids: Vec::new(),
            });
        }
        return Ok(matcher.apply_as_written(text));
    }
    if text.trim().is_empty() {
        return Ok(VocabMatchResult {
            text: String::new(),
            matched_ids: Vec::new(),
        });
    }

    // Every other rule reads English words, and other languages have the same ones for something else.
    if formatting == Formatting::Foreign {
        let matched = matcher.apply_with_hits(text);
        return Ok(VocabMatchResult {
            text: format_for(&matched.text, &mode.kind, formatting, matcher)?,
            matched_ids: matched.matched_ids,
        });
    }

    // First of all steps: every other one reads only what is still meant, so nothing is written
    // as code, as a figure or as an item of a list and then taken back. And "I mean" and
    // "actually" are fillers further on.
    let meant = said.without_what_was_taken_back();
    let text = &*meant;
    if let Some(command) = smart::command_line(text, formatting, place) {
        fired.push("command");
        // A taught name may be in it, as long as it stays a command.
        let taught = matcher.apply_with_hits(text);
        return Ok(match smart::command_line(&taught.text, formatting, place) {
            Some(text) => VocabMatchResult { text, ..taught },
            None => VocabMatchResult {
                text: command,
                matched_ids: Vec::new(),
            },
        });
    }
    let code = smart::write_code(text, formatting, place);
    if code.is_some() {
        fired.push("code");
    }
    let formatting = smart::for_text(text, formatting);
    let text = code.as_deref().unwrap_or(text);
    let repaired = smart::repair(text, matcher, place, fired);
    let spelled = smart::respell(&repaired, formatting, fired);
    let cleaned = from_speech(&spelled.text, Depth::of(&mode.kind))?;
    let cleaned = if cleaned.trim().is_empty() {
        if matches!(mode.kind, ModeKind::Clean | ModeKind::Casual) {
            spelled.text.into_owned()
        } else {
            return Ok(VocabMatchResult {
                text: String::new(),
                matched_ids: Vec::new(),
            });
        }
    } else {
        cleaned
    };
    let matched = matcher.apply_with_hits_keeping(&cleaned, &spelled.spelled);
    let shaped = smart::shape(&matched.text, formatting, figures_for(&mode.kind), fired);
    let mut formatted = format_for(&shaped, &mode.kind, formatting, matcher)?;
    let english = matches!(mode.kind, ModeKind::Clean | ModeKind::Professional)
        && smart::looks_english(&formatted);
    if english
        && matches!(mode.kind, ModeKind::Professional)
        && let Some(ended) = end_run_ons(&formatted)
    {
        formatted = ended;
    }
    if english && let Some(quoted) = quote_said_words(&formatted) {
        formatted = quoted;
    }
    if matches!(mode.kind, ModeKind::Prompt)
        && let Some(cut) = cut_spoken_fluff(&formatted, formatting)
    {
        formatted = cut;
    }
    Ok(VocabMatchResult {
        text: formatted,
        matched_ids: matched.matched_ids,
    })
}

/// How far a mode goes towards figures.
fn figures_for(kind: &ModeKind) -> Figures {
    match kind {
        ModeKind::Professional => Figures::Formal,
        ModeKind::Raw | ModeKind::Clean | ModeKind::Custom { .. } => Figures::Plain,
        ModeKind::Prompt | ModeKind::Casual => Figures::Terse,
    }
}

/// The text a language model rewrites: the transcript with the vocabulary applied and, unless
/// the mode is Raw, the same smart formatting the rules apply. The model starts from that
/// formatting instead of rediscovering it, and its edit is checked against this text.
pub fn prepare_for_model(
    text: &str,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
) -> VocabMatchResult {
    let place = smart::place_of(&mode.kind);
    prepare_for_place(text, mode, matcher, formatting, place)
}

/// [`prepare_for_model`] for a dictation into `place`.
pub fn prepare_for_place<'a>(
    said: impl Into<Spoken<'a>>,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
    place: CodePlace,
) -> VocabMatchResult {
    let said = said.into();
    let text = said.text();
    let as_heard = matches!(mode.kind, ModeKind::Raw) || formatting == Formatting::Foreign;
    // The model gets the right version only, so it cannot bring the other one back.
    let meant = if as_heard {
        Cow::Borrowed(text)
    } else {
        said.without_what_was_taken_back()
    };
    let text = &*meant;
    let code = if as_heard {
        None
    } else {
        smart::command_line(text, formatting, place)
            .or_else(|| smart::write_code(text, formatting, place))
    };
    let formatting = if as_heard {
        Formatting::Plain
    } else {
        smart::for_text(text, formatting)
    };
    let text = code.as_deref().unwrap_or(text);
    let repaired = if as_heard {
        Cow::Borrowed(text)
    } else {
        smart::repair(text, matcher, place, &mut Vec::new())
    };
    let spelled = smart::respell(&repaired, formatting, &mut Vec::new());
    let matched = if matches!(mode.kind, ModeKind::Raw) {
        matcher.apply_as_written(&spelled.text)
    } else {
        matcher.apply_with_hits_keeping(&spelled.text, &spelled.spelled)
    };
    // A Professional rewrite ends each list item with a full stop, and given the items ended the
    // local model copies them in one pass. The Clean prompt asks for basic punctuation only, and
    // given ended items the 1.5B model dropped the numbers and wrote one paragraph.
    let end_items = matches!(mode.kind, ModeKind::Professional);
    match smart::shape_for_model(
        &matched.text,
        formatting,
        figures_for(&mode.kind),
        end_items,
    ) {
        Cow::Borrowed(_) => matched,
        Cow::Owned(text) => VocabMatchResult {
            text,
            matched_ids: matched.matched_ids,
        },
    }
}
