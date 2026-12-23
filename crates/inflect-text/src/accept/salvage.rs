//! A Prompt rewrite the check refuses is often wrong in one sentence. Each other sentence of it
//! that passes the same check against its own source sentence still goes out, and every source
//! sentence without such an edit goes out as the rules wrote it.

use super::prompt::{FUNCTION_WORDS, check_prompt_edit, corrects_itself, lower_words, word_stem};
use super::prompt::{check_prompt_output, without_fluff};
use super::tidy::{Sentence, capitalized, cut_each, split_sentences};
use super::{
    AcceptanceDecision, Formatting, RejectReason, check_model_output, dropped_name,
    has_added_markup, has_preamble_or_meta, literals_changed, negations_changed, numbers_changed,
};
use crate::fillers::is_hesitation_word;
use inflect_core::ModeKind;
use std::collections::HashMap;
use std::ops::Range;

/// What of a model's edit goes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelRewrite {
    /// All of it, as `check_model_output` accepted it.
    Whole(String),
    /// Some sentences of it among the rules' own; `reason` is why the whole was refused.
    Part { text: String, reason: RejectReason },
    /// None of it: the rules text goes out.
    Refused(RejectReason),
}

/// Decides what of `candidate`, a model's edit of `raw`, replaces `rules`, the rules text of the
/// same dictation. Only a Prompt edit is ever used in part.
pub fn rewrite_from_model(
    raw: &str,
    candidate: &str,
    rules: &str,
    mode: &ModeKind,
    formatting: Formatting,
) -> ModelRewrite {
    let reason = match check_model_output(raw, candidate, mode, formatting) {
        AcceptanceDecision::Accept(text) => return ModelRewrite::Whole(text),
        AcceptanceDecision::Reject(reason) => reason,
    };
    let part = matches!(mode, ModeKind::Prompt)
        .then(|| usable_sentences(raw.trim(), candidate.trim(), rules.trim(), formatting))
        .flatten();
    match part {
        Some(text) => ModelRewrite::Part { text, reason },
        None => ModelRewrite::Refused(reason),
    }
}

/// Past this many word pairs the two texts are not lined up. About 2,000 words each.
const MAX_PAIRS: usize = 4_000_000;

fn usable_sentences(raw: &str, cand: &str, rules: &str, formatting: Formatting) -> Option<String> {
    let source = split_sentences(rules);
    let edited = split_sentences(cand);
    if has_added_markup(raw, cand, &ModeKind::Prompt) {
        return None;
    }
    // Which items of a list belong to which sentences is not for a word count to say.
    if source.iter().chain(&edited).any(|s| !s.marker.is_empty()) {
        return None;
    }
    let kept = as_the_rules_wrote(raw, &source)?;
    let cuts = cut_each(&source);
    let own = |at: usize| -> &str {
        let text = source[at].text;
        match &cuts[at] {
            Some(cut) if !kept[at] && (cut.is_empty() || passes(text, cut, formatting)) => cut,
            _ => text,
        }
    };

    let links = links(&source, &edited)?;
    let mut out = String::new();
    let mut used = false;
    let mut at = 0;
    while at < source.len() {
        let group = group_at(&links, at, source.len());
        let edit = group
            .as_ref()
            .filter(|(from, _)| !kept[from.clone()].contains(&true))
            .and_then(|(from, to)| {
                let said = text_of(&source[from.clone()]);
                let wrote = text_of(&edited[to.clone()]);
                match check_prompt_output(&said, &wrote, formatting) {
                    AcceptanceDecision::Accept(edit) if only_cuts(&said, &edit) => {
                        Some(as_a_sentence(&edit, &said))
                    }
                    _ => None,
                }
            });
        let end = group.map_or(at + 1, |(from, _)| from.end);
        let before = out.len();
        for (k, sentence) in source.iter().enumerate().take(end).skip(at) {
            push_sentence(&mut out, own(k), sentence.gap);
        }
        if let Some(edit) = edit
            && edit != out[before..].trim_end()
        {
            out.truncate(before);
            push_sentence(&mut out, &edit, source[end - 1].gap);
            used = true;
        }
        at = end;
    }
    let out = out.trim_end().to_owned();
    (used && keeps_the_whole(raw, rules, &out, formatting)).then_some(out)
}

