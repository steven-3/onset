use crate::accept::cut_spoken_fluff;
use crate::false_starts::remove_safe_false_starts;
use crate::fillers::remove_fillers;
use crate::format::format_for;
use crate::request::PromptDraft;
use crate::smart::{self, Figures, Formatting};
use crate::vocab::{VocabMatchResult, VocabMatcher};
use inflect_core::{Mode, ModeKind, Result, VocabEntry, VocabId};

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
    let mut polished = polish_traced(text, mode, matcher, formatting, &mut Vec::new())?;
    if matches!(mode.kind, ModeKind::Prompt) {
        polished.text = PromptDraft::new(&polished.text, formatting).text();
    }
    Ok(polished)
}

/// The words of a dictation in the Prompt mode before they are laid out as a prompt.
pub fn prompt_draft_with_hits(
    text: &str,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
) -> Result<(PromptDraft, Vec<VocabId>)> {
    let words = polish_traced(text, mode, matcher, formatting, &mut Vec::new())?;
    Ok((PromptDraft::new(&words.text, formatting), words.matched_ids))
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
    polish_traced(text, mode, matcher, Formatting::Smart, &mut fired)?;
    Ok(fired)
}

fn polish_traced(
    text: &str,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
    fired: &mut Vec<&'static str>,
) -> Result<VocabMatchResult> {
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

    let formatting = smart::for_text(text, formatting);
    let repaired = smart::repair(text, |word| matcher.reads(word));
    let spelled = smart::respell(&repaired, formatting, fired);
    let cleaned = remove_fillers(&spelled.text)?;
    let cleaned = if cleaned.trim().is_empty() {
        if matches!(mode.kind, ModeKind::Clean | ModeKind::Casual) {
            spelled.text.into_owned()
        } else {
            return Ok(VocabMatchResult {
                text: String::new(),
                matched_ids: Vec::new(),
            });
        }
    } else if matches!(mode.kind, ModeKind::Clean | ModeKind::Casual) {
        remove_safe_false_starts(&cleaned).into_owned()
    } else {
        cleaned
    };
    let matched = matcher.apply_with_hits_keeping(&cleaned, &spelled.spelled);
    let shaped = smart::shape(&matched.text, formatting, figures_for(&mode.kind), fired);
    let mut formatted = format_for(&shaped, &mode.kind, formatting, matcher)?;
    if matches!(mode.kind, ModeKind::Prompt)
        && let Some(cut) = cut_spoken_fluff(&formatted, formatting, || {
            prepare_for_model(text, mode, matcher, formatting).text
        })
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
    let as_heard = matches!(mode.kind, ModeKind::Raw) || formatting == Formatting::Foreign;
    let formatting = if as_heard {
        Formatting::Plain
    } else {
        smart::for_text(text, formatting)
    };
    let repaired = if as_heard {
        std::borrow::Cow::Borrowed(text)
    } else {
        smart::repair(text, |word| matcher.reads(word))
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
        std::borrow::Cow::Borrowed(_) => matched,
        std::borrow::Cow::Owned(text) => VocabMatchResult {
            text,
            matched_ids: matched.matched_ids,
        },
    }
}
