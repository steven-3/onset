//! False-start detection, safe rules-only removal, and strict acceptance checking for Clean mode.
//!
//! Two layers keep ordinary dictations fast and safe:
//! 1. [`remove_safe_false_starts`] handles only explicit mid-sentence erasure cues ("scratch that",
//!    "wait, never mind") bounded by pauses on both sides when what follows can stand as a full
//!    clause. Fragment replacements ("Book a table for Friday, scratch that, for Saturday.") and
//!    doubtful retraction cues ("no, actually", "I mean") stay untouched in rules.
//! 2. For unresolved mid-phrase restarts ("deploy those temp those workers"), unanchored correction
//!    cues ("Let's meet Tuesday, I mean Wednesday."), and ambiguous comma-joined stutters
//!    ("The build, build failed on Linux."), [`detect_false_start_candidates`] flags only those
//!    dictations, which then count as messy, so the engine asks a local model.
//!    [`accept_clean_false_start_output`] accepts the model's response only when it deletes a
//!    single contiguous abandoned fragment anchored to a detected candidate, rejects comma splices,
//!    fragment-only whole-sentence cuts, and epistemic verb splices, and reconstructs the output
//!    directly from the rules text's own tokens so nothing outside that fragment can change.

use crate::prompts::PromptPair;
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FalseStartKind {
    /// Repeated determiner or preposition+determiner restart: exact legal cut is `start..end`.
    Restart,
    /// Ambiguous comma-joined content-word repeat left untouched by rules: exact legal cut is
    /// `start..end` (removing the first copy and its trailing comma).
    AmbiguousStutter,
    /// Strong retraction cue at `start..end`: legal cut ends at `end` and starts before `start`.
    StrongCue,
    /// Soft correction cue ("I mean", "sorry", "actually") at `start..end`: legal cut ends at
    /// `end`, starts before `start`, and replaces a short span or matches the reopened word.
    SoftCue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FalseStartCandidate {
    pub kind: FalseStartKind,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone)]
struct FsToken<'a> {
    gap_before: &'a str,
    leading: &'a str,
    word: &'a str,
    lower: String,
    trailing: &'a str,
    protected: bool,
}

impl FsToken<'_> {
    fn ends_sentence(&self) -> bool {
        self.trailing.chars().any(|c| matches!(c, '.' | '!' | '?'))
    }

    fn ends_pause(&self) -> bool {
        !self.ends_sentence()
            && (self.trailing.ends_with(',')
                || self.trailing.ends_with('—')
                || self.trailing.ends_with('–')
                || self.trailing.ends_with(';'))
    }

    fn has_newline_before(&self) -> bool {
        self.gap_before.contains('\n')
    }
}

/// Applies only deterministic false-start removals that are safe without a language model.
/// Never turns non-empty text into empty text.
pub fn remove_safe_false_starts(text: &str) -> Cow<'_, str> {
    if text.trim().is_empty() || !may_contain_safe_cue(text) {
        return Cow::Borrowed(text);
    }
    let tokens = tokenize(text);
    if tokens.len() < 4 {
        return Cow::Borrowed(text);
    }

    if let Some((cut_start, cut_end)) = find_safe_cue_cut(&tokens) {
        let out = render_without_span(&tokens, cut_start, cut_end);
        if !out.trim().is_empty() {
            return Cow::Owned(out);
        }
    }

    Cow::Borrowed(text)
}

fn may_contain_safe_cue(text: &str) -> bool {
    let mut buf = [0u8; 16];
    for chunk in text.split_whitespace() {
        let word = chunk.trim_matches(|c: char| !c.is_ascii_alphabetic());
        if word.is_empty() || word.len() > buf.len() || !word.is_ascii() {
            continue;
        }
        let dst = &mut buf[..word.len()];
        dst.copy_from_slice(word.as_bytes());
        dst.make_ascii_lowercase();
        if matches!(&*dst, b"scratch" | b"mind") {
            return true;
        }
    }
    false
}

/// Returns true when `rules_text` contains an unresolved false-start candidate worth checking
/// with the local language model.
pub fn has_false_start_candidate(rules_text: &str) -> bool {
    !detect_false_start_candidates(rules_text).is_empty()
}

/// Detects unresolved false-start candidates in `rules_text` (a mid-sentence restart or
/// correction cue that rules alone cannot disambiguate safely).
pub fn detect_false_start_candidates(rules_text: &str) -> Vec<FalseStartCandidate> {
    if !may_contain_false_start_candidate(rules_text) || !crate::smart::looks_english(rules_text) {
        return Vec::new();
    }
    let tokens = tokenize(rules_text);
    detect_in_tokens(&tokens)
}

fn may_contain_false_start_candidate(text: &str) -> bool {
    let mut prev1 = [0u8; 24];
    let mut prev1_len = 0usize;
    let mut prev1_comma = false;
    let mut prev2 = [0u8; 8];
    let mut prev2_len = 0usize;
    let mut prev3 = [0u8; 8];
    let mut prev3_len = 0usize;
    let mut buf = [0u8; 24];

    for chunk in text.split_whitespace() {
        let has_comma = chunk.ends_with(',');
        let word = chunk.trim_matches(|c: char| !c.is_ascii_alphabetic());
        if word.len() <= buf.len() && !word.is_empty() && word.is_ascii() {
            let dst = &mut buf[..word.len()];
            dst.copy_from_slice(word.as_bytes());
            dst.make_ascii_lowercase();
            let low = &*dst;
            if matches!(
                low,
                b"scratch"
                    | b"mind"
                    | b"wait"
                    | b"actually"
                    | b"sorry"
                    | b"mean"
                    | b"meant"
                    | b"rather"
            ) {
                return true;
            }
            if prev1_comma && low.len() == prev1_len && low == &prev1[..prev1_len] {
                return true;
            }
            if low.len() <= 8
                && ((low.len() == prev2_len && low == &prev2[..prev2_len])
                    || (low.len() == prev3_len && low == &prev3[..prev3_len]))
            {
                let key = std::str::from_utf8(low).unwrap_or_default();
                if RESTART_ANCHORS.binary_search(&key).is_ok()
                    || PREP_RESTART_ANCHORS.binary_search(&key).is_ok()
                {
                    return true;
                }
            }
            prev3 = prev2;
            prev3_len = prev2_len;
            if prev1_len <= 8 {
                prev2[..prev1_len].copy_from_slice(&prev1[..prev1_len]);
                prev2_len = prev1_len;
            } else {
                prev2_len = 0;
            }
            prev1[..low.len()].copy_from_slice(low);
            prev1_len = low.len();
            prev1_comma = has_comma;
            continue;
        }
        prev3 = prev2;
        prev3_len = prev2_len;
        if prev1_len <= 8 {
            prev2[..prev1_len].copy_from_slice(&prev1[..prev1_len]);
            prev2_len = prev1_len;
        } else {
            prev2_len = 0;
        }
        prev1_len = 0;
        prev1_comma = false;
    }

    false
}

