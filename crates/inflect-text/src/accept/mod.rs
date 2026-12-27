use crate::common_words::is_common_english_word;
use crate::fillers::{
    drops_a_foreign_not, drops_a_hesitation_word, drops_a_named_word, remove_fillers,
    without_what_was_taken_back,
};
use crate::smart::{Formatting, is_code};
use inflect_core::ModeKind;

mod cuts;
mod dictation;
mod mail;
mod own_words;
mod prompt;
mod tidy;

pub use cuts::{ModelRewrite, cuts_from_model, is_messy, model_may_cut, rewrite_from_model};
use cuts::{leaves_out_a_sentence, loses_more_than_talk};
pub use dictation::{dictation_model_may_help, edit_from_dictation_model};
pub(crate) use prompt::{
    asks_for_an_action, ends_in_a_title, lower_words, so_says_what_for, without_opener, word_spans,
    word_stem,
};
use prompt::{check_prompt_output, dropped_qualifier, lost_a_question};
pub use tidy::capitalized;
pub(crate) use tidy::{cut_spoken_fluff, split_sentences};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    Empty,
    PreambleOrMeta,
    AnsweredInput,
    LengthDrift,
    ChangedNumbers,
    ChangedNegation,
    ChangedLiteral,
    /// Dropped a line break or numbered line that smart formatting wrote.
    LostLayout,
    /// Moved, merged, dropped or reworded an item of a list that smart formatting wrote.
    ChangedListItem,
    DroppedName,
    /// A Prompt edit left out a word of the request that is not fluff.
    DroppedContent,
    AddedContent,
    AddedMarkup,
    /// A Prompt edit stated a claim the speaker hedged ("I think", "maybe") as fact.
    ChangedCertainty,
    /// A Prompt or Professional edit gave the speaker's words to another person ("I" for "you").
    ChangedActor,
    /// A Prompt edit moved a word, traded it for another, or split or joined sentences so that a
    /// part holds for something else.
    ChangedOrder,
    /// The dictation corrects itself ("90, no wait, 19"), and a Prompt edit of it is not used.
    SelfCorrection,
}

