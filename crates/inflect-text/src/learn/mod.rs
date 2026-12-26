//! Learning a spelling from a correction. `extract_correction` answers for somebody who says it is
//! one (Fix a word in History). `Watched` notices one in the text field after a paste, where nobody
//! said so, and is much stricter (`judge`). `teach` puts either into the vocabulary.

mod judge;
mod ordinary;
mod said_again;
mod sound;
mod teach;
mod watch;

pub(crate) use judge::{is_calendar_word, said_apart};
pub(crate) use ordinary::{
    is_everyday, is_function_word, is_known_name, is_ordinary, is_ordinary_phrase,
    is_somebodys_name,
};
pub use said_again::{said_again, spelled_out};
pub(crate) use sound::{names_sound_alike, plain_letters, said_as};
pub(crate) use teach::edge_of;
pub use teach::{forget, is_guard_of, raise_capitals, take_back, teach, teach_asked};
pub use watch::{Look, Noticed, Watched};

use crate::phonetic::{
    ascii_letters_lower, damerau_levenshtein, is_common_english_word, normalize_spelling,
    phonetic_code,
};
use crate::sounds::{Sounds, apart};
use inflect_core::{Result, VocabEntry, VocabId, VocabSource};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectionCandidate {
    pub heard: String,
    pub replacement: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    AddedAlias { entry_id: VocabId },
    CreatedEntry { entry_id: VocabId },
    AlreadyPresent { entry_id: VocabId },
}

pub fn extract_correction(inserted: &str, edited: &str) -> Result<Option<CorrectionCandidate>> {
    if inserted == edited {
        return Ok(None);
    }
    if inserted.trim().is_empty() || edited.trim().is_empty() {
        return Ok(None);
    }
    if inserted.len() > 4096 || edited.len() > 4096 || inserted.len().abs_diff(edited.len()) > 40 {
        return Ok(None);
    }
    if inserted.matches('\n').count() != edited.matches('\n').count() {
        return Ok(None);
    }

    let old = split_words(inserted);
    let new = split_words(edited);
    if old.is_empty() || new.is_empty() {
        return Ok(None);
    }

    let mut start = 0;
    let min_len = old.len().min(new.len());
    while start < min_len && old[start] == new[start] {
        start += 1;
    }

    let mut old_end = old.len();
    let mut new_end = new.len();
    while old_end > start && new_end > start && old[old_end - 1] == new[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let old_span_len = old_end - start;
    let new_span_len = new_end - start;
    if old_span_len == 0 || new_span_len == 0 || old_span_len > 3 || new_span_len > 3 {
        return Ok(None);
    }

    if old.len() >= 4 && old_span_len * 2 > old.len() {
        return Ok(None);
    }

    // "Ask Kwen" is a name after a word that only starts the sentence.
    let opens_with_a_word = start == 1 && is_ordinary(&new[0].to_lowercase());
    if start > 0
        && !opens_with_a_word
        && starts_uppercase(&new[start])
        && starts_uppercase(&new[start - 1])
        && !PROPER_PREFIX_EXCLUDED.contains(&new[start - 1].as_str())
    {
        start -= 1;
    }

    let mut heard = old[start..old_end].join(" ");
    let mut replacement = new[start..new_end].join(" ");
    strip_shared_possessive(&mut heard, &mut replacement);

    if heard == replacement
        || heard.len() < 2
        || replacement.len() < 2
        || replacement.len() > 50
        || !has_valid_term_chars(&heard)
        || !has_valid_term_chars(&replacement)
    {
        return Ok(None);
    }

    let heard_letters = ascii_letters_lower(&heard);
    let repl_letters = ascii_letters_lower(&replacement);
    if heard_letters.as_bytes().len() < 2 || repl_letters.as_bytes().len() < 2 {
        return Ok(None);
    }

    let is_case_or_merge_fix = heard_letters.as_bytes() == repl_letters.as_bytes();
    if is_case_or_merge_fix {
        let is_sentence_start = start == 0 || old.get(start.saturating_sub(1)).is_none();
        if is_sentence_start && is_plain_title_common_word(&replacement) && !heard.contains(' ') {
            return Ok(None);
        }
        return Ok(Some(CorrectionCandidate { heard, replacement }));
    }

    if is_ordinary_lowercase_word(&replacement) {
        return Ok(None);
    }

    if !is_plausible_mishearing(heard_letters.as_bytes(), repl_letters.as_bytes())
        && apart(
            &Sounds::of(&heard),
            &Sounds::of(&said_apart(&replacement)),
            400,
        ) > 400
    {
        return Ok(None);
    }

    if start == 0 && is_plain_title_common_word(&replacement) {
        return Ok(None);
    }

    Ok(Some(CorrectionCandidate { heard, replacement }))
}

pub fn merge_correction(
    entries: &mut Vec<VocabEntry>,
    candidate: &CorrectionCandidate,
) -> MergeOutcome {
    let replacement = candidate.replacement.trim();
    let heard = candidate.heard.trim();

    if let Some(existing) = entries
        .iter_mut()
        .find(|e| e.term.eq_ignore_ascii_case(replacement))
    {
        let same_as_term = heard.eq_ignore_ascii_case(&existing.term);
        let already_in_aliases = existing
            .heard_as
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(heard));
        if same_as_term || already_in_aliases || heard.is_empty() {
            return MergeOutcome::AlreadyPresent {
                entry_id: existing.id.clone(),
            };
        }
        existing.heard_as.push(heard.to_owned());
        return MergeOutcome::AddedAlias {
            entry_id: existing.id.clone(),
        };
    }

    let id = next_learned_id(entries, replacement);
    let heard_as = if heard.is_empty() || heard == replacement {
        Vec::new()
    } else {
        vec![heard.to_owned()]
    };

    entries.push(VocabEntry {
        id: id.clone(),
        term: replacement.to_owned(),
        heard_as,
        source: VocabSource::Learned,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    });

    MergeOutcome::CreatedEntry { entry_id: id }
}