/// Builds the focused false-start-only prompt for Clean mode's on-demand local model pass.
pub fn build_clean_false_start_prompt(rules_text: &str) -> PromptPair {
    PromptPair {
        system: CLEAN_FALSE_START_PROMPT.to_owned(),
        user: format!("<transcript>\n{}\n</transcript>", rules_text.trim()),
    }
}

/// Accepts `candidate` only when its words equal `rules_text`'s words minus one contiguous
/// abandoned fragment anchored to a detected false start. Reconstructs the returned string from
/// `rules_text`'s own tokens so no spelling, punctuation, or code literal outside the cut changes.
pub fn accept_clean_false_start_output(rules_text: &str, candidate: &str) -> Option<String> {
    let raw_trim = rules_text.trim();
    let cand_trim = candidate.trim();
    if raw_trim.is_empty() || cand_trim.is_empty() {
        return None;
    }
    if has_meta_or_markup(raw_trim, cand_trim) {
        return None;
    }

    let raw_tokens = tokenize(raw_trim);
    let cands = detect_in_tokens(&raw_tokens);
    if cands.is_empty() {
        return None;
    }

    let raw_words = normalized_token_words(&raw_tokens);
    let cand_words = normalized_str_words(cand_trim);
    if cand_words.is_empty() || cand_words.len() >= raw_words.len() {
        return None;
    }

    for c in cands {
        let cut_start = match c.kind {
            FalseStartKind::Restart | FalseStartKind::AmbiguousStutter => {
                if c.kind == FalseStartKind::Restart
                    && is_comma_splice_second_clause(&raw_tokens, c.start, c.end)
                {
                    continue;
                }
                let expected_len = raw_words.len() - (c.end - c.start);
                if cand_words.len() != expected_len {
                    continue;
                }
                let prefix_ok = raw_words[..c.start] == cand_words[..c.start];
                let suffix_ok = raw_words[c.end..] == cand_words[c.start..];
                if prefix_ok && suffix_ok {
                    c.start
                } else {
                    continue;
                }
            }
            FalseStartKind::StrongCue | FalseStartKind::SoftCue => {
                let tail = &raw_words[c.end..];
                if tail.is_empty() || cand_words.len() < tail.len() {
                    continue;
                }
                let cut_start = cand_words.len() - tail.len();
                if cut_start >= c.start {
                    continue;
                }
                if cand_words[cut_start..] != *tail
                    || raw_words[..cut_start] != cand_words[..cut_start]
                {
                    continue;
                }
                if raw_tokens[cut_start..c.start]
                    .iter()
                    .any(|t| t.ends_sentence() || t.protected)
                    || raw_tokens[cut_start + 1..=c.start]
                        .iter()
                        .any(FsToken::has_newline_before)
                {
                    continue;
                }
                // Never splice a prior belief/attitude verb ("I thought ...") onto the
                // replacement ("I thought it is fine."), which reverses the speaker's meaning.
                let sent_start = sentence_start(&raw_tokens, c.start);
                if cut_start == sent_start
                    && !starts_standalone_clause(&raw_tokens, sent_start, c.end)
                {
                    continue;
                }
                if cut_start > sent_start
                    && EPISTEMIC_SPLICE_BLOCKERS
                        .binary_search(&raw_tokens[cut_start - 1].lower.as_str())
                        .is_ok()
                {
                    continue;
                }
                if c.kind == FalseStartKind::SoftCue {
                    let replaced_len = c.start - cut_start;
                    if replaced_len > 3 && raw_words[cut_start] != raw_words[c.end] {
                        continue;
                    }
                }
                cut_start
            }
        };

        let reconstructed = render_without_span(&raw_tokens, cut_start, c.end);
        if !reconstructed.trim().is_empty() {
            return Some(reconstructed);
        }
    }

    None
}