impl RejectReason {
    /// A name for logs and scores.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::PreambleOrMeta => "preamble_or_meta",
            Self::AnsweredInput => "answered_input",
            Self::LengthDrift => "length_drift",
            Self::ChangedNumbers => "changed_numbers",
            Self::ChangedNegation => "changed_negation",
            Self::ChangedLiteral => "changed_literal",
            Self::LostLayout => "lost_layout",
            Self::ChangedListItem => "changed_list_item",
            Self::DroppedName => "dropped_name",
            Self::DroppedContent => "dropped_content",
            Self::AddedContent => "added_content",
            Self::AddedMarkup => "added_markup",
            Self::ChangedCertainty => "changed_certainty",
            Self::ChangedActor => "changed_actor",
            Self::ChangedOrder => "changed_order",
            Self::SelfCorrection => "self_correction",
        }
    }

    /// The same name for a rewrite that was used in part, so a log tells the two apart.
    pub const fn as_str_for_part(self) -> &'static str {
        match self {
            Self::Empty => "partly_empty",
            Self::PreambleOrMeta => "partly_preamble_or_meta",
            Self::AnsweredInput => "partly_answered_input",
            Self::LengthDrift => "partly_length_drift",
            Self::ChangedNumbers => "partly_changed_numbers",
            Self::ChangedNegation => "partly_changed_negation",
            Self::ChangedLiteral => "partly_changed_literal",
            Self::LostLayout => "partly_lost_layout",
            Self::ChangedListItem => "partly_changed_list_item",
            Self::DroppedName => "partly_dropped_name",
            Self::DroppedContent => "partly_dropped_content",
            Self::AddedContent => "partly_added_content",
            Self::AddedMarkup => "partly_added_markup",
            Self::ChangedCertainty => "partly_changed_certainty",
            Self::ChangedActor => "partly_changed_actor",
            Self::ChangedOrder => "partly_changed_order",
            Self::SelfCorrection => "partly_self_correction",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AcceptanceDecision {
    Accept(String),
    Reject(RejectReason),
}

/// Decides whether a model's edit of `raw` may replace the rules text. `formatting` is the
/// setting `raw` was prepared with: only smart formatting writes a layout the edit must keep.
pub fn check_model_output(
    raw: &str,
    candidate: &str,
    mode: &ModeKind,
    formatting: Formatting,
) -> AcceptanceDecision {
    // What the speaker took back and announced may be missing from the edit, and nothing else.
    let meant = if formatting == Formatting::Foreign || matches!(mode, ModeKind::Raw) {
        std::borrow::Cow::Borrowed(raw)
    } else {
        without_what_was_taken_back(raw)
    };
    let raw_trim = meant.trim();
    let cand = candidate.trim();

    if raw_trim.is_empty() || cand.is_empty() {
        return AcceptanceDecision::Reject(RejectReason::Empty);
    }

    // "Um" and "er" are words in other languages, and the checks below know only English for "not".
    if formatting == Formatting::Foreign
        && (drops_a_hesitation_word(raw_trim, cand) || drops_a_foreign_not(raw_trim, cand))
    {
        return AcceptanceDecision::Reject(RejectReason::DroppedContent);
    }

    if matches!(mode, ModeKind::Prompt) {
        return check_prompt_output(raw_trim, cand, formatting);
    }

    if has_preamble_or_meta(raw_trim, cand) {
        return AcceptanceDecision::Reject(RejectReason::PreambleOrMeta);
    }

    if has_added_markup(raw_trim, cand, mode) {
        return AcceptanceDecision::Reject(RejectReason::AddedMarkup);
    }

    if looks_like_answered_input(raw_trim, cand, mode) {
        return AcceptanceDecision::Reject(RejectReason::AnsweredInput);
    }

    if literals_changed(raw_trim, cand) {
        return AcceptanceDecision::Reject(RejectReason::ChangedLiteral);
    }

    if formatting == Formatting::Smart && lost_layout(raw_trim, cand) {
        return AcceptanceDecision::Reject(RejectReason::LostLayout);
    }

    if formatting == Formatting::Smart && list_item_changed(raw_trim, cand, mode) {
        return AcceptanceDecision::Reject(RejectReason::ChangedListItem);
    }

    if dropped_name(raw_trim, cand, mode) {
        return AcceptanceDecision::Reject(RejectReason::DroppedName);
    }

    if numbers_changed(raw_trim, cand) {
        return AcceptanceDecision::Reject(RejectReason::ChangedNumbers);
    }

    if negations_changed(raw_trim, cand) {
        return AcceptanceDecision::Reject(RejectReason::ChangedNegation);
    }

    if length_drifted(raw_trim, cand) {
        return AcceptanceDecision::Reject(RejectReason::LengthDrift);
    }

    if added_content(raw_trim, cand, mode, same_word_family) {
        return AcceptanceDecision::Reject(RejectReason::AddedContent);
    }

    // The rules know a "you know" without its pauses too, and what they cut is no part of this.
    let talk = remove_fillers(raw_trim).unwrap_or_else(|_| raw_trim.to_owned());
    if !matches!(mode, ModeKind::Custom { .. }) && loses_more_than_talk(&talk, cand) {
        return AcceptanceDecision::Reject(RejectReason::DroppedContent);
    }

    if matches!(mode, ModeKind::Professional) {
        if lost_a_question(raw_trim, cand) {
            return AcceptanceDecision::Reject(RejectReason::AnsweredInput);
        }
        if dropped_qualifier(raw_trim, cand)
            || dropped_logic(raw_trim, cand)
            || drops_a_named_word(raw_trim, cand)
            || leaves_out_a_sentence(raw_trim, cand)
            || mail::loses_a_word(raw_trim, cand)
        {
            return AcceptanceDecision::Reject(RejectReason::DroppedContent);
        }
        if mail::changes_who(raw_trim, cand) {
            return AcceptanceDecision::Reject(RejectReason::ChangedActor);
        }
        let Some(quoted) = mail::with_quotes_of(raw_trim, cand) else {
            return AcceptanceDecision::Reject(RejectReason::ChangedLiteral);
        };
        return AcceptanceDecision::Accept(mail::with_contractions_of(raw_trim, &quoted));
    }

    AcceptanceDecision::Accept(cand.to_owned())
}

/// Words that say how two parts of a text hang together, with the ones that say the same.
const LOGIC: &[&[&str]] = &[
    &[
        "but", "however", "yet", "though", "although", "while", "still",
    ],
    &["because", "since", "as", "due"],
    &["unless", "except", "without"],
    &["if", "whether", "when", "should", "once"],
    &["or", "nor", "either"],
    &["although", "though", "but", "however", "while", "despite"],
];

/// An edit has fewer words of one kind of `LOGIC` than what was said without its repeats, so a
/// reason became a claim or a condition an order.
fn dropped_logic(said: &str, wrote: &str) -> bool {
    let kept = remove_fillers(said).unwrap_or_else(|_| said.to_owned());
    if dropped_conclusion(&kept, wrote) {
        return true;
    }
    let (said, wrote) = (expanded_words(&kept), expanded_words(wrote));
    LOGIC.iter().any(|kind| {
        let heads = |word: &&String| word.as_str() == kind[0];
        let same = |word: &&String| kind.contains(&word.as_str());
        let said_so = said.iter().filter(heads).count();
        said_so > 0 && wrote.iter().filter(same).count() < said_so
    })
}

/// "It is full. So put it down" became two facts, or "so it doesn't tip over" a claim. A "so" that
/// opens the dictation has nothing to conclude from, and one before a request only leads in.
fn dropped_conclusion(said: &str, wrote: &str) -> bool {
    let concludes = split_sentences(said)
        .iter()
        .enumerate()
        .map(|(at, sentence)| {
            let words = lower_words(sentence.text);
            (0..words.len())
                .filter(|&so| words[so] == "so")
                .filter(|&so| {
                    let rest = &words[so + 1..];
                    let next = rest.first().map_or("", String::as_str);
                    so_says_what_for(rest)
                        || (at > 0 && so == 0 && !ONLY_LEADS_TO.contains(&next) && !next.is_empty())
                })
                .count()
        })
        .sum::<usize>();
    concludes > 0
        && lower_words(wrote)
            .iter()
            .filter(|word| {
                matches!(
                    word.as_str(),
                    "so" | "therefore" | "thus" | "hence" | "accordingly" | "consequently"
                )
            })
            .count()
            < concludes
}

/// What a "so" that says nothing stands before: a request, another word like it, or its own
/// phrase ("so far").
const ONLY_LEADS_TO: &[&str] = &[
    "yeah",
    "okay",
    "ok",
    "basically",
    "anyway",
    "like",
    "um",
    "uh",
    "far",
    "can",
    "could",
    "would",
    "will",
    "please",
    "what",
    "how",
    "why",
    "where",
    "when",
    "who",
    "is",
    "are",
    "do",
    "does",
    "did",
    "much",
    "many",
    "good",
];

pub fn accept_model_output(
    raw: &str,
    candidate: &str,
    mode: &ModeKind,
    formatting: Formatting,
) -> Option<String> {
    match check_model_output(raw, candidate, mode, formatting) {
        AcceptanceDecision::Accept(text) => Some(text),
        AcceptanceDecision::Reject(_) => None,
    }
}

pub(crate) fn has_preamble_or_meta(raw: &str, cand: &str) -> bool {
    let raw_lower = raw.to_lowercase();
    let cand_lower = cand.to_lowercase();

    for tag in ["<transcript>", "</transcript>"] {
        if cand_lower.contains(tag) && !raw_lower.contains(tag) {
            return true;
        }
    }

    let raw_stripped = strip_leading_fillers(&raw_lower);
    for prefix in PREAMBLE_PREFIXES {
        if cand_lower.starts_with(prefix) && !raw_stripped.starts_with(prefix) {
            return true;
        }
    }

    for suffix_marker in [
        "\n\nnote:",
        "\n\ni removed",
        "\n\nchanges made:",
        "\n\nlet me know if",
    ] {
        if cand_lower.contains(suffix_marker) && !raw_lower.contains(suffix_marker) {
            return true;
        }
    }

    false
}

fn strip_leading_fillers(lower: &str) -> &str {
    let mut s = lower.trim_start();
    loop {
        let mut advanced = false;
        for filler in [
            "um ", "um, ", "uh ", "uh, ", "so ", "so, ", "well ", "well, ",
        ] {
            if let Some(rest) = s.strip_prefix(filler) {
                s = rest.trim_start();
                advanced = true;
                break;
            }
        }
        if !advanced {
            return s;
        }
    }
}

pub(crate) fn has_added_markup(raw: &str, cand: &str, _mode: &ModeKind) -> bool {
    for marker in ["```", "**", "<strong>", "</strong>"] {
        if cand.contains(marker) && !raw.contains(marker) {
            return true;
        }
    }
    false
}

fn looks_like_answered_input(raw: &str, cand: &str, mode: &ModeKind) -> bool {
    let raw_lower = raw.to_lowercase();
    let cand_lower = cand.to_lowercase();

    for refusal in REFUSAL_PHRASES {
        if cand_lower.contains(refusal) && !raw_lower.contains(refusal) {
            return true;
        }
    }

    let raw_content = content_words(raw);
    let cand_content = content_words(cand);

    // A Prompt edit may state "Can you fix it?" as "Fix it.": `lost_a_question` checks it.
    let raw_is_question = is_question_text(raw) && !matches!(mode, ModeKind::Prompt);
    if raw_is_question && !cand.contains('?') {
        let novel_count = cand_content
            .iter()
            .filter(|w| !matches_any_word(w, &raw_content))
            .count();
        if novel_count > 0 {
            return true;
        }
    }

    if raw_content.len() >= 2 && cand_content.len() >= 4 {
        let preserved = raw_content
            .iter()
            .filter(|w| matches_any_word(w, &cand_content))
            .count();
        let novel = cand_content
            .iter()
            .filter(|w| !matches_any_word(w, &raw_content))
            .count();

        let (min_preserved_pct, max_novel_pct) = match mode {
            ModeKind::Custom { .. } => (25, 70),
            ModeKind::Raw
            | ModeKind::Clean
            | ModeKind::Professional
            | ModeKind::Casual
            | ModeKind::Prompt => (50, 50),
        };
        let preserved_pct = preserved * 100 / raw_content.len();
        let novel_pct = novel * 100 / cand_content.len();
        if preserved_pct < min_preserved_pct && novel_pct > max_novel_pct {
            return true;
        }
    }

    false
}

fn is_question_text(text: &str) -> bool {
    if text.trim_end().ends_with('?') {
        return true;
    }
    let lower = text.to_lowercase();
    let stripped = strip_leading_fillers(&lower);
    let mut words = stripped
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\''));
    let Some(first) = words.next() else {
        return false;
    };
    let second = words.next();
    match first {
        "what" | "where" | "when" | "why" | "how" | "who" | "which" => matches!(
            second,
            Some(
                "is" | "are"
                    | "was"
                    | "were"
                    | "do"
                    | "does"
                    | "did"
                    | "can"
                    | "could"
                    | "would"
                    | "should"
                    | "will"
                    | "have"
                    | "has"
            )
        ),
        "can" | "could" | "would" | "should" | "will" | "do" | "does" | "did" | "is" | "are" => {
            matches!(
                second,
                Some("you" | "we" | "they" | "it" | "there" | "the" | "i")
            )
        }
        _ => false,
    }
}