fn next_learned_id(entries: &[VocabEntry], term: &str) -> VocabId {
    let mut slug = String::from("learned-");
    for ch in term.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if (ch.is_whitespace() || ch == '-') && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    if slug == "learned" {
        slug.push_str("-term");
    }

    if !entries.iter().any(|e| e.id.as_str() == slug) {
        return VocabId::new(slug);
    }
    for suffix in 2.. {
        let candidate = format!("{slug}-{suffix}");
        if !entries.iter().any(|e| e.id.as_str() == candidate) {
            return VocabId::new(candidate);
        }
    }
    unreachable!()
}

fn split_words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|tok| {
            tok.trim_matches(|c: char| {
                matches!(
                    c,
                    '.' | ','
                        | '!'
                        | '?'
                        | ';'
                        | ':'
                        | '…'
                        | '"'
                        | '“'
                        | '”'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                )
            })
            .replace('’', "'")
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn strip_shared_possessive(heard: &mut String, replacement: &mut String) {
    if heard.ends_with("'s") && replacement.ends_with("'s") {
        heard.truncate(heard.len() - 2);
        replacement.truncate(replacement.len() - 2);
    }
}

fn starts_uppercase(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_uppercase)
}

fn has_valid_term_chars(value: &str) -> bool {
    value.chars().any(char::is_alphabetic)
        && value.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, ' ' | '\'' | '’' | '-' | '.' | '+' | '#' | '_')
        })
}

fn is_plain_title_common_word(word: &str) -> bool {
    if word.contains(' ') {
        return false;
    }
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_uppercase() {
        return false;
    }
    if chars.any(|c| c.is_uppercase() || !c.is_alphabetic()) {
        return false;
    }
    is_common_english_word(&word.to_ascii_lowercase())
}

fn is_ordinary_lowercase_word(replacement: &str) -> bool {
    if replacement.chars().any(char::is_uppercase) {
        return false;
    }
    replacement.split_whitespace().all(is_common_english_word)
}

fn is_plausible_mishearing(heard: &[u8], replacement: &[u8]) -> bool {
    let max_len = heard.len().max(replacement.len());
    let hp = phonetic_code(heard, true);
    let rp = phonetic_code(replacement, true);
    let phon_dist = damerau_levenshtein(hp.as_bytes(), rp.as_bytes());
    let same_first_sound = hp.as_bytes().first() == rp.as_bytes().first();

    let hn = normalize_spelling(heard);
    let rn = normalize_spelling(replacement);
    let norm_dist = damerau_levenshtein(hn.as_bytes(), rn.as_bytes());
    let raw_dist = damerau_levenshtein(heard, replacement);

    if same_first_sound && phon_dist == 0 && norm_dist <= 2 {
        return true;
    }
    if same_first_sound && phon_dist <= 1 && raw_dist <= max_len / 2 {
        return true;
    }
    let max_raw = (max_len / 2).clamp(2, 4);
    same_first_sound && phon_dist <= 2 && raw_dist <= max_raw
}

const PROPER_PREFIX_EXCLUDED: &[&str] = &[
    "A", "An", "Ask", "At", "Check", "Dear", "For", "From", "He", "Hello", "Hey", "Hi", "I", "In",
    "It", "My", "On", "Open", "Our", "Please", "Run", "She", "Tell", "That", "The", "They", "This",
    "To", "Use", "We", "With", "Your",
];