fn push_sentence(out: &mut String, text: &str, gap: &str) {
    if !text.is_empty() || gap.contains('\n') {
        out.push_str(text);
        out.push_str(gap);
    }
}

fn passes(said: &str, wrote: &str, formatting: Formatting) -> bool {
    matches!(
        check_prompt_output(said, wrote, formatting),
        AcceptanceDecision::Accept(_)
    )
}

fn text_of(sentences: &[Sentence<'_>]) -> String {
    let text: String = sentences.iter().flat_map(|s| [s.text, s.gap]).collect();
    text.trim_end().to_owned()
}

/// `wrote` is `said` with fluff cut and words inflected, and nothing else: the same words in the
/// same order, none added. The check alone passes over short words ("something like", "really")
/// and over a word said twice, which a rewrite of a whole dictation may move; one sentence has
/// no other place to hold them.
fn only_cuts(said: &str, wrote: &str) -> bool {
    let stems = |text: &str| -> Vec<String> {
        let mut words = lower_words(text);
        for word in &mut words {
            word.truncate(word_stem(word).len());
        }
        words
    };
    let request = |text: &str| -> Vec<String> {
        let words = stems(&without_fluff(text, false));
        let opens = |word: &String| matches!(word.as_str(), "and" | "so" | "well" | "oh");
        words.into_iter().skip_while(opens).collect()
    };
    let (spoken, edited) = (stems(said), stems(wrote));
    // A hesitation the rules left is one the dictation talks about.
    let sounds = |words: &[String]| words.iter().filter(|w| is_hesitation_word(w)).count();
    let mut left = spoken.iter();
    request(said) == request(wrote)
        && edited.iter().all(|word| left.any(|said| said == word))
        && sounds(&spoken) == sounds(&edited)
}

/// `edit` between the sentences of the rules text: it starts with a capital where `said` does,
/// and ends with a mark, so the next sentence does not run into it. A question that lost its
/// mark and still passed the check is an instruction now.
fn as_a_sentence(edit: &str, said: &str) -> String {
    const MARKS: &[char] = &['.', '?', '!', '…', ':', '"', '”', ')'];
    let mut out = if said.starts_with(char::is_uppercase) {
        capitalized(edit)
    } else {
        edit.to_owned()
    };
    if !out.ends_with(MARKS)
        && let Some(mark) = said.chars().last().filter(|c| MARKS.contains(c))
    {
        out.push(if mark == '?' { '.' } else { mark });
    }
    out
}

/// The mixed text holds what the whole dictation holds: what the rules text kept of the
/// dictation's numbers, names, negations and quotes, the mix keeps too, and it passes against
/// the rules text the check any rewrite passes.
fn keeps_the_whole(raw: &str, rules: &str, mix: &str, formatting: Formatting) -> bool {
    let mode = &ModeKind::Prompt;
    let request = without_fluff(raw, false);
    let changed = |text: &str| {
        [
            has_preamble_or_meta(raw, text),
            numbers_changed(raw, text),
            literals_changed(raw, text),
            dropped_name(&request, text, mode),
            negations_changed(raw, text) && negations_changed(&request, text),
        ]
    };
    let worse = changed(mix)
        .into_iter()
        .zip(changed(rules))
        .any(|(mix, rules)| mix && !rules);
    !worse
        && matches!(
            check_prompt_edit(rules, mix, formatting),
            AcceptanceDecision::Accept(_)
        )
}

/// The source sentences no edit may touch: each that corrects itself in the dictation, and the
/// one before it, which holds what is taken back. `None` when the two cannot be lined up.
fn as_the_rules_wrote(raw: &str, source: &[Sentence<'_>]) -> Option<Vec<bool>> {
    let mut kept = vec![false; source.len()];
    for (at, sentence) in source.iter().enumerate() {
        if corrects_itself(sentence.text) {
            kept[at.saturating_sub(1)..=at].fill(true);
        }
    }
    let spoken = split_sentences(raw);
    let corrections: Vec<usize> = (0..spoken.len())
        .filter(|&at| corrects_itself(spoken[at].text))
        .collect();
    if corrections.is_empty() {
        return Some(kept);
    }
    // The rules may have cut the words that correct ("I mean,"), so the dictation's own
    // sentences say where they were.
    let shared = shared_words(&spoken, source)?;
    for at in corrections {
        let mut held = false;
        for (to, kept) in kept.iter_mut().enumerate() {
            let count = |from: usize| shared.get(&(from, to)).copied().unwrap_or_default();
            if count(at) > 0 || (at > 0 && count(at - 1) > 0) {
                *kept = true;
                held |= count(at) > 0;
            }
        }
        if !held {
            // Nothing of the correction is left to show its place, so its replacement follows.
            for (to, kept) in kept.iter_mut().enumerate() {
                *kept |= shared.contains_key(&(at + 1, to));
            }
        }
    }
    Some(kept)
}

/// The pairs (source sentence, edited sentence) that hold the same words in the same order.
fn links(source: &[Sentence<'_>], edited: &[Sentence<'_>]) -> Option<Vec<(usize, usize)>> {
    let words = |s: &Sentence<'_>| lower_words(s.text);
    let content = |words: &[String]| {
        words
            .iter()
            .filter(|w| !FUNCTION_WORDS.contains(&w.as_str()))
            .count()
    };
    let shared = shared_words(source, edited)?;
    let mut links: Vec<(usize, usize)> = shared
        .into_iter()
        .filter(|&((from, to), count)| {
            let (said, wrote) = (words(&source[from]), words(&edited[to]));
            let shorter = said.len().min(wrote.len());
            // One shared word links two sentences of a few words, not two long ones.
            count * 3 >= shorter && (count > 1 || content(&said).min(content(&wrote)) <= 2)
        })
        .map(|(pair, _)| pair)
        .collect();
    links.sort_unstable();
    Some(links)
}

/// The source sentences from `at` on and the edited ones that belong together: a sentence the
/// model split or merged is judged with all its parts. `None` when nothing in the edit is
/// linked to the sentence at `at`.
fn group_at(
    links: &[(usize, usize)],
    at: usize,
    sources: usize,
) -> Option<(Range<usize>, Range<usize>)> {
    let first = links.iter().find(|(from, _)| *from == at)?;
    let (mut from_end, mut to, mut to_end) = (at + 1, first.1, first.1 + 1);
    loop {
        let before = (from_end, to, to_end);
        for &(from, edited) in links {
            if (at..from_end).contains(&from) || (to..to_end).contains(&edited) {
                // Sentences before `at` were already written.
                from_end = from_end.max(from + 1).min(sources);
                to = to.min(edited);
                to_end = to_end.max(edited + 1);
            }
        }
        if before == (from_end, to, to_end) {
            return Some((at..from_end, to..to_end));
        }
    }
}

/// How many words each pair of sentences shares in the longest run of words both texts hold in
/// the same order, any inflection of a word counting as the word.
fn shared_words(a: &[Sentence<'_>], b: &[Sentence<'_>]) -> Option<HashMap<(usize, usize), usize>> {
    let mut ids: HashMap<String, u32> = HashMap::new();
    let mut read = |sentences: &[Sentence<'_>]| -> Vec<(u32, usize)> {
        let mut out = Vec::new();
        for (at, sentence) in sentences.iter().enumerate() {
            for word in lower_words(sentence.text) {
                let next = ids.len() as u32;
                let id = *ids.entry(word_stem(&word).to_owned()).or_insert(next);
                out.push((id, at));
            }
        }
        out
    };
    let (a, b) = (read(a), read(b));
    if a.len().checked_mul(b.len())? > MAX_PAIRS {
        return None;
    }
    let width = b.len() + 1;
    // longest[i][j]: the longest common run of a[i..] and b[j..].
    let mut longest = vec![0u16; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            longest[i * width + j] = if a[i].0 == b[j].0 {
                longest[(i + 1) * width + j + 1] + 1
            } else {
                longest[(i + 1) * width + j].max(longest[i * width + j + 1])
            };
        }
    }
    let mut shared = HashMap::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].0 == b[j].0 {
            *shared.entry((a[i].1, b[j].1)).or_insert(0) += 1;
            i += 1;
            j += 1;
        } else if longest[(i + 1) * width + j] >= longest[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    Some(shared)
}