fn content_words(text: &str) -> Vec<String> {
    expanded_words(text)
        .into_iter()
        .filter(|w| !STOP_AND_FILLER_WORDS.contains(&w.as_str()) && w.len() >= 2)
        .collect()
}

fn matches_any_word(word: &str, pool: &[String]) -> bool {
    pool.iter().any(|other| {
        other == word
            || (word.len() >= 4
                && other.len() >= 4
                && (word.starts_with(other.as_str()) || other.starts_with(word)))
    })
}

fn numbers_changed(raw: &str, cand: &str) -> bool {
    let mut raw_nums = extract_numbers(raw);
    let mut cand_nums = extract_numbers(cand);
    raw_nums.sort();
    cand_nums.sort();
    if raw_nums == cand_nums {
        return false;
    }

    let raw_words = expanded_words(raw);
    let cand_words = expanded_words(cand);

    let mut i = 0;
    let mut j = 0;
    while i < raw_nums.len() && j < cand_nums.len() {
        if raw_nums[i] == cand_nums[j] {
            i += 1;
            j += 1;
        } else if raw_nums[i] < cand_nums[j] {
            if !number_present_as_word(&raw_nums[i], &cand_words) {
                return true;
            }
            i += 1;
        } else {
            if !number_present_as_word(&cand_nums[j], &raw_words) {
                return true;
            }
            j += 1;
        }
    }
    while i < raw_nums.len() {
        if !number_present_as_word(&raw_nums[i], &cand_words) {
            return true;
        }
        i += 1;
    }
    while j < cand_nums.len() {
        if !number_present_as_word(&cand_nums[j], &raw_words) {
            return true;
        }
        j += 1;
    }

    false
}