fn find_safe_cue_cut(tokens: &[FsToken<'_>]) -> Option<(usize, usize)> {
    let n = tokens.len();
    let mut i = 1;
    while i < n {
        if tokens[i].protected || tokens[i - 1].ends_sentence() || tokens[i].has_newline_before() {
            i += 1;
            continue;
        }

        // Only unambiguous erasure cues ("scratch that", "wait, never mind", "wait never mind")
        // bounded by pauses on both sides with words before and after in the same sentence are cut
        // by rules alone, and only when what follows can stand as a full clause (or reopens a
        // content anchor). Fragment replacements ("Book a table for Friday, scratch that, for
        // Saturday.") stay untouched in rules and go to the guarded model pass.
        if let Some(cue_len) = match_cue(tokens, i, ERASURE_CUES) {
            let cue_end = i + cue_len;
            if cue_end < n
                && tokens[i - 1].ends_pause()
                && tokens[cue_end - 1].ends_pause()
                && !tokens[cue_end].has_newline_before()
            {
                let sent_start = sentence_start(tokens, i);
                if sent_start < i {
                    let target = &tokens[cue_end].lower;
                    let anchor = if is_content_anchor(target) {
                        find_anchor_before(tokens, sent_start, i, target, 1)
                    } else {
                        None
                    };
                    let cut_start = match anchor {
                        Some(pos) => Some(pos),
                        None if starts_standalone_clause(tokens, sent_start, cue_end) => {
                            Some(sent_start)
                        }
                        None => None,
                    };
                    if let Some(cut_start) = cut_start
                        && !tokens[cut_start..cue_end].iter().any(|t| t.protected)
                    {
                        return Some((cut_start, cue_end));
                    }
                }
            }
            i = cue_end;
            continue;
        }

        i += 1;
    }
    None
}

/// Whether `tokens[clause_start..]` can stand as a complete sentence by itself (opens a new
/// clause rather than replacing a prepositional or noun-phrase fragment like "for Saturday." or
/// "the water bill.").
fn starts_standalone_clause(
    tokens: &[FsToken<'_>],
    sent_start: usize,
    clause_start: usize,
) -> bool {
    if clause_start >= tokens.len() {
        return false;
    }
    let first = tokens[clause_start].lower.as_str();
    if first.is_empty() {
        return false;
    }
    let has_follower = clause_start + 1 < tokens.len()
        && !tokens[clause_start].ends_sentence()
        && !tokens[clause_start + 1].has_newline_before();
    if !has_follower {
        return false;
    }
    // Reopening the exact content word that started the sentence ("Send ... send", "Make ... make").
    if is_content_anchor(first) && tokens[sent_start].lower == first {
        return true;
    }
    // Subject pronoun / contraction or explicit clause-opening imperative verb.
    CLAUSE_OPENING_PRONOUNS.binary_search(&first).is_ok()
        || CLAUSE_OPENING_IMPERATIVES.binary_search(&first).is_ok()
}

fn is_content_anchor(word: &str) -> bool {
    !word.is_empty() && FUNCTION_ANCHOR_BLOCKERS.binary_search(&word).is_err()
}

fn detect_in_tokens(tokens: &[FsToken<'_>]) -> Vec<FalseStartCandidate> {
    let n = tokens.len();
    if n < 4 {
        return Vec::new();
    }
    let mut cands = Vec::new();

    // 1. Mid-sentence correction cues (longest non-overlapping match first).
    let mut i = 1;
    while i < n {
        if tokens[i].protected || tokens[i - 1].ends_sentence() || tokens[i].has_newline_before() {
            i += 1;
            continue;
        }
        if let Some(cue_len) = match_cue(tokens, i, STRONG_CUES) {
            let cue_end = i + cue_len;
            if cue_end < n && !tokens[cue_end].has_newline_before() {
                let is_never_mind =
                    cue_len == 2 && tokens[i].lower == "never" && tokens[i + 1].lower == "mind";
                let is_scratch_that =
                    cue_len == 2 && tokens[i].lower == "scratch" && tokens[i + 1].lower == "that";
                let is_no_actually =
                    cue_len == 2 && tokens[i].lower == "no" && tokens[i + 1].lower == "actually";
                let ok_boundary = if is_scratch_that {
                    // "scratch that area" is a literal verb + determiner, not a retraction cue.
                    tokens[i - 1].ends_pause() && tokens[cue_end - 1].ends_pause()
                } else if is_never_mind {
                    (tokens[i - 1].ends_pause() || tokens[cue_end - 1].ends_pause())
                        && !(!tokens[i - 1].ends_pause()
                            && matches!(
                                tokens[i - 1].lower.as_str(),
                                "say" | "says" | "said" | "saying"
                            ))
                } else if is_no_actually {
                    // Narrative contrast ("I thought it was broken, no, actually it is fine.") is
                    // not an abandoned dictation fragment.
                    let sent_start = sentence_start(tokens, i);
                    let has_epistemic_opener = tokens[sent_start..i].iter().any(|t| {
                        EPISTEMIC_SPLICE_BLOCKERS
                            .binary_search(&t.lower.as_str())
                            .is_ok()
                    });
                    tokens[i - 1].ends_pause()
                        && !(has_epistemic_opener
                            && tokens[i].ends_pause()
                            && !tokens[cue_end - 1].ends_pause())
                } else {
                    tokens[i - 1].ends_pause()
                };
                if ok_boundary {
                    cands.push(FalseStartCandidate {
                        kind: FalseStartKind::StrongCue,
                        start: i,
                        end: cue_end,
                    });
                }
            }
            i = cue_end;
            continue;
        }
        if tokens[i - 1].ends_pause()
            && let Some(cue_len) = match_cue(tokens, i, SOFT_CUES)
        {
            let cue_end = i + cue_len;
            if cue_end < n && !tokens[cue_end].has_newline_before() {
                let is_i_mean =
                    cue_len == 2 && tokens[i].lower == "i" && tokens[i + 1].lower == "mean";
                let is_repeated_sorry =
                    cue_len == 1 && tokens[i].lower == "sorry" && tokens[i - 1].lower == "sorry";
                let ok = if is_i_mean {
                    !matches!(
                        tokens[cue_end].lower.as_str(),
                        "it" | "what" | "to" | "that"
                    )
                } else {
                    !is_repeated_sorry && tokens[cue_end - 1].ends_pause()
                };
                if ok {
                    cands.push(FalseStartCandidate {
                        kind: FalseStartKind::SoftCue,
                        start: i,
                        end: cue_end,
                    });
                }
            }
            i = cue_end;
            continue;
        }
        i += 1;
    }

    // 2. Tight mid-phrase restarts and ambiguous comma-joined content-word repeats left untouched
    //    by rules:
    //    - [prep det word, prep det word] ("in the first, in the second folder")
    //    - [det word [,] det word] ("those temp those workers", "the staging, the production config")
    //    - [word, word] where rules kept the repeat ("The build, build failed.", "Open, open...")
    for i in 0..n {
        if tokens[i].protected {
            continue;
        }
        let w = tokens[i].lower.as_str();

        if tokens[i].trailing == ","
            && i + 1 < n
            && !tokens[i + 1].protected
            && !tokens[i + 1].has_newline_before()
            && tokens[i + 1].leading.is_empty()
            && !w.is_empty()
            && tokens[i + 1].lower == w
            && is_ambiguous_comma_stutter(tokens, i, w)
        {
            cands.push(FalseStartCandidate {
                kind: FalseStartKind::AmbiguousStutter,
                start: i,
                end: i + 1,
            });
            continue;
        }

        if PREP_RESTART_ANCHORS.binary_search(&w).is_ok()
            && i + 5 < n
            && RESTART_ANCHORS
                .binary_search(&tokens[i + 1].lower.as_str())
                .is_ok()
            && !tokens[i..=i + 4].iter().any(|t| t.protected)
            && !tokens[i..i + 3].iter().any(FsToken::ends_sentence)
            && !tokens[i + 1..=i + 4]
                .iter()
                .any(FsToken::has_newline_before)
            && tokens[i + 2].ends_pause()
            && tokens[i + 3].lower == w
            && tokens[i + 4].lower == tokens[i + 1].lower
            && tokens[i + 2].lower != tokens[i + 5].lower
            && !tokens[i + 5].ends_pause()
            && !tokens[i + 6..(i + 10).min(n)]
                .iter()
                .any(|t| matches!(t.lower.as_str(), "and" | "or"))
        {
            cands.push(FalseStartCandidate {
                kind: FalseStartKind::Restart,
                start: i,
                end: i + 3,
            });
            continue;
        }

        if RESTART_ANCHORS.binary_search(&w).is_err() {
            continue;
        }
        // Skip single uppercase letter "A" inside a sentence (spelled initials like "S A R A").
        if tokens[i].word == "A" && i > 0 && !tokens[i - 1].ends_sentence() {
            continue;
        }
        // Skip ditransitive double objects ("send the client the invoice").
        if i > 0
            && !tokens[i - 1].ends_pause()
            && !tokens[i - 1].ends_sentence()
            && DITRANSITIVE_VERBS
                .binary_search(&tokens[i - 1].lower.as_str())
                .is_ok()
        {
            continue;
        }
        // Skip idiom "by the way the ...".
        if w == "the"
            && i > 0
            && tokens[i - 1].lower == "by"
            && i + 1 < n
            && tokens[i + 1].lower == "way"
        {
            continue;
        }
        let j = i + 2;
        if j + 1 >= n {
            continue;
        }
        if tokens[i..=j + 1].iter().any(|t| t.protected)
            || tokens[i].ends_sentence()
            || tokens[i + 1].ends_sentence()
            || tokens[i + 1].has_newline_before()
            || tokens[j].has_newline_before()
        {
            continue;
        }
        if tokens[j].lower != w {
            continue;
        }
        // A comma-splice NP repeat ("He kicked the ball, the ball hit the window.") repeats the
        // same noun after the determiner; a restart replaces it.
        if tokens[i + 1].lower == tokens[j + 1].lower {
            continue;
        }
        // Require either mid-sentence position (after a verb/preposition) or a pause after the
        // abandoned word, so sentence-initial reduced relative clauses ("The man the dog bit ran
        // away.") do not trigger.
        let at_sent_start =
            i == 0 || tokens[i - 1].ends_sentence() || tokens[i].has_newline_before();
        if at_sent_start && !tokens[i + 1].ends_pause() {
            continue;
        }
        // Skip mid-sentence unpunctuated reduced relative clauses
        // ("Delete the file the script created last night.").
        if !tokens[i + 1].ends_pause()
            && matches!(w, "the" | "a" | "an")
            && j + 2 < n
            && !tokens[j + 1].ends_sentence()
            && !tokens[j + 1].ends_pause()
            && !tokens[j + 2].has_newline_before()
            && looks_like_rel_clause_verb(&tokens[j + 2].lower)
        {
            continue;
        }
        // Skip parenthetical apposition ("The founder, the CEO, joined"), comma lists
        // ("the logs, the metrics, and the traces"), and comma splices whose second noun phrase
        // opens a clause of its own ("Fix the bug, the release can wait.").
        if tokens[i + 1].ends_pause() {
            if tokens[j + 1].ends_pause() {
                continue;
            }
            if is_comma_splice_second_clause(tokens, i, j) {
                continue;
            }
            let list_end = (j + 5).min(n);
            if tokens[j + 1..list_end]
                .iter()
                .any(|t| matches!(t.lower.as_str(), "and" | "or"))
            {
                continue;
            }
        }
        cands.push(FalseStartCandidate {
            kind: FalseStartKind::Restart,
            start: i,
            end: j,
        });
    }

    cands
}

/// Returns true when a comma separates two noun phrases (`tokens[start..end]` and `tokens[end..]`)
/// inside a sentence and what follows the second noun phrase is a finite clause of its own
/// ("Fix the bug, the release can wait.", "Pack the tent, the car is outside.").
fn is_comma_splice_second_clause(tokens: &[FsToken<'_>], start: usize, end: usize) -> bool {
    if end <= start || end + 1 >= tokens.len() || !tokens[end - 1].ends_pause() {
        return false;
    }
    // Only reject when a clause already opened before `start` (e.g. "Fix the bug, ...").
    let sent_start = sentence_start(tokens, start);
    if start == sent_start {
        return false;
    }
    // Check `tokens[end + 1]` for a contracted verb ("the car's outside", "the battery's dead").
    let head = tokens[end + 1].lower.as_str();
    if head.ends_with("'s")
        || head.ends_with("'re")
        || head.ends_with("'ll")
        || head.ends_with("'ve")
        || head.ends_with("'d")
    {
        return true;
    }
    // Scan up to 3 tokens after `tokens[end + 1]` within the same clause (stopping at relative
    // pronouns like "that we set" or punctuation boundaries) for a finite verb or auxiliary.
    let limit = (end + 5).min(tokens.len());
    for tok in &tokens[(end + 2).min(tokens.len())..limit] {
        if tok.has_newline_before() {
            break;
        }
        let w = tok.lower.as_str();
        if matches!(
            w,
            "that"
                | "which"
                | "who"
                | "whom"
                | "whose"
                | "where"
                | "when"
                | "while"
                | "if"
                | "because"
                | "although"
                | "since"
                | "before"
                | "after"
                | "unless"
                | "until"
        ) {
            break;
        }
        if looks_like_clause_finite_verb(w) {
            return true;
        }
        if tok.ends_sentence() || tok.ends_pause() {
            break;
        }
    }
    false
}

fn looks_like_clause_finite_verb(word: &str) -> bool {
    if word.ends_with("n't") || REL_CLAUSE_VERBS.binary_search(&word).is_ok() {
        return true;
    }
    word.len() >= 4 && (word.ends_with("ed") || word.ends_with("es"))
}

fn looks_like_rel_clause_verb(word: &str) -> bool {
    if REL_CLAUSE_VERBS.binary_search(&word).is_ok() {
        return true;
    }
    word.len() >= 4 && (word.ends_with("ed") || word.ends_with("es"))
}

fn is_fronted_zero_relative_clause(tokens: &[FsToken<'_>], sent_start: usize, i: usize) -> bool {
    let mut clause_start = sent_start;
    for idx in (sent_start..i).rev() {
        if tokens[idx].ends_pause() {
            clause_start = idx + 1;
            break;
        }
    }
    while clause_start < i
        && crate::fillers::is_leading_discourse_opener(&tokens[clause_start].lower)
    {
        clause_start += 1;
    }
    if clause_start + 2 > i {
        return false;
    }
    if crate::fillers::is_safe_comma_content_opener(&tokens[clause_start].lower) {
        return false;
    }
    tokens[clause_start + 1..i].iter().any(|t| {
        INNER_RELATIVE_SUBJECTS
            .binary_search(&t.lower.as_str())
            .is_ok()
            || t.word.chars().next().is_some_and(char::is_uppercase)
    })
}

const INNER_RELATIVE_SUBJECTS: &[&str] = &[
    "a", "an", "he", "he'd", "he'll", "he's", "her", "his", "i", "i'd", "i'll", "i'm", "i've",
    "it", "it'd", "it'll", "it's", "its", "my", "our", "she", "she'd", "she'll", "she's", "that",
    "the", "their", "these", "they", "they'd", "they'll", "they're", "they've", "this", "those",
    "we", "we'd", "we'll", "we're", "we've", "you", "you'd", "you'll", "you're", "you've", "your",
];

fn is_ambiguous_comma_stutter(tokens: &[FsToken<'_>], i: usize, w: &str) -> bool {
    let n = tokens.len();
    if !w.bytes().all(|b| b.is_ascii_alphabetic() || b == b'\'') || w.len() < 2 {
        return false;
    }
    // Skip fronted subordinate/relative clauses ("If you're going to fail, fail fast.",
    // "If you see a draft, draft a reply.", "Whatever you build, build it to last.") and fronted
    // noun phrases with zero-relative clauses ("The files you need to copy, copy them to the
    // drive.", "Things I should buy, buy them tonight.").
    let sent_start = sentence_start(tokens, i);
    if sent_start < i {
        if tokens[sent_start..i]
            .iter()
            .any(|t| crate::fillers::is_subordinate_opener_word(&t.lower))
        {
            return false;
        }
        let first = tokens[sent_start].lower.as_str();
        let second = (sent_start + 1 < i).then(|| tokens[sent_start + 1].lower.as_str());
        if crate::fillers::starts_subordinate_clause(first, second) {
            return false;
        }
        if is_fronted_zero_relative_clause(tokens, sent_start, i) {
            return false;
        }
    }
    // Skip 3+ copy emphatic runs ("Row, row, row", "Work, work, work").
    if i > 0 && tokens[i - 1].lower == w {
        return false;
    }
    if i + 2 < n && tokens[i + 1].trailing == "," && tokens[i + 2].lower == w {
        return false;
    }
    // Skip sentence-final or standalone repeats and idiomatic "going, going, gone".
    if i + 2 >= n || tokens[i + 1].ends_sentence() {
        return false;
    }
    if w == "going" && tokens[i + 2].lower == "gone" {
        return false;
    }
    // Skip proper-name repeats ("New York, New York", "Nobu, Nobu").
    let first_upper = tokens[i]
        .word
        .chars()
        .next()
        .is_some_and(char::is_uppercase);
    let second_upper = tokens[i + 1]
        .word
        .chars()
        .next()
        .is_some_and(char::is_uppercase);
    if first_upper && second_upper {
        return false;
    }
    // Skip emphatic/grammatical/number doubles and common foreign words.
    if AMBIGUOUS_STUTTER_SKIP.binary_search(&w).is_ok() || crate::smart::is_foreign_word(w) {
        return false;
    }
    // Skip double "is" ("What it is, is...") and mentioned words ("say stop, stop").
    if w == "is" {
        return false;
    }
    if i > 0
        && !tokens[i - 1].ends_sentence()
        && matches!(
            tokens[i - 1].lower.as_str(),
            "say" | "says" | "said" | "saying" | "word" | "type" | "spell" | "write"
        )
    {
        return false;
    }
    true
}

fn match_cue(tokens: &[FsToken<'_>], start: usize, table: &[&[&str]]) -> Option<usize> {
    let n = tokens.len();
    for cue in table {
        let len = cue.len();
        if start + len > n {
            continue;
        }
        let mut ok = true;
        for (k, want) in cue.iter().enumerate() {
            let tok = &tokens[start + k];
            if tok.protected || tok.lower != *want || tok.ends_sentence() {
                ok = false;
                break;
            }
            if k > 0 && tok.has_newline_before() {
                ok = false;
                break;
            }
        }
        if ok {
            return Some(len);
        }
    }
    None
}

fn sentence_start(tokens: &[FsToken<'_>], idx: usize) -> usize {
    for k in (1..=idx).rev() {
        if tokens[k].has_newline_before() || tokens[k - 1].ends_sentence() {
            return k;
        }
    }
    0
}

fn find_anchor_before(
    tokens: &[FsToken<'_>],
    floor: usize,
    cue_start: usize,
    target_lower: &str,
    min_distance: usize,
) -> Option<usize> {
    if target_lower.is_empty() {
        return None;
    }
    for k in (floor..cue_start).rev() {
        if cue_start - k < min_distance {
            continue;
        }
        if tokens[k].lower == target_lower {
            return Some(k);
        }
    }
    None
}

fn render_without_span(tokens: &[FsToken<'_>], cut_start: usize, cut_end: usize) -> String {
    let started_sentence = cut_start == 0
        || tokens[cut_start - 1].ends_sentence()
        || tokens[cut_start].has_newline_before();
    let saved_gap = tokens[cut_start].gap_before;
    let saved_nl = tokens[cut_start].has_newline_before();

    let mut out = String::with_capacity(tokens.len() * 6);
    let mut first_written = true;

    for (idx, tok) in tokens.iter().enumerate() {
        if idx >= cut_start && idx < cut_end {
            continue;
        }
        if !first_written {
            if idx == cut_end && saved_nl && !tok.has_newline_before() {
                push_newlines(saved_gap, &mut out);
            } else if tok.has_newline_before() {
                push_newlines(tok.gap_before, &mut out);
            } else {
                out.push(' ');
            }
        }
        first_written = false;

        out.push_str(tok.leading);
        if idx == cut_end && started_sentence && !has_internal_uppercase(tok.word) {
            push_capitalized(tok.word, &mut out);
        } else {
            out.push_str(tok.word);
        }
        out.push_str(tok.trailing);
    }

    out
}

fn push_newlines(gap: &str, out: &mut String) {
    let count = gap.bytes().filter(|&b| b == b'\n').count().clamp(1, 2);
    for _ in 0..count {
        out.push('\n');
    }
}

fn has_internal_uppercase(word: &str) -> bool {
    word.chars().skip(1).any(char::is_uppercase)
}

fn push_capitalized(word: &str, out: &mut String) {
    let mut chars = word.chars();
    if let Some(first) = chars.next() {
        for uc in first.to_uppercase() {
            out.push(uc);
        }
        out.push_str(chars.as_str());
    }
}

fn tokenize(text: &str) -> Vec<FsToken<'_>> {
    let mut tokens = Vec::with_capacity(text.len() / 5 + 4);
    let mut cursor = 0;
    let mut in_dq = false;
    let mut in_cq = false;
    let mut in_bt = false;

    while cursor < text.len() {
        let gap_start = cursor;
        while cursor < text.len() {
            let ch = text[cursor..].chars().next().unwrap();
            if ch.is_whitespace() {
                cursor += ch.len_utf8();
            } else {
                break;
            }
        }
        let gap_end = cursor;
        if cursor >= text.len() {
            break;
        }

        let chunk_start = cursor;
        while cursor < text.len() {
            let ch = text[cursor..].chars().next().unwrap();
            if ch.is_whitespace() {
                break;
            }
            cursor += ch.len_utf8();
        }
        let chunk = &text[chunk_start..cursor];

        let started_protected = in_dq || in_cq || in_bt;
        let has_delim = chunk.contains('"')
            || chunk.contains('“')
            || chunk.contains('”')
            || chunk.contains('`');
        for ch in chunk.chars() {
            match ch {
                '"' => in_dq = !in_dq,
                '“' => in_cq = true,
                '”' => in_cq = false,
                '`' => in_bt = !in_bt,
                _ => {}
            }
        }
        let protected = started_protected || has_delim || in_dq || in_cq || in_bt;

        let lead_len = chunk
            .char_indices()
            .find(|(_, c)| !matches!(c, '"' | '“' | '‘' | '(' | '[' | '{'))
            .map_or(chunk.len(), |(idx, _)| idx);
        let after_lead = &chunk[lead_len..];
        let trail_rel = after_lead
            .char_indices()
            .rev()
            .find(|(_, c)| {
                !matches!(
                    c,
                    '.' | ','
                        | '!'
                        | '?'
                        | ';'
                        | ':'
                        | '…'
                        | '"'
                        | '”'
                        | ')'
                        | ']'
                        | '}'
                        | '—'
                        | '–'
                )
            })
            .map_or(0, |(idx, c)| idx + c.len_utf8());

        let leading = &chunk[..lead_len];
        let word = &after_lead[..trail_rel];
        let trailing = &after_lead[trail_rel..];
        let lower = word.replace('’', "'").to_lowercase();

        tokens.push(FsToken {
            gap_before: &text[gap_start..gap_end],
            leading,
            word,
            lower,
            trailing,
            protected,
        });
    }

    tokens
}

fn normalized_token_words(tokens: &[FsToken<'_>]) -> Vec<String> {
    tokens
        .iter()
        .map(|t| t.lower.trim_matches('\'').to_owned())
        .collect()
}

fn normalized_str_words(text: &str) -> Vec<String> {
    tokenize(text)
        .into_iter()
        .map(|t| t.lower.trim_matches('\'').to_owned())
        .collect()
}

fn has_meta_or_markup(raw: &str, cand: &str) -> bool {
    let raw_lower = raw.to_lowercase();
    let cand_lower = cand.to_lowercase();
    for marker in ["<transcript>", "</transcript>", "```", "**"] {
        if cand_lower.contains(marker) && !raw_lower.contains(marker) {
            return true;
        }
    }
    false
}

const ERASURE_CUES: &[&[&str]] = &[&["wait", "never", "mind"], &["scratch", "that"]];

const CLAUSE_OPENING_PRONOUNS: &[&str] = &[
    "don't", "he", "he'd", "he'll", "he's", "i", "i'd", "i'll", "i'm", "i've", "it", "it'd",
    "it'll", "it's", "let's", "please", "she", "she'd", "she'll", "she's", "they", "they'd",
    "they'll", "they're", "they've", "we", "we'd", "we'll", "we're", "we've", "you", "you'd",
    "you'll", "you're", "you've",
];

const CLAUSE_OPENING_IMPERATIVES: &[&str] = &[
    "add", "archive", "ask", "book", "build", "buy", "call", "cancel", "check", "clean", "close",
    "copy", "create", "delete", "deploy", "disable", "drop", "edit", "email", "enable", "find",
    "fix", "forget", "get", "give", "go", "keep", "kill", "launch", "leave", "list", "make",
    "merge", "move", "open", "page", "pay", "ping", "pull", "push", "put", "read", "reboot",
    "rebuild", "refactor", "remove", "rename", "reply", "reset", "restart", "revert", "review",
    "run", "save", "schedule", "send", "set", "share", "ship", "show", "skip", "start", "stop",
    "switch", "take", "tell", "test", "try", "update", "upload", "use", "wait", "write",
];

const FUNCTION_ANCHOR_BLOCKERS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "but", "by", "can", "could", "did", "do", "does",
    "for", "from", "had", "has", "have", "he", "her", "him", "his", "i", "if", "in", "into", "is",
    "it", "its", "may", "me", "might", "must", "my", "no", "not", "of", "on", "or", "our", "she",
    "should", "so", "that", "the", "their", "them", "then", "there", "these", "they", "this",
    "those", "to", "us", "was", "we", "were", "will", "with", "would", "you", "your",
];

const EPISTEMIC_SPLICE_BLOCKERS: &[&str] = &[
    "assumed",
    "believed",
    "expected",
    "feared",
    "figured",
    "guessed",
    "heard",
    "hoped",
    "meant",
    "remembered",
    "supposed",
    "thought",
    "wished",
    "wondered",
    "worried",
];

const REL_CLAUSE_VERBS: &[&str] = &[
    "am", "are", "became", "began", "begins", "bought", "bound", "breaks", "broke", "brought",
    "builds", "built", "calls", "came", "can", "caught", "checks", "chose", "comes", "could",
    "did", "dies", "do", "does", "done", "drank", "drops", "drove", "ends", "fails", "falls",
    "feels", "fell", "felt", "finds", "flew", "forgot", "found", "froze", "gave", "gets", "gives",
    "goes", "got", "grew", "grows", "had", "has", "have", "heard", "held", "hid", "holds", "is",
    "keeps", "kept", "knew", "knows", "leads", "led", "left", "looks", "made", "makes", "may",
    "means", "met", "might", "must", "needs", "paid", "put", "puts", "ran", "read", "reads",
    "rode", "rose", "runs", "said", "sang", "sank", "saw", "says", "seems", "sends", "sent", "set",
    "sets", "shall", "shook", "should", "shows", "sits", "sold", "spent", "spoke", "sprang",
    "stands", "starts", "stays", "stole", "stood", "stops", "swam", "swore", "takes", "taught",
    "tells", "thinks", "thought", "threw", "told", "took", "waits", "wants", "was", "went", "were",
    "will", "woke", "won", "wore", "works", "would", "writes", "wrote",
];

const AMBIGUOUS_STUTTER_SKIP: &[&str] = &[
    "again",
    "billion",
    "blah",
    "bye",
    "done",
    "down",
    "eight",
    "eighteen",
    "eighty",
    "eleven",
    "etc",
    "far",
    "fifteen",
    "fifty",
    "five",
    "forty",
    "four",
    "fourteen",
    "go",
    "gone",
    "ha",
    "had",
    "hello",
    "help",
    "hey",
    "hundred",
    "knock",
    "la",
    "long",
    "love",
    "many",
    "million",
    "more",
    "much",
    "never",
    "nine",
    "nineteen",
    "ninety",
    "no",
    "now",
    "oh",
    "ok",
    "okay",
    "one",
    "please",
    "ready",
    "really",
    "seven",
    "seventeen",
    "seventy",
    "six",
    "sixteen",
    "sixty",
    "so",
    "sorry",
    "stop",
    "sure",
    "ten",
    "that",
    "thirteen",
    "thirty",
    "thousand",
    "three",
    "too",
    "twelve",
    "twenty",
    "two",
    "up",
    "very",
    "wait",
    "way",
    "well",
    "yes",
    "zero",
];

const STRONG_CUES: &[&[&str]] = &[
    &["wait", "never", "mind"],
    &["wait", "no"],
    &["no", "wait"],
    &["oh", "wait"],
    &["scratch", "that"],
    &["never", "mind"],
    &["no", "actually"],
    &["no", "sorry"],
    &["sorry", "no"],
    &["i", "meant"],
    &["or", "rather"],
];

const SOFT_CUES: &[&[&str]] = &[&["i", "mean"], &["sorry"], &["actually"]];

const RESTART_ANCHORS: &[&str] = &[
    "a", "an", "her", "his", "its", "my", "our", "that", "the", "their", "these", "this", "those",
    "your",
];

const PREP_RESTART_ANCHORS: &[&str] =
    &["at", "for", "from", "in", "into", "of", "on", "to", "with"];

const DITRANSITIVE_VERBS: &[&str] = &[
    "appoint",
    "appointed",
    "ask",
    "asked",
    "assign",
    "assigned",
    "award",
    "bought",
    "bring",
    "brought",
    "buy",
    "call",
    "called",
    "consider",
    "considered",
    "cook",
    "cost",
    "declare",
    "declared",
    "deny",
    "elect",
    "elected",
    "email",
    "emailed",
    "find",
    "found",
    "gave",
    "get",
    "give",
    "given",
    "got",
    "grant",
    "hand",
    "handed",
    "keep",
    "kept",
    "leave",
    "left",
    "lend",
    "lent",
    "made",
    "mail",
    "mailed",
    "make",
    "name",
    "named",
    "offer",
    "offered",
    "owe",
    "owed",
    "paid",
    "pass",
    "passed",
    "pay",
    "promise",
    "read",
    "save",
    "saved",
    "sell",
    "send",
    "sent",
    "serve",
    "show",
    "showed",
    "sold",
    "spare",
    "taught",
    "teach",
    "tell",
    "text",
    "texted",
    "throw",
    "told",
    "write",
    "wrote",
];

const CLEAN_FALSE_START_PROMPT: &str = "You remove ONLY accidental false starts, self-corrections, or single-clause stutters from a speech transcript.\n\
Edit ONLY when the speaker:\n\
1. Abandons a partial phrase and immediately restarts with the same determiner or preposition \
(e.g. 'the staging the production cluster' -> 'the production cluster', 'the alpha, the beta build' -> 'the beta build'), OR\n\
2. Retracts what they just said using a correction cue (scratch that, never mind, wait no, no wait, \
oh wait, I mean, I meant, sorry, no actually, or rather) and says the replacement, OR\n\
3. Accidentally stutters the exact same word twice across a comma inside ONE clause \
(e.g. 'The server, server restarted.' -> 'The server restarted.', 'Check, check the battery.' -> 'Check the battery.').\n\
Rules:\n\
- Delete ONLY the abandoned words (and cue) or accidental repeated word. Keep every other word verbatim.\n\
- NEVER delete a word that ends one clause and starts the next clause (noun then verb across a comma). Return UNCHANGED.\n\
- NEVER delete poetic/emphatic repeats, relative clauses, double objects, appositions, lists, or narrative contrasts. Return UNCHANGED.\n\
- Output ONLY the transcript text.\n\
Examples:\n\
<transcript>\nDeploy those temp those prod workers now\n</transcript>\n\
Deploy those prod workers now\n\
<transcript>\nCheck the alpha, the beta build.\n</transcript>\n\
Check the beta build.\n\
<transcript>\nThe server, server restarted twice.\n</transcript>\n\
The server restarted twice.\n\
<transcript>\nCheck, check the battery level.\n</transcript>\n\
Check the battery level.\n\
<transcript>\nIf you need a copy, copy the template.\n</transcript>\n\
If you need a copy, copy the template.\n\
<transcript>\nPick a lock, lock the door behind you.\n</transcript>\n\
Pick a lock, lock the door behind you.\n\
<transcript>\nFire, fire everywhere.\n</transcript>\n\
Fire, fire everywhere.\n\
<transcript>\nSet the mode to red, sorry, blue.\n</transcript>\n\
Set the mode to blue.\n\
<transcript>\nWait for 5, no wait, 15 minutes.\n</transcript>\n\
Wait for 15 minutes.\n\
<transcript>\nThe fee is ten dollars, or rather, twelve dollars.\n</transcript>\n\
The fee is twelve dollars.\n\
<transcript>\nI assumed it was closed, no, actually it is open.\n</transcript>\n\
I assumed it was closed, no, actually it is open.\n";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_search_tables_are_strictly_sorted() {
        for table in [
            RESTART_ANCHORS,
            PREP_RESTART_ANCHORS,
            DITRANSITIVE_VERBS,
            CLAUSE_OPENING_PRONOUNS,
            CLAUSE_OPENING_IMPERATIVES,
            FUNCTION_ANCHOR_BLOCKERS,
            EPISTEMIC_SPLICE_BLOCKERS,
            REL_CLAUSE_VERBS,
            INNER_RELATIVE_SUBJECTS,
            AMBIGUOUS_STUTTER_SKIP,
        ] {
            assert!(
                table.windows(2).all(|pair| pair[0] < pair[1]),
                "unsorted table: {table:?}"
            );
        }
    }

    #[test]
    fn accept_guard_accepts_anchored_cuts_and_rejects_bad_edits() {
        // Valid restart cut: exact [those temp] removed.
        assert_eq!(
            accept_clean_false_start_output(
                "Deploy those temp those workers that we named on Monday",
                "Deploy those workers that we named on Monday"
            ),
            Some("Deploy those workers that we named on Monday".to_owned())
        );
        // Rejects wrong-side deletion ("bash rules" kept "bash", dropped second "those").
        assert_eq!(
            accept_clean_false_start_output(
                "Deploy those temp those workers that we named on Monday",
                "Deploy those temp workers that we named on Monday"
            ),
            None
        );
        // Rejects deleting replacement ("Update that endpoint.").
        assert_eq!(
            accept_clean_false_start_output(
                "Update that old, that new endpoint.",
                "Update that endpoint."
            ),
            None
        );
        // Rejects deleting replacement after "never mind" ("Delete the cache.").
        assert_eq!(
            accept_clean_false_start_output(
                "Delete the cache, never mind, keep the cache.",
                "Delete the cache."
            ),
            None
        );
        // Accepts valid cut before "never mind" and capitalizes sentence start.
        assert_eq!(
            accept_clean_false_start_output(
                "Delete the cache, never mind, keep the cache.",
                "Keep the cache."
            ),
            Some("Keep the cache.".to_owned())
        );
        // Rejects deleting only the cue without deleting any abandoned fragment.
        assert_eq!(
            accept_clean_false_start_output(
                "I checked the logs, I mean, they looked fine.",
                "I checked the logs, they looked fine."
            ),
            None
        );
        // Rejects rewording or adding words.
        assert_eq!(
            accept_clean_false_start_output(
                "Let's meet Tuesday, I mean Wednesday.",
                "Let's get together Wednesday."
            ),
            None
        );
        // Preserves exact original casing/punctuation from rules_text even if model alters it.
        assert_eq!(
            accept_clean_false_start_output(
                "Deploy those temp those T3 workers that we named",
                "deploy those t3 workers that we named."
            ),
            Some("Deploy those T3 workers that we named".to_owned())
        );
        // Accepts guarded single-copy deletion for ambiguous comma-joined stutters.
        assert_eq!(
            accept_clean_false_start_output(
                "The build, build failed on Linux.",
                "The build failed on Linux."
            ),
            Some("The build failed on Linux.".to_owned())
        );
        assert_eq!(
            accept_clean_false_start_output(
                "Open, open the settings panel.",
                "Open the settings panel."
            ),
            Some("Open the settings panel.".to_owned())
        );
        // Never cuts narrative "I thought ... no, actually ..." in rules or via epistemic splice.
        assert_eq!(
            remove_safe_false_starts("I thought it was broken, no, actually it is fine."),
            "I thought it was broken, no, actually it is fine."
        );
        assert_eq!(
            accept_clean_false_start_output(
                "I thought it was broken, no actually, it is fine.",
                "I thought it is fine."
            ),
            None
        );
        // Tightened detector stays quiet on reduced relatives, parallel lists, comma splices,
        // repeated "sorry", literal "scratch that <noun>", and non-English text.
        for quiet in [
            "Delete the file the script created last night.",
            "For the team, for the company, for our customers.",
            "He kicked the ball, the ball hit the window.",
            "Check the logs, the logs will tell you.",
            "The dog chased the cat, the cat chased the mouse.",
            "Sorry, sorry, I didn't see you there.",
            "I thought it was broken, no, actually it is fine.",
            "Il a dit oui, oui, bien sûr.",
            "Er sagte ja, ja, das stimmt.",
            "Si, si, capisco perfettamente.",
        ] {
            assert!(
                !has_false_start_candidate(quiet),
                "detector unexpectedly fired on: {quiet}"
            );
        }
        // "scratch that area" is a literal verb phrase, not a StrongCue; only AmbiguousStutter
        // for "scratch, scratch" may be considered.
        assert!(
            !detect_false_start_candidates(
                "If you see a scratch, scratch that area lightly with the polish."
            )
            .iter()
            .any(|c| c.kind == FalseStartKind::StrongCue)
        );
    }
}