fn extract_numbers(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut out = Vec::new();
    let mut i = 0;

    while i < n {
        if bytes[i].is_ascii_digit() {
            let mut token = String::new();
            while i < n {
                let b = bytes[i];
                if b.is_ascii_digit() {
                    token.push(b as char);
                    i += 1;
                } else if b == b','
                    && i + 3 < n
                    && bytes[i + 1].is_ascii_digit()
                    && bytes[i + 2].is_ascii_digit()
                    && bytes[i + 3].is_ascii_digit()
                {
                    i += 1;
                } else if matches!(b, b'.' | b':') && i + 1 < n && bytes[i + 1].is_ascii_digit() {
                    token.push(b as char);
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(token);
        } else {
            i += 1;
        }
    }

    out
}

fn number_present_as_word(num: &str, words: &[String]) -> bool {
    let Ok(val) = num.parse::<u32>() else {
        return false;
    };
    let Some(word) = small_number_word(val) else {
        return false;
    };
    words.iter().any(|w| w == word)
}

fn small_number_word(n: u32) -> Option<&'static str> {
    match n {
        0 => Some("zero"),
        1 => Some("one"),
        2 => Some("two"),
        3 => Some("three"),
        4 => Some("four"),
        5 => Some("five"),
        6 => Some("six"),
        7 => Some("seven"),
        8 => Some("eight"),
        9 => Some("nine"),
        10 => Some("ten"),
        11 => Some("eleven"),
        12 => Some("twelve"),
        13 => Some("thirteen"),
        14 => Some("fourteen"),
        15 => Some("fifteen"),
        16 => Some("sixteen"),
        17 => Some("seventeen"),
        18 => Some("eighteen"),
        19 => Some("nineteen"),
        20 => Some("twenty"),
        30 => Some("thirty"),
        40 => Some("forty"),
        50 => Some("fifty"),
        60 => Some("sixty"),
        70 => Some("seventy"),
        80 => Some("eighty"),
        90 => Some("ninety"),
        100 => Some("hundred"),
        1000 => Some("thousand"),
        _ => None,
    }
}

fn negations_changed(raw: &str, cand: &str) -> bool {
    let raw_words = expanded_words(raw);
    let cand_words = expanded_words(cand);

    let mut raw_negs: Vec<&str> = raw_words
        .iter()
        .map(String::as_str)
        .filter(|w| NEGATION_WORDS.contains(w))
        .collect();
    let mut cand_negs: Vec<&str> = cand_words
        .iter()
        .map(String::as_str)
        .filter(|w| NEGATION_WORDS.contains(w))
        .collect();
    raw_negs.sort_unstable();
    cand_negs.sort_unstable();
    if raw_negs != cand_negs {
        return true;
    }

    if raw_negs.is_empty() {
        return false;
    }

    let mut raw_targets = negation_targets(&raw_words);
    let mut cand_targets = negation_targets(&cand_words);
    raw_targets.sort();
    cand_targets.sort();
    raw_targets != cand_targets
}

fn negation_targets(words: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        if NEGATION_WORDS.contains(&w.as_str()) {
            let target = words[i + 1..]
                .iter()
                .find(|next| !STOP_AND_FILLER_WORDS.contains(&next.as_str()))
                .cloned()
                .unwrap_or_default();
            out.push((w.clone(), target));
        }
    }
    out
}

fn literals_changed(raw: &str, cand: &str) -> bool {
    let norm_cand = normalize_quotes(cand);
    // Quote marks say where the words of another begin and end, which only the speaker knows.
    if norm_cand.matches('"').count() > normalize_quotes(raw).matches('"').count() {
        return true;
    }
    for quoted in extract_delimited(&normalize_quotes(raw), '"') {
        if !norm_cand.contains(&quoted) {
            return true;
        }
    }
    for code in extract_delimited(raw, '`') {
        if !cand.contains(&code) {
            return true;
        }
    }
    for token in extract_code_like_tokens(raw) {
        if !cand.contains(&token) {
            return true;
        }
    }
    false
}

/// The model reads the transcript after smart formatting, which may have broken it into lines
/// and numbered a list from the speaker's cues. An edit must keep every line break and every
/// numbered line. A transcript with neither is unaffected.
fn lost_layout(raw: &str, cand: &str) -> bool {
    let numbered = |text: &str| {
        text.lines()
            .filter(|line| {
                let line = line.trim_start();
                let digits = line.bytes().take_while(u8::is_ascii_digit).count();
                digits > 0 && line[digits..].starts_with(". ")
            })
            .count()
    };
    let breaks = |text: &str| text.matches('\n').count();
    breaks(cand) < breaks(raw) || numbered(cand) < numbered(raw)
}

/// The numbered lines of a text, in order, as (number, the line after "N. ").
fn numbered_items(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            let rest = line[digits..].strip_prefix(". ")?;
            (digits > 0).then(|| (&line[..digits], rest))
        })
        .collect()
}

/// A list that smart formatting wrote keeps its items: as many, numbered the same, in the same
/// order, and each one passes on its own the checks the whole text passes. It may tidy an item,
/// but not take words from another item, drop words that carry its meaning, or change its
/// numbers or negation. "1. Delete the database" in place of "1. Back up the database" fails.
fn list_item_changed(raw: &str, cand: &str, mode: &ModeKind) -> bool {
    let raw_items = numbered_items(raw);
    if raw_items.is_empty() {
        return false;
    }
    let cand_items = numbered_items(cand);
    raw_items.len() != cand_items.len()
        || raw_items
            .iter()
            .zip(&cand_items)
            .any(|((raw_n, raw_item), (cand_n, cand_item))| {
                raw_n != cand_n
                    || added_content(raw_item, cand_item, mode, same_word_family)
                    || dropped_content(raw_item, cand_item, same_word_family)
                    || numbers_changed(raw_item, cand_item)
                    || negations_changed(raw_item, cand_item)
            })
}

/// A word of `raw` that carries meaning has no word of its `family` in `cand`.
fn dropped_content(raw: &str, cand: &str, family: fn(&str, &str) -> bool) -> bool {
    let kept = expanded_words(cand);
    let kept_run = letters_and_digits(cand);
    expanded_words(raw).iter().any(|word| {
        word.chars().count() >= 4
            && word.chars().all(char::is_alphabetic)
            && !STOP_AND_FILLER_WORDS.contains(&word.as_str())
            && !GRAMMAR_WORDS.contains(&word.as_str())
            && !kept.iter().any(|w| family(word, w))
            && !kept_run.contains(word.as_str())
    })
}

/// A rewrite that reads well can still lose who or what the sentence was about. Every name in
/// the transcript must appear in the edit. Custom modes are exempt because their instructions
/// may ask for a summary.
fn dropped_name(raw: &str, cand: &str, mode: &ModeKind) -> bool {
    if matches!(mode, ModeKind::Custom { .. }) {
        return false;
    }
    let cand = letters_and_digits(cand);
    spoken_names(raw).iter().any(|name| !cand.contains(name))
}

/// Words the recognizer capitalized because they are names: any capitalized word inside a
/// sentence, and a sentence's first word when it is not an ordinary English word.
fn spoken_names(raw: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut sentence_start = true;
    for token in raw.split_whitespace() {
        let starts_sentence = sentence_start;
        sentence_start = token
            .trim_end_matches(['"', '\'', '\u{201d}', '\u{2019}', ')'])
            .ends_with(['.', '!', '?']);

        let word = token.trim_matches(|c: char| !c.is_alphanumeric());
        let word = word
            .strip_suffix("'s")
            .or_else(|| word.strip_suffix("\u{2019}s"))
            .unwrap_or(word);
        let is_pronoun_i = word == "I" || word.starts_with("I'") || word.starts_with("I\u{2019}");
        if is_pronoun_i || !word.chars().next().is_some_and(char::is_uppercase) {
            continue;
        }
        let name = letters_and_digits(word);
        if name.chars().count() < 2 || (starts_sentence && is_common_english_word(&name)) {
            continue;
        }
        names.push(name);
    }
    names
}

/// An edit may reorder, repunctuate and drop fillers. It may not bring in a word that carries
/// meaning and that the speaker never said. A capitalized word inside a sentence is treated as
/// a name the vocabulary asked for and is left alone.
fn added_content(raw: &str, cand: &str, mode: &ModeKind, family: fn(&str, &str) -> bool) -> bool {
    if matches!(mode, ModeKind::Custom { .. }) {
        return false;
    }
    let spoken = expanded_words(raw);
    let spoken_run = letters_and_digits(raw);
    let mut sentence_start = true;
    for token in cand.split_whitespace() {
        let starts_sentence = sentence_start;
        sentence_start = token
            .trim_end_matches(['"', '\'', '\u{201d}', '\u{2019}', ')'])
            .ends_with(['.', '!', '?']);
        let bare = token.trim_matches(|c: char| !c.is_alphanumeric());
        if !starts_sentence && bare.chars().next().is_some_and(char::is_uppercase) {
            continue;
        }
        for word in expanded_words(bare) {
            let carries_meaning = word.chars().count() >= 4
                && word.chars().all(char::is_alphabetic)
                && !STOP_AND_FILLER_WORDS.contains(&word.as_str())
                && !GRAMMAR_WORDS.contains(&word.as_str());
            if carries_meaning
                && !spoken.iter().any(|said| family(&word, said))
                && !spoken_run.contains(&word)
            {
                return true;
            }
        }
    }
    false
}

/// Two forms of one word: the same word, or a shared opening that covers most of the shorter.
fn same_word_family(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let shared = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let shorter = a.chars().count().min(b.chars().count());
    shared >= 4 && shared * 3 >= shorter * 2
}

fn letters_and_digits(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn normalize_quotes(text: &str) -> String {
    text.replace(['“', '”'], "\"")
}

fn extract_delimited(text: &str, delim: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = None;
    for (idx, ch) in text.char_indices() {
        if ch == delim {
            if let Some(s) = start.take() {
                let end = idx + ch.len_utf8();
                if end > s + 2 {
                    out.push(text[s..end].to_owned());
                }
            } else {
                start = Some(idx);
            }
        }
    }
    out
}

fn extract_code_like_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_tok in text.split_whitespace() {
        // ".env" and "--force" start with a mark that belongs to them.
        let whole = raw_tok.trim_start_matches(['(', '"', '\u{201c}', '`']);
        let whole =
            whole.trim_end_matches(['.', ',', '!', '?', ';', ':', ')', '"', '\u{201d}', '`']);
        if is_code(whole) {
            out.push(whole.to_owned());
            continue;
        }
        let tok = raw_tok.trim_matches([
            '.', ',', '!', '?', ';', ':', '(', ')', '[', ']', '{', '}', '"', '“', '”', '\'', '’',
            '`',
        ]);
        if tok.len() < 3 {
            continue;
        }
        let is_url = tok.starts_with("http://") || tok.starts_with("https://");
        let is_path =
            tok.starts_with('/') && tok.len() > 2 && tok.chars().skip(1).any(char::is_alphanumeric);
        let is_snake = tok.contains('_') && tok.chars().any(char::is_alphabetic);
        let is_camel = has_camel_transition(tok);
        if is_url || is_path || is_snake || is_camel {
            out.push(tok.to_owned());
        }
    }
    out
}

fn has_camel_transition(tok: &str) -> bool {
    let chars: Vec<char> = tok.chars().collect();
    chars
        .windows(2)
        .any(|w| w[0].is_lowercase() && w[1].is_uppercase())
}

fn length_drifted(raw: &str, cand: &str) -> bool {
    let max_allowed = (raw.len() * 3 / 2).max(raw.len() + 30);
    if cand.len() > max_allowed {
        return true;
    }

    let raw_non_filler: Vec<String> = expanded_words(raw)
        .into_iter()
        .filter(|w| !PURE_FILLERS.contains(&w.as_str()))
        .collect();
    let raw_non_filler_len: usize = raw_non_filler.iter().map(String::len).sum::<usize>()
        + raw_non_filler.len().saturating_sub(1);
    let cand_words = expanded_words(cand).len();

    if raw_non_filler.len() >= 5 {
        if cand_words * 100 < raw_non_filler.len() * 55 || cand.len() * 3 < raw_non_filler_len {
            return true;
        }
    } else if cand.len() * 4 < raw_non_filler_len {
        return true;
    }

    false
}

fn expanded_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let normalized = text.replace('’', "'").to_lowercase();
    for raw in normalized.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '_') {
        let w = raw.trim_matches('\'');
        if w.is_empty() {
            continue;
        }
        match w {
            "can't" | "cannot" => {
                out.push("can".to_owned());
                out.push("not".to_owned());
            }
            "won't" => {
                out.push("will".to_owned());
                out.push("not".to_owned());
            }
            "shan't" => {
                out.push("shall".to_owned());
                out.push("not".to_owned());
            }
            "ain't" => {
                out.push("not".to_owned());
            }
            "let's" => {
                out.push("let".to_owned());
                out.push("us".to_owned());
            }
            _ => {
                if let Some(stem) = w.strip_suffix("n't")
                    && !stem.is_empty()
                {
                    out.push(stem.to_owned());
                    out.push("not".to_owned());
                } else if let Some(stem) = w.strip_suffix("'m") {
                    out.push(stem.to_owned());
                    out.push("am".to_owned());
                } else if let Some(stem) = w.strip_suffix("'re") {
                    out.push(stem.to_owned());
                    out.push("are".to_owned());
                } else if let Some(stem) = w.strip_suffix("'ve") {
                    out.push(stem.to_owned());
                    out.push("have".to_owned());
                } else if let Some(stem) = w.strip_suffix("'ll") {
                    out.push(stem.to_owned());
                    out.push("will".to_owned());
                } else if let Some(stem) = w.strip_suffix("'d") {
                    out.push(stem.to_owned());
                    out.push("would".to_owned());
                } else {
                    out.push(w.to_owned());
                }
            }
        }
    }
    out
}

const PREAMBLE_PREFIXES: &[&str] = &[
    "answer:",
    "certainly",
    "cleaned text:",
    "cleaned transcript:",
    "edited text:",
    "edited transcript:",
    "edited:",
    "happy to",
    "here is ",
    "here's ",
    "heres ",
    "i would be happy",
    "i'd be happy",
    "note:",
    "of course",
    "output:",
    "polished text:",
    "response:",
    "result:",
    "revised text:",
    "rewritten text:",
    "sure!",
    "sure,",
    "sure:",
    "transcript:",
];

const REFUSAL_PHRASES: &[&str] = &[
    "as a language model",
    "as an ai",
    "i am an ai",
    "i am sorry, i",
    "i am unable to",
    "i can help",
    "i can't help",
    "i cannot ",
    "i do not have access",
    "i don't have access",
    "i'd be glad to",
    "i'm an ai",
    "i'm sorry, i",
    "i'm unable to",
    "let me help",
];

const NEGATION_WORDS: &[&str] = &[
    "neither", "never", "no", "nobody", "none", "nor", "not", "nothing", "nowhere", "without",
];

const PURE_FILLERS: &[&str] = &[
    "ah", "eh", "er", "erm", "hm", "hmm", "know", "like", "mean", "mm", "so", "uh", "um", "well",
    "you",
];

/// Words that hold a sentence together without adding to what it says, the written-out forms
/// of spoken short forms ("gonna", "wanna", "cause"), and number words. A rewrite may add these.
const GRAMMAR_WORDS: &[&str] = &[
    "above",
    "across",
    "after",
    "again",
    "against",
    "along",
    "already",
    "although",
    "always",
    "among",
    "another",
    "anyone",
    "anything",
    "around",
    "away",
    "back",
    "because",
    "before",
    "behind",
    "below",
    "between",
    "both",
    "cannot",
    "down",
    "during",
    "each",
    "eight",
    "eighteen",
    "eighty",
    "either",
    "eleven",
    "else",
    "enough",
    "even",
    "ever",
    "every",
    "everyone",
    "everything",
    "fifteen",
    "fifty",
    "five",
    "forty",
    "four",
    "fourteen",
    "further",
    "give",
    "going",
    "having",
    "hence",
    "herself",
    "himself",
    "however",
    "hundred",
    "instead",
    "itself",
    "least",
    "less",
    "many",
    "maybe",
    "million",
    "more",
    "moreover",
    "most",
    "much",
    "must",
    "myself",
    "neither",
    "never",
    "nine",
    "nineteen",
    "ninety",
    "none",
    "nothing",
    "often",
    "once",
    "ones",
    "only",
    "onto",
    "other",
    "others",
    "otherwise",
    "ought",
    "ourselves",
    "over",
    "perhaps",
    "rather",
    "same",
    "seven",
    "seventeen",
    "seventy",
    "shall",
    "since",
    "sixteen",
    "sixty",
    "someone",
    "something",
    "still",
    "such",
    "than",
    "themselves",
    "therefore",
    "thirteen",
    "thirty",
    "though",
    "thousand",
    "three",
    "through",
    "throughout",
    "thus",
    "together",
    "toward",
    "towards",
    "twelve",
    "twenty",
    "under",
    "unless",
    "until",
    "upon",
    "want",
    "what",
    "whatever",
    "when",
    "whenever",
    "where",
    "whereas",
    "whether",
    "which",
    "while",
    "whoever",
    "whom",
    "whose",
    "within",
    "without",
    "yours",
    "yourself",
    "zero",
];

const STOP_AND_FILLER_WORDS: &[&str] = &[
    "a", "about", "actually", "ah", "all", "also", "am", "an", "and", "are", "as", "at", "be",
    "been", "being", "but", "by", "can", "could", "did", "do", "does", "eh", "er", "erm", "for",
    "from", "had", "has", "have", "he", "her", "here", "him", "his", "hm", "hmm", "i", "if", "in",
    "into", "is", "it", "its", "just", "kind", "know", "like", "me", "mean", "might", "mm", "my",
    "of", "ok", "okay", "on", "or", "our", "please", "really", "she", "should", "so", "some",
    "sort", "that", "the", "their", "them", "then", "there", "these", "they", "this", "those",
    "to", "uh", "um", "us", "very", "was", "we", "well", "were", "will", "with", "would", "you",
    "your",
];
