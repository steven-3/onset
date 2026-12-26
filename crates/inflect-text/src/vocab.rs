use crate::known_names::{AppNames, is_word_of_a_name};
use crate::learn::{edge_of, is_everyday, is_function_word, is_known_name, is_ordinary};
use crate::nearby::Nearby;
use crate::phonetic::{
    FastMap, PhoneticCode, StackBuf, ascii_letters_lower, damerau_levenshtein, fnv1a_bytes,
    normalize_spelling, phonetic_code,
};
use crate::sounds::{Sounds, Tally, apart};
use crate::vocab_support::{
    ContextGuard, MatchSuffix, PossessiveKind, TokenSpan, can_bridge, detect_guard, guard_allows,
    is_leading_punct, is_trailing_punct, span_is_continuous, strip_plural_stem, tokenize_for_vocab,
};
use inflect_core::{VocabEntry, VocabId, VocabSource};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FuzzyStrictness {
    Off,
    Strict,
    #[default]
    Balanced,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VocabMatchResult {
    pub text: String,
    pub matched_ids: Vec<VocabId>,
}

#[derive(Debug, Clone, Copy)]
struct ArenaSlice {
    start: u32,
    len: u16,
}

impl ArenaSlice {
    #[inline]
    fn get(self, arena: &str) -> &str {
        let s = self.start as usize;
        &arena[s..s + usize::from(self.len)]
    }
}

#[derive(Debug, Clone, Copy)]
struct CompiledTerm {
    id: ArenaSlice,
    term: ArenaSlice,
    merged_lower: ArenaSlice,
    merged_norm: StackBuf,
    strict_phonetic: PhoneticCode,
    ends_with_sibilant: bool,
    ends_with_s: bool,
    /// Onset learned it by itself.
    is_learned: bool,
}

#[derive(Debug, Clone, Copy)]
struct ExactRule {
    first_hash: u64,
    words_start: u32,
    words_len: u16,
    term_idx: u32,
    is_alias: bool,
    guard: ContextGuard,
}

#[derive(Debug, Clone, Copy)]
struct MergedRule {
    key_hash: u64,
    key: ArenaSlice,
    term_idx: u32,
    is_alias: bool,
    guard: ContextGuard,
    /// Not where one of several words holds the sentence together: nobody who corrected a name
    /// to "Isa" meant "is a".
    not_across_glue: bool,
}

#[derive(Debug, Clone, Copy)]
struct MatchHit {
    end: usize,
    term_idx: u32,
    suffix: MatchSuffix,
    is_alias: bool,
}

#[derive(Debug, Clone, Default)]
pub struct VocabMatcher {
    strictness: FuzzyStrictness,
    arena: String,
    terms: Vec<CompiledTerm>,
    rule_words: Vec<ArenaSlice>,
    exact_rules: Vec<ExactRule>,
    exact_index: FastMap<u64, (u32, u32)>,
    merged_rules: Vec<MergedRule>,
    merged_index: FastMap<u64, (u32, u32)>,
    phonetic_entries: Vec<(PhoneticCode, u32)>,
    phonetic_index: FastMap<PhoneticCode, (u32, u32)>,
    said: Vec<SaidTerm>,
    places: Vec<Place>,
    /// Phrases with a guard of their own, in lower case, which being alike in sound does not lift.
    guarded: Vec<String>,
    /// Words the user has put back, in lower case, and the term that is not written for them.
    put_back: Vec<(String, String)>,
    max_merged_len: usize,
    max_fuzzy_len: usize,
    hints: Vec<String>,
    apps: AppNames,
    /// Words the window in front shows, in lower case and sorted.
    shown: Vec<String>,
}

/// Where an ordinary word is a term, because it was one there before: "rock" in "rock four".
#[derive(Debug, Clone)]
struct Place {
    term_idx: u32,
    before: Vec<String>,
    behind: Vec<String>,
}

/// How a term is said, for finding it in words a recognizer that does not know it wrote for it.
#[derive(Debug, Clone, Copy)]
struct SaidTerm {
    sounds: Sounds,
    tally: Tally,
    weight: u32,
    term_idx: u32,
    /// The most words it may have been written as.
    most_words: usize,
}

/// A word of the text, for the search by sound.
struct Heard {
    sounds: Sounds,
    /// Not a word of its own that the search may touch: a number, a path, a word with accents.
    is_other: bool,
    is_ordinary: bool,
    is_common: bool,
    /// A name every recognizer knows, so the one it wrote is the one that was said.
    is_known: bool,
    is_glue: bool,
    /// Written as a name in the middle of a sentence.
    is_named: bool,
}

impl VocabMatcher {
    /// This vocabulary for a dictation that may name `apps`, the running apps by name with the one
    /// its words go to first.
    pub fn with_apps<S: AsRef<str>>(&self, apps: &[S]) -> Self {
        Self {
            apps: AppNames::new(apps),
            ..self.clone()
        }
    }

    /// This vocabulary for a dictation into a window with the words of `nearby`.
    pub fn with_words_shown(mut self, nearby: &Nearby) -> Self {
        self.shown = nearby.shown_words();
        self
    }

    pub(crate) fn is_shown(&self, word: &str) -> bool {
        !self.shown.is_empty() && self.shown.binary_search(&word.to_lowercase()).is_ok()
    }

    pub(crate) fn apps(&self) -> &AppNames {
        &self.apps
    }

    pub fn compile(entries: &[VocabEntry]) -> Self {
        Self::compile_inner(entries, FuzzyStrictness::Balanced, true)
    }

    pub fn compile_with_strictness(entries: &[VocabEntry], strictness: FuzzyStrictness) -> Self {
        Self::compile_inner(entries, strictness, true)
    }

    pub(crate) fn compile_for_apply(entries: &[VocabEntry]) -> Self {
        Self::compile_inner(entries, FuzzyStrictness::Balanced, false)
    }

    fn compile_inner(
        entries: &[VocabEntry],
        strictness: FuzzyStrictness,
        build_hints: bool,
    ) -> Self {
        let mut enabled_count = 0usize;
        let mut alias_count = 0usize;
        for e in entries {
            if e.enabled && !e.term.trim().is_empty() {
                enabled_count += 1;
                alias_count += e.heard_as.len();
            }
        }

        let total_rules = enabled_count + alias_count;
        let mut arena = String::with_capacity(enabled_count * 40 + alias_count * 24);
        let mut terms = Vec::with_capacity(enabled_count);
        let mut rule_words = Vec::with_capacity(total_rules * 2);
        let mut exact_rules = Vec::with_capacity(total_rules);
        let mut merged_rules = Vec::with_capacity(total_rules);
        let mut phonetic_entries = if strictness == FuzzyStrictness::Off {
            Vec::new()
        } else {
            Vec::with_capacity(enabled_count)
        };
        let mut max_merged_len = 0usize;
        let mut max_fuzzy_len = 0usize;
        let mut said = Vec::new();
        let mut places = Vec::new();
        let mut guarded = Vec::new();

        for entry in entries {
            if !entry.enabled {
                continue;
            }
            let term = entry.term.trim();
            if term.is_empty() {
                continue;
            }

            let words_start = rule_words.len();
            push_term_parts(term, &mut arena, &mut rule_words);
            let words_len = rule_words.len() - words_start;
            if words_len == 0 {
                continue;
            }

            let merged_slice = push_merged_alnum(
                &rule_words[words_start..words_start + words_len],
                &mut arena,
            );
            if merged_slice.len == 0 {
                rule_words.truncate(words_start);
                continue;
            }

            let id_slice = push_arena(&mut arena, entry.id.as_str());
            let term_slice = push_arena(&mut arena, term);

            let letters = ascii_letters_lower(merged_slice.get(&arena));
            let merged_norm = normalize_spelling(letters.as_bytes());
            let folded_phonetic = phonetic_code(letters.as_bytes(), true);
            let strict_phonetic = phonetic_code(letters.as_bytes(), false);

            let (ends_with_s, ends_with_sibilant) = term_sibilant_flags(term);
            let term_idx = terms.len() as u32;
            terms.push(CompiledTerm {
                id: id_slice,
                term: term_slice,
                merged_lower: merged_slice,
                merged_norm,
                strict_phonetic,
                ends_with_sibilant,
                ends_with_s,
                is_learned: entry.source == VocabSource::Learned,
            });

            // "Plan C" is no "C++", and "the net result" no ".NET": what sets these terms apart
            // from the word is their signs, so they need them, written or said.
            let needs_its_signs = has_a_sign_at_an_end(term) && {
                let bare = merged_slice.get(&arena);
                bare.chars().count() < 3 || is_ordinary(bare)
            };
            if strictness == FuzzyStrictness::Balanced && !needs_its_signs {
                said.extend(said_term(term, term_idx));
            }
            for phrase in &entry.in_names {
                guarded.push(phrase.to_lowercase());
                let around = entry.heard_as.iter().find_map(|word| edge_of(phrase, word));
                places.extend(around.map(|(before, behind)| {
                    Place {
                        term_idx,
                        before: before
                            .split(' ')
                            .filter(|w| !w.is_empty())
                            .map(str::to_owned)
                            .collect(),
                        behind: behind
                            .split(' ')
                            .filter(|w| !w.is_empty())
                            .map(str::to_owned)
                            .collect(),
                    }
                }));
            }

            let term_guard = guard_in_names(ContextGuard::None, term, entry);
            let learned = entry.source == VocabSource::Learned;
            let first_hash = fnv1a_bytes(rule_words[words_start].get(&arena).as_bytes());
            let last_word = rule_words[words_start + words_len - 1].get(&arena);
            if !needs_its_signs || last_word.ends_with(|c: char| !c.is_alphanumeric()) {
                exact_rules.push(ExactRule {
                    first_hash,
                    words_start: words_start as u32,
                    words_len: words_len.min(u16::MAX as usize) as u16,
                    term_idx,
                    is_alias: false,
                    guard: term_guard,
                });
            }

            if !needs_its_signs {
                max_merged_len = max_merged_len.max(usize::from(merged_slice.len));
                merged_rules.push(MergedRule {
                    key_hash: fnv1a_bytes(merged_slice.get(&arena).as_bytes()),
                    key: merged_slice,
                    term_idx,
                    is_alias: false,
                    guard: term_guard,
                    // "I an" spells "Ian", and "a l" spells "Al".
                    not_across_glue: learned || words_len == 1 && merged_slice.len <= SHORT_NAME,
                });
            }

            if strictness != FuzzyStrictness::Off && !needs_its_signs {
                let min_len = match strictness {
                    FuzzyStrictness::Strict => 8,
                    FuzzyStrictness::Balanced => {
                        if words_len >= 2 {
                            7
                        } else {
                            8
                        }
                    }
                    FuzzyStrictness::Off => usize::MAX,
                };
                if letters.as_bytes().len() >= min_len {
                    let key = if strictness == FuzzyStrictness::Strict {
                        strict_phonetic
                    } else {
                        folded_phonetic
                    };
                    if !key.is_empty() {
                        max_fuzzy_len = max_fuzzy_len.max(letters.as_bytes().len());
                        phonetic_entries.push((key, term_idx));
                    }
                }
            }

            let term_has_secret = contains_ascii_ci(term, b"secret");
            let term_has_cloud = contains_ascii_ci(term, b"cloud");

            let said_with_signs = needs_its_signs.then(|| signs_as_words(term));
            for raw_alias in entry.heard_as.iter().chain(&said_with_signs) {
                let alias_start = rule_words.len();
                push_phrase_tokens(raw_alias, &mut arena, &mut rule_words);
                let alias_len = rule_words.len() - alias_start;
                if alias_len == 0 {
                    continue;
                }

                let last_word = rule_words[alias_start + alias_len - 1].get(&arena);
                let guard = detect_guard(last_word, alias_len, term_has_secret, term_has_cloud);
                let guard = guard_in_names(guard, raw_alias, entry);
                let alias_first_hash = fnv1a_bytes(rule_words[alias_start].get(&arena).as_bytes());

                exact_rules.push(ExactRule {
                    first_hash: alias_first_hash,
                    words_start: alias_start as u32,
                    words_len: alias_len.min(u16::MAX as usize) as u16,
                    term_idx,
                    is_alias: true,
                    guard,
                });

                if alias_len >= 2 {
                    let merged_alias = push_merged_alnum(
                        &rule_words[alias_start..alias_start + alias_len],
                        &mut arena,
                    );
                    if merged_alias.len > 0 {
                        max_merged_len = max_merged_len.max(usize::from(merged_alias.len));
                        merged_rules.push(MergedRule {
                            key_hash: fnv1a_bytes(merged_alias.get(&arena).as_bytes()),
                            key: merged_alias,
                            term_idx,
                            is_alias: true,
                            guard,
                            not_across_glue: false,
                        });
                    }
                }
            }
        }

        exact_rules.sort_unstable_by(|a, b| {
            a.first_hash
                .cmp(&b.first_hash)
                .then_with(|| b.words_len.cmp(&a.words_len))
                .then_with(|| a.is_alias.cmp(&b.is_alias))
                .then_with(|| a.term_idx.cmp(&b.term_idx))
        });
        let exact_index = build_range_index(&exact_rules, |r| r.first_hash);

        merged_rules.sort_unstable_by(|a, b| {
            a.key_hash
                .cmp(&b.key_hash)
                .then_with(|| a.is_alias.cmp(&b.is_alias))
                .then_with(|| a.term_idx.cmp(&b.term_idx))
        });
        let merged_index = build_range_index(&merged_rules, |r| r.key_hash);

        phonetic_entries.sort_unstable_by(|a, b| {
            a.0.as_bytes()
                .cmp(b.0.as_bytes())
                .then_with(|| a.1.cmp(&b.1))
        });
        let phonetic_index = build_range_index(&phonetic_entries, |p| p.0);

        let hints = if build_hints {
            vocabulary_hints(entries)
        } else {
            Vec::new()
        };

        Self {
            strictness,
            arena,
            terms,
            rule_words,
            exact_rules,
            exact_index,
            merged_rules,
            merged_index,
            phonetic_entries,
            phonetic_index,
            said,
            places,
            guarded,
            put_back: Vec::new(),
            max_merged_len,
            max_fuzzy_len,
            hints,
            apps: AppNames::default(),
            shown: Vec::new(),
        }
    }

    /// Leaves `words` alone, each with the term it only sounds like: the user has put it back.
    #[must_use]
    pub fn leaving(mut self, words: impl IntoIterator<Item = (String, String)>) -> Self {
        self.put_back = words
            .into_iter()
            .map(|(word, term)| (word.to_lowercase(), term))
            .collect();
        self
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Whether `word` is a word of an enabled term or of a built-in name, spelled as it is there:
    /// "Face" of "Hugging Face".
    pub(crate) fn has_term_word(&self, word: &str) -> bool {
        self.has_own_word(word) || is_word_of_a_name(word)
    }

    /// Whether `word` is a word of an enabled term, spelled as the term spells it.
    pub(crate) fn has_own_word(&self, word: &str) -> bool {
        self.terms.iter().any(|t| {
            t.term
                .get(&self.arena)
                .split_whitespace()
                .any(|w| w == word)
        })
    }

    /// Whether `word`, in any case, is a word of an enabled term or of what it is heard as.
    pub fn reads(&self, word: &str) -> bool {
        self.rule_words
            .iter()
            .any(|w| w.get(&self.arena).eq_ignore_ascii_case(word))
    }

    pub fn hints(&self) -> &[String] {
        &self.hints
    }

    pub fn apply(&self, text: &str) -> String {
        self.apply_inner(text, None, &[], true)
    }

    pub fn apply_with_hits(&self, text: &str) -> VocabMatchResult {
        self.apply_with_hits_keeping(text, &[])
    }

    /// `apply_with_hits`, except that a word in `kept` (lower case) is never replaced by a term
    /// spelled with other letters: the speaker spelled that word out.
    pub(crate) fn apply_with_hits_keeping(&self, text: &str, kept: &[String]) -> VocabMatchResult {
        let mut matched_ids = Vec::new();
        let out = self.apply_inner(text, Some(&mut matched_ids), kept, true);
        VocabMatchResult {
            text: out,
            matched_ids,
        }
    }

    /// `apply_with_hits` for a text that stays as the recognizer wrote it: the terms and what they
    /// are heard as, and not what only sounds like them.
    pub(crate) fn apply_as_written(&self, text: &str) -> VocabMatchResult {
        let mut matched_ids = Vec::new();
        let text = self.apply_inner(text, Some(&mut matched_ids), &[], false);
        VocabMatchResult { text, matched_ids }
    }

    fn apply_inner(
        &self,
        text: &str,
        mut hits: Option<&mut Vec<VocabId>>,
        kept: &[String],
        by_sound: bool,
    ) -> String {
        if self.terms.is_empty() || text.is_empty() {
            return text.to_owned();
        }

        let (tokens, lower_arena, tail_start) = tokenize_for_vocab(text);
        if tokens.is_empty() {
            return text.to_owned();
        }

        let mut out = String::with_capacity(text.len() + 16);
        let mut i = 0;
        let heard = if self.said.is_empty() || !by_sound {
            Vec::new()
        } else {
            heard(&tokens, text, &lower_arena)
        };

        while i < tokens.len() {
            let matched = self
                .match_exact_or_merged(&tokens, &lower_arena, i)
                .or_else(|| {
                    (by_sound && self.strictness != FuzzyStrictness::Off)
                        .then(|| self.match_fuzzy(&tokens, &lower_arena, i))
                        .flatten()
                        .or_else(|| self.match_said(&tokens, &lower_arena, &heard, i))
                        .filter(|m| !self.is_put_back(&tokens[i..m.end], &lower_arena, m))
                })
                .filter(|m| {
                    !respells_kept(
                        &tokens[i..m.end],
                        &lower_arena,
                        &self.arena,
                        &self.terms[m.term_idx as usize],
                        kept,
                    )
                });

            if let Some(m) = matched {
                let term = &self.terms[m.term_idx as usize];
                if self.has_the_right_capital(&tokens[i..m.end], text, term) {
                    let word = &tokens[i];
                    out.push_str(&text[word.gap_before.start..word.trailing.end]);
                    if let Some(ref mut ids) = hits {
                        ids.push(VocabId::new(term.id.get(&self.arena)));
                    }
                    i = m.end;
                    continue;
                }
                emit_replacement(
                    text,
                    &tokens,
                    i,
                    m.end,
                    &self.arena,
                    term,
                    m.suffix,
                    &mut out,
                );
                if let Some(ref mut ids) = hits {
                    ids.push(VocabId::new(term.id.get(&self.arena)));
                }
                i = m.end;
                continue;
            }

            let tok = &tokens[i];
            out.push_str(&text[tok.gap_before.clone()]);
            out.push_str(&text[tok.leading.clone()]);
            out.push_str(&text[tok.word.clone()]);
            out.push_str(&text[tok.trailing.clone()]);
            i += 1;
        }

        out.push_str(&text[tail_start..]);
        out
    }

    fn match_exact_or_merged(
        &self,
        tokens: &[TokenSpan],
        arena: &str,
        start: usize,
    ) -> Option<MatchHit> {
        let mut best = self.match_exact_rules(tokens, arena, start);
        if let Some(hit) = self.match_merged_rules(tokens, arena, start) {
            let take = best.is_none_or(|prev| {
                hit.end > prev.end || (hit.end == prev.end && !hit.is_alias && prev.is_alias)
            });
            if take {
                best = Some(hit);
            }
        }
        best
    }

    fn match_exact_rules(
        &self,
        tokens: &[TokenSpan],
        arena: &str,
        start: usize,
    ) -> Option<MatchHit> {
        let first_base = &arena[tokens[start].base_lower.clone()];
        let range = self
            .exact_index
            .get(&fnv1a_bytes(first_base.as_bytes()))
            .or_else(|| {
                strip_plural_stem(first_base)
                    .and_then(|(stem, _)| self.exact_index.get(&fnv1a_bytes(stem.as_bytes())))
            })?;

        let candidates = &self.exact_rules[range.0 as usize..range.1 as usize];

        for rule in candidates {
            let len = usize::from(rule.words_len);
            let end = start + len;
            if end > tokens.len() || !span_is_continuous(tokens, start, end) {
                continue;
            }

            let words =
                &self.rule_words[rule.words_start as usize..rule.words_start as usize + len];
            let mut prefix_ok = true;
            for offset in 0..len - 1 {
                let tok = &tokens[start + offset];
                if tok.possessive != PossessiveKind::None
                    || &arena[tok.base_lower.clone()] != words[offset].get(&self.arena)
                {
                    prefix_ok = false;
                    break;
                }
            }
            if !prefix_ok {
                continue;
            }

            let last_tok = &tokens[end - 1];
            let last_word = &arena[last_tok.base_lower.clone()];
            let expected_last = words[len - 1].get(&self.arena);
            let suffix = if last_word == expected_last {
                last_tok.possessive.as_suffix()
            } else if let Some((stem, _)) = strip_plural_stem(last_word)
                && stem == expected_last
                && let Some(plural_suffix) = last_tok.possessive.as_plural_suffix()
                && rule.guard != ContextGuard::InNames
            {
                plural_suffix
            } else {
                continue;
            };

            if !self.allows(rule.guard, rule.term_idx, tokens, arena, start, end) {
                continue;
            }

            return Some(MatchHit {
                end,
                term_idx: rule.term_idx,
                suffix,
                is_alias: rule.is_alias,
            });
        }

        None
    }

    fn lookup_merged(&self, key: &str) -> Option<&MergedRule> {
        let &(start, end) = self.merged_index.get(&fnv1a_bytes(key.as_bytes()))?;
        self.merged_rules[start as usize..end as usize]
            .iter()
            .find(|r| r.key.get(&self.arena) == key)
    }

    fn match_merged_rules(
        &self,
        tokens: &[TokenSpan],
        arena: &str,
        start: usize,
    ) -> Option<MatchHit> {
        if self.merged_index.is_empty() {
            return None;
        }

        let max_w = (tokens.len() - start).min(4);
        let mut buf = StackBuf::new();
        let mut best: Option<MatchHit> = None;

        for w in 1..=max_w {
            let end = start + w;
            if w > 1
                && (!can_bridge(&tokens[end - 2], &tokens[end - 1])
                    || tokens[end - 2].possessive != PossessiveKind::None)
            {
                break;
            }

            let tok = &tokens[end - 1];
            let base = &arena[tok.base_lower.clone()];
            if !base.is_ascii() || base.contains('/') || base.contains('_') {
                break;
            }
            let prev_len = buf.as_bytes().len();
            if prev_len + base.len() > self.max_merged_len + 2 || prev_len + base.len() > 64 {
                break;
            }
            for &b in base.as_bytes() {
                if b.is_ascii_alphanumeric() {
                    buf.push(b);
                }
            }
            let key = std::str::from_utf8(buf.as_bytes()).ok()?;

            let across_glue = || {
                w > 1
                    && tokens[start..end]
                        .iter()
                        .any(|tok| is_function_word(&arena[tok.base_lower.clone()]))
            };
            if let Some(rule) = self.lookup_merged(key) {
                if !(rule.not_across_glue && across_glue())
                    && self.allows(rule.guard, rule.term_idx, tokens, arena, start, end)
                {
                    best = Some(MatchHit {
                        end,
                        term_idx: rule.term_idx,
                        suffix: tok.possessive.as_suffix(),
                        is_alias: rule.is_alias,
                    });
                }
            } else if let Some(plural_suffix) = tok.possessive.as_plural_suffix()
                && let Some((stem, _)) = strip_plural_stem(base)
            {
                let mut stem_buf = StackBuf::new();
                for &b in &buf.as_bytes()[..prev_len] {
                    stem_buf.push(b);
                }
                for &b in stem.as_bytes() {
                    if b.is_ascii_alphanumeric() {
                        stem_buf.push(b);
                    }
                }
                if let Ok(stem_key) = std::str::from_utf8(stem_buf.as_bytes())
                    && let Some(rule) = self.lookup_merged(stem_key)
                    && rule.guard != ContextGuard::InNames
                    && !(rule.not_across_glue && across_glue())
                    && self.allows(rule.guard, rule.term_idx, tokens, arena, start, end)
                {
                    best = Some(MatchHit {
                        end,
                        term_idx: rule.term_idx,
                        suffix: plural_suffix,
                        is_alias: rule.is_alias,
                    });
                }
            }
        }

        best
    }

    fn match_fuzzy(&self, tokens: &[TokenSpan], arena: &str, start: usize) -> Option<MatchHit> {
        if self.phonetic_index.is_empty() {
            return None;
        }

        let max_w = (tokens.len() - start).min(3);
        let fold = self.strictness != FuzzyStrictness::Strict;

        for w in (1..=max_w).rev() {
            let end = start + w;
            if !span_is_continuous(tokens, start, end)
                || tokens[start..end - 1]
                    .iter()
                    .any(|tok| tok.possessive != PossessiveKind::None)
            {
                continue;
            }

            let mut letters = StackBuf::new();
            let mut valid = true;
            for tok in &tokens[start..end] {
                let base = &arena[tok.base_lower.clone()];
                if !base.is_ascii() || base.contains('/') || base.contains('_') {
                    valid = false;
                    break;
                }
                for &b in base.as_bytes() {
                    if b.is_ascii_alphabetic() {
                        letters.push(b);
                    } else if b.is_ascii_digit() {
                        valid = false;
                        break;
                    }
                }
                if !valid {
                    break;
                }
            }
            if !valid
                || letters.as_bytes().len() < 7
                || letters.as_bytes().len() > self.max_fuzzy_len + 3
            {
                continue;
            }

            if w == 1 && is_ordinary(&arena[tokens[start].base_lower.clone()]) {
                continue;
            }

            let last_tok = &tokens[end - 1];
            if let Some(hit) = self.lookup_fuzzy_candidates(
                letters.as_bytes(),
                fold,
                tokens,
                arena,
                start,
                end,
                last_tok.possessive.as_suffix(),
            ) {
                return Some(hit);
            }

            if last_tok.possessive == PossessiveKind::None
                && let Some((stem, _)) = strip_plural_stem(&arena[last_tok.base_lower.clone()])
            {
                let mut stem_letters = StackBuf::new();
                for tok in &tokens[start..end - 1] {
                    for &b in arena[tok.base_lower.clone()].as_bytes() {
                        if b.is_ascii_alphabetic() {
                            stem_letters.push(b);
                        }
                    }
                }
                for &b in stem.as_bytes() {
                    if b.is_ascii_alphabetic() {
                        stem_letters.push(b);
                    }
                }
                if stem_letters.as_bytes().len() >= 7
                    && let Some(hit) = self.lookup_fuzzy_candidates(
                        stem_letters.as_bytes(),
                        fold,
                        tokens,
                        arena,
                        start,
                        end,
                        MatchSuffix::Plural,
                    )
                {
                    return Some(hit);
                }
            }
        }

        None
    }

    #[allow(clippy::too_many_arguments)]
    fn lookup_fuzzy_candidates(
        &self,
        letters: &[u8],
        fold: bool,
        tokens: &[TokenSpan],
        arena: &str,
        start: usize,
        end: usize,
        suffix: MatchSuffix,
    ) -> Option<MatchHit> {
        let code = phonetic_code(letters, fold);
        let &(range_start, range_end) = self.phonetic_index.get(&code)?;

        for inner in (start + 1)..end {
            if self.match_exact_or_merged(tokens, arena, inner).is_some() {
                return None;
            }
        }

        let win_norm = normalize_spelling(letters);
        let mut best: Option<(usize, usize, u32)> = None;

        for &(_, term_idx) in &self.phonetic_entries[range_start as usize..range_end as usize] {
            let term = &self.terms[term_idx as usize];
            let target = term.merged_lower.get(&self.arena).as_bytes();
            let raw_dist = damerau_levenshtein(letters, target);
            if raw_dist == 0 {
                continue;
            }
            let norm_dist = damerau_levenshtein(win_norm.as_bytes(), term.merged_norm.as_bytes());
            let same_first = letters.first() == target.first();

            let accepted = match self.strictness {
                FuzzyStrictness::Off => false,
                FuzzyStrictness::Strict => {
                    term.strict_phonetic == code && norm_dist <= 1 && (raw_dist <= 2 || same_first)
                }
                FuzzyStrictness::Balanced => {
                    if target.len() <= 8 {
                        norm_dist <= 1 && raw_dist <= 2
                    } else {
                        norm_dist <= 2 && raw_dist <= 3
                    }
                }
            };

            if accepted {
                let score = (norm_dist, raw_dist, term_idx);
                if best.is_none_or(|prev| score < prev) {
                    best = Some(score);
                }
            }
        }

        best.map(|(_, _, term_idx)| MatchHit {
            end,
            term_idx,
            suffix,
            is_alias: false,
        })
    }
}

impl VocabMatcher {
    fn allows(
        &self,
        guard: ContextGuard,
        term_idx: u32,
        tokens: &[TokenSpan],
        arena: &str,
        start: usize,
        end: usize,
    ) -> bool {
        guard_allows(guard, tokens, arena, start, end)
            || (guard == ContextGuard::InNames
                && self.places.iter().any(|place| {
                    place.term_idx == term_idx && place.is_at(tokens, arena, start, end)
                }))
    }

    /// The one word is written as the term, only with a capital the term does not have. A term in
    /// small letters does not take it away: somebody typed it in a hurry, or it starts a sentence.
    fn has_the_right_capital(&self, words: &[TokenSpan], text: &str, term: &CompiledTerm) -> bool {
        let [word] = words else {
            return false;
        };
        let written = &text[word.word.clone()];
        // "NPM" for the "npm" somebody typed in is not what they want.
        let is_right = word.capital || (term.is_learned && written.starts_with(char::is_uppercase));
        let term = term.term.get(&self.arena);
        is_right
            && !term.chars().any(char::is_uppercase)
            && written
                .get(..term.len())
                .is_some_and(|w| w.eq_ignore_ascii_case(term))
    }

    fn is_put_back(&self, words: &[TokenSpan], arena: &str, hit: &MatchHit) -> bool {
        let term = self.terms[hit.term_idx as usize].term.get(&self.arena);
        self.put_back.iter().any(|(word, not)| {
            not == term
                && word
                    .split_whitespace()
                    .eq(words.iter().map(|w| &arena[w.base_lower.clone()]))
        })
    }

    /// The term that the words from `start` on sound like.
    fn match_said(
        &self,
        tokens: &[TokenSpan],
        arena: &str,
        heard: &[Heard],
        start: usize,
    ) -> Option<MatchHit> {
        let (apart, hit) = self.sounds_like(tokens, heard, start)?;
        let words = || {
            tokens[start..hit.end]
                .iter()
                .map(|w| &arena[w.base_lower.clone()])
        };
        if (hit.end == start + 1
            && heard[start].is_ordinary
            && !guard_allows(ContextGuard::RareWord, tokens, arena, start, hit.end))
            || self.guarded.iter().any(|w| w.split(' ').eq(words()))
        {
            return None;
        }
        // The name may start a word later, or be one that needs no search.
        for later in start + 1..hit.end {
            if self.match_exact_or_merged(tokens, arena, later).is_some()
                || self
                    .sounds_like(tokens, heard, later)
                    .is_some_and(|(other, _)| other < apart)
            {
                return None;
            }
        }
        Some(hit)
    }

    /// The closest term for the words from `start` on, and how far apart they sound.
    fn sounds_like(
        &self,
        tokens: &[TokenSpan],
        heard: &[Heard],
        start: usize,
    ) -> Option<(u32, MatchHit)> {
        let mut best: Option<(u32, MatchHit)> = None;
        let mut sounds = Sounds::new();
        for end in start + 1..=(start + MOST_WORDS).min(heard.len()) {
            let word = heard.get(end - 1)?;
            if word.is_other
                || (end > start + 1
                    && (!can_bridge(&tokens[end - 2], &tokens[end - 1])
                        || tokens[end - 2].possessive != PossessiveKind::None))
            {
                break;
            }
            sounds.extend(&word.sounds);
            let weight = sounds.weight();
            let tally = Tally::of(&sounds);
            let window = &heard[start..end];
            for said in &self.said {
                let (less, more) = (weight.min(said.weight), weight.max(said.weight));
                if end - start > said.most_words || (more - less) * 1000 > more * 350 {
                    continue;
                }
                let Some(limit) = said.limit(window) else {
                    continue;
                };
                let limit = best.map_or(limit, |(best, _)| limit.min(best.saturating_sub(1)));
                if tally.least(&said.tally) * 1000 > limit * more {
                    continue;
                }
                let found = apart(&sounds, &said.sounds, limit);
                if found <= limit {
                    let suffix = tokens[end - 1].possessive.as_suffix();
                    let term_idx = said.term_idx;
                    let hit = MatchHit {
                        end,
                        term_idx,
                        suffix,
                        is_alias: false,
                    };
                    best = Some((found, hit));
                }
            }
        }
        best
    }
}

/// The most words a term is looked for in.
const MOST_WORDS: usize = 5;

impl Place {
    fn is_at(&self, tokens: &[TokenSpan], arena: &str, start: usize, end: usize) -> bool {
        let word = |at: usize| &arena[tokens[at].base_lower.clone()];
        let (before, behind) = (self.before.len(), self.behind.len());
        start >= before
            && end + behind <= tokens.len()
            && span_is_continuous(tokens, start - before, end + behind)
            && self
                .before
                .iter()
                .enumerate()
                .all(|(i, w)| w == word(start - before + i))
            && self
                .behind
                .iter()
                .enumerate()
                .all(|(i, w)| w == word(end + i))
    }
}

impl SaidTerm {
    /// How far from the term `window` may sound, in thousandths. Words nobody writes, and words
    /// written as a name, are most likely a name the recognizer did not know. Ordinary words are
    /// most likely meant. `None` when it is not to be looked at.
    ///
    /// The numbers were set on 60 invented names said by two voices, and on 90,000 words of
    /// dialogue and requests.
    fn limit(&self, window: &[Heard]) -> Option<u32> {
        let is_ordinary = |w: &Heard| w.is_ordinary || w.is_glue;
        let (first, last) = (window.first()?, window.last()?);
        let is_short = self.weight < SHORT;
        let mut limit = if window.iter().all(|w| !is_ordinary(w)) {
            190
        } else if window.iter().any(|w| !is_ordinary(w)) {
            150
        } else if window.len() > 1 && window.iter().all(|w| w.is_named) {
            180
        } else if !window.iter().all(|w| w.is_common || w.is_glue) {
            60
        } else if window.len() > 1 {
            30
        } else {
            return None;
        };
        // The more there is of a name, the less likely something else sounds like it.
        if self.weight >= LONG && window.iter().any(|w| !is_ordinary(w)) {
            limit += 50;
        }
        if is_short {
            limit = limit.min(100);
        }
        if window.len() > 1 && (first.is_glue || last.is_glue) {
            if is_short {
                return None;
            }
            limit /= 2;
        }
        if window.len() == 1 && first.is_known {
            limit = if is_short { 20 } else { 60 };
        }
        Some(limit)
    }
}

/// Letters of a name that two small words may spell by accident: "Ian", "Anna".
const SHORT_NAME: u16 = 4;

/// "C++", "C#" and ".NET".
fn has_a_sign_at_an_end(term: &str) -> bool {
    let is_sign = |c: Option<char>| c.is_some_and(|c| !c.is_alphanumeric());
    is_sign(term.chars().next()) || is_sign(term.chars().next_back())
}

/// `term` as somebody says it: "C plus plus", "dot NET".
fn signs_as_words(term: &str) -> String {
    let mut said = String::with_capacity(term.len() + 12);
    for c in term.chars() {
        match c {
            '+' => said.push_str(" plus "),
            '#' => said.push_str(" sharp "),
            '.' => said.push_str(" dot "),
            c => said.push(c),
        }
    }
    said
}

/// Up to four consonants with the vowels between them: "Claude", "Vercel".
const SHORT: u32 = 420;
/// Two words, most often: "Marielle Tarkov".
const LONG: u32 = 700;

fn said_term(term: &str, term_idx: u32) -> Option<SaidTerm> {
    let parts = crate::learn::said_apart(term);
    let sounds = Sounds::of(&parts);
    let words = parts.split_whitespace().count();
    (sounds.consonants() >= 2).then(|| SaidTerm {
        weight: sounds.weight(),
        tally: Tally::of(&sounds),
        sounds,
        term_idx,
        most_words: (words + 2).min(MOST_WORDS),
    })
}

fn heard(tokens: &[TokenSpan], text: &str, arena: &str) -> Vec<Heard> {
    let mut starts_sentence = true;
    tokens
        .iter()
        .map(|token| {
            let base = &arena[token.base_lower.clone()];
            // "isn't" and "we'll" are never a part of a name.
            let is_other =
                base.is_empty() || !base.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.');
            let mut sounds = Sounds::new();
            if !is_other {
                sounds.say(base);
            }
            let is_first = starts_sentence || token.has_newline_before;
            starts_sentence = token.ends_sentence;
            Heard {
                sounds,
                is_other,
                is_ordinary: is_ordinary(base),
                is_common: is_everyday(base),
                is_known: is_known_name(base),
                is_glue: is_function_word(base),
                is_named: !is_first && text[token.word.clone()].starts_with(char::is_uppercase),
            }
        })
        .collect()
}

/// `phrase` of `entry` is an ordinary word too, so it needs a name around it. The words that have
/// a guard of their own keep that one, which knows them better.
fn guard_in_names(guard: ContextGuard, phrase: &str, entry: &VocabEntry) -> ContextGuard {
    let phrase = phrase.trim();
    if guard == ContextGuard::None
        && entry
            .in_names
            .iter()
            .any(|w| w.eq_ignore_ascii_case(phrase))
    {
        if phrase.contains(' ') || is_everyday(&phrase.to_lowercase()) {
            ContextGuard::InNames
        } else {
            ContextGuard::RareWord
        }
    } else {
        guard
    }
}

pub fn vocabulary_hints(entries: &[VocabEntry]) -> Vec<String> {
    let mut ranked: Vec<(u32, usize, &str)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.enabled)
        .filter_map(|(idx, e)| {
            let trimmed = e.term.trim();
            if trimmed.is_empty() || !trimmed.chars().any(char::is_alphanumeric) {
                None
            } else {
                Some((e.hits, idx, trimmed))
            }
        })
        .collect();

    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut seen: FastMap<u64, usize> =
        FastMap::with_capacity_and_hasher(ranked.len(), Default::default());
    let mut collisions: Vec<&str> = Vec::new();
    let mut hints: Vec<String> = Vec::with_capacity(ranked.len());

    for (_, _, term) in ranked {
        let hash = fnv1a_lower_str(term);
        match seen.get(&hash) {
            Some(&idx) if hints[idx].eq_ignore_ascii_case(term) => continue,
            Some(_) => {
                if collisions
                    .iter()
                    .any(|prev| prev.eq_ignore_ascii_case(term))
                {
                    continue;
                }
                collisions.push(term);
            }
            None => {
                seen.insert(hash, hints.len());
            }
        }
        hints.push(term.to_owned());
    }

    hints
}

/// The matched words spell a word in `kept`, and the term would write other letters.
fn respells_kept(
    tokens: &[TokenSpan],
    arena: &str,
    vocab_arena: &str,
    term: &CompiledTerm,
    kept: &[String],
) -> bool {
    if kept.is_empty() {
        return false;
    }
    let letters = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let said: String = tokens
        .iter()
        .map(|t| letters(&arena[t.base_lower.clone()]))
        .collect();
    kept.contains(&said) && letters(term.term.get(vocab_arena)) != said
}

#[allow(clippy::too_many_arguments)]
fn emit_replacement(
    text: &str,
    tokens: &[TokenSpan],
    start: usize,
    end: usize,
    vocab_arena: &str,
    term: &CompiledTerm,
    suffix: MatchSuffix,
    out: &mut String,
) {
    let first = &tokens[start];
    let last = &tokens[end - 1];
    out.push_str(&text[first.gap_before.clone()]);
    out.push_str(&text[first.leading.clone()]);
    out.push_str(term.term.get(vocab_arena));
    match suffix {
        MatchSuffix::None => {}
        MatchSuffix::Plural => {
            if !term.ends_with_s {
                if term.ends_with_sibilant {
                    out.push_str("es");
                } else {
                    out.push('s');
                }
            }
        }
        MatchSuffix::PossessiveAscii => out.push_str("'s"),
        MatchSuffix::PossessiveCurly => out.push_str("’s"),
        MatchSuffix::TrailingApostropheAscii => out.push('\''),
        MatchSuffix::TrailingApostropheCurly => out.push('’'),
        MatchSuffix::PluralPossessiveAscii => {
            if term.ends_with_s {
                out.push('\'');
            } else {
                out.push_str("s'");
            }
        }
        MatchSuffix::PluralPossessiveCurly => {
            if term.ends_with_s {
                out.push('’');
            } else {
                out.push_str("s’");
            }
        }
    }
    out.push_str(&text[last.trailing.clone()]);
}

fn fnv1a_lower_str(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for b in s.bytes() {
        h ^= u64::from(b.to_ascii_lowercase());
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn build_range_index<T, K, F>(items: &[T], key_of: F) -> FastMap<K, (u32, u32)>
where
    K: Eq + std::hash::Hash + Copy,
    F: Fn(&T) -> K,
{
    let mut map = FastMap::with_capacity_and_hasher(items.len(), Default::default());
    let mut i = 0;
    while i < items.len() {
        let key = key_of(&items[i]);
        let start = i as u32;
        i += 1;
        while i < items.len() && key_of(&items[i]) == key {
            i += 1;
        }
        map.insert(key, (start, i as u32));
    }
    map
}

fn push_arena(arena: &mut String, s: &str) -> ArenaSlice {
    let start = arena.len() as u32;
    arena.push_str(s);
    ArenaSlice {
        start,
        len: s.len().min(u16::MAX as usize) as u16,
    }
}

fn push_arena_lower(arena: &mut String, s: &str) -> ArenaSlice {
    let start = arena.len();
    if s.is_ascii() && s.len() <= 64 {
        let mut buf = [0u8; 64];
        for (dst, &src) in buf.iter_mut().zip(s.as_bytes()) {
            *dst = src.to_ascii_lowercase();
        }
        if let Ok(lower) = std::str::from_utf8(&buf[..s.len()]) {
            arena.push_str(lower);
        }
    } else if s.is_ascii() {
        arena.reserve(s.len());
        for b in s.bytes() {
            arena.push(b.to_ascii_lowercase() as char);
        }
    } else {
        for ch in s.chars() {
            if ch == '’' {
                arena.push('\'');
            } else {
                for lc in ch.to_lowercase() {
                    arena.push(lc);
                }
            }
        }
    }
    ArenaSlice {
        start: start as u32,
        len: (arena.len() - start).min(u16::MAX as usize) as u16,
    }
}

fn push_term_parts(term: &str, arena: &mut String, out: &mut Vec<ArenaSlice>) {
    for raw in term.split(|c: char| c.is_whitespace() || c == '-') {
        let trimmed = raw.trim_matches(|c: char| is_leading_punct(c) || is_trailing_punct(c));
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.is_ascii() {
            let bytes = trimmed.as_bytes();
            let mut start = 0;
            for i in 1..bytes.len() {
                let prev = bytes[i - 1];
                let cur = bytes[i];
                let next = bytes.get(i + 1).copied();
                let boundary = (prev.is_ascii_lowercase() && cur.is_ascii_uppercase())
                    || (prev.is_ascii_uppercase()
                        && cur.is_ascii_uppercase()
                        && next.is_some_and(|b| b.is_ascii_lowercase()));
                if boundary {
                    out.push(push_arena_lower(arena, &trimmed[start..i]));
                    start = i;
                }
            }
            out.push(push_arena_lower(arena, &trimmed[start..]));
        } else {
            let chars: Vec<char> = trimmed.chars().collect();
            let mut start = 0;
            for i in 1..chars.len() {
                let prev = chars[i - 1];
                let cur = chars[i];
                let next = chars.get(i + 1).copied();
                let boundary = (prev.is_lowercase() && cur.is_uppercase())
                    || (prev.is_uppercase()
                        && cur.is_uppercase()
                        && next.is_some_and(char::is_lowercase));
                if boundary {
                    let piece: String = chars[start..i].iter().collect();
                    out.push(push_arena_lower(arena, &piece));
                    start = i;
                }
            }
            let piece: String = chars[start..].iter().collect();
            out.push(push_arena_lower(arena, &piece));
        }
    }
}

fn push_phrase_tokens(phrase: &str, arena: &mut String, out: &mut Vec<ArenaSlice>) {
    for raw in phrase.split(|c: char| c.is_whitespace() || c == '-') {
        let trimmed = raw.trim_matches(|c: char| is_leading_punct(c) || is_trailing_punct(c));
        if !trimmed.is_empty() {
            out.push(push_arena_lower(arena, trimmed));
        }
    }
}

fn push_merged_alnum(parts: &[ArenaSlice], arena: &mut String) -> ArenaSlice {
    let start = arena.len();
    let mut buf = [0u8; 64];
    let mut len = 0usize;
    let mut all_ascii = true;

    for &part in parts {
        let s = part.start as usize;
        let e = s + usize::from(part.len);
        for &b in &arena.as_bytes()[s..e] {
            if !b.is_ascii() {
                all_ascii = false;
                break;
            }
            if b.is_ascii_alphanumeric() {
                if len < buf.len() {
                    buf[len] = b;
                    len += 1;
                } else {
                    all_ascii = false;
                    break;
                }
            }
        }
        if !all_ascii {
            break;
        }
    }

    if all_ascii {
        if let Ok(merged) = std::str::from_utf8(&buf[..len]) {
            arena.push_str(merged);
        }
    } else {
        let mut owned = String::new();
        for &part in parts {
            for ch in part.get(arena).chars() {
                if ch.is_alphanumeric() {
                    owned.push(ch);
                }
            }
        }
        arena.push_str(&owned);
    }

    ArenaSlice {
        start: start as u32,
        len: (arena.len() - start).min(u16::MAX as usize) as u16,
    }
}

fn term_sibilant_flags(term: &str) -> (bool, bool) {
    let bytes = term.as_bytes();
    let Some(&last) = bytes.last() else {
        return (false, false);
    };
    let last_l = last.to_ascii_lowercase();
    let ends_s = last_l == b's';
    let ends_sib = matches!(last_l, b's' | b'x' | b'z')
        || (bytes.len() >= 2
            && last_l == b'h'
            && matches!(bytes[bytes.len() - 2].to_ascii_lowercase(), b'c' | b's'));
    (ends_s, ends_sib)
}

fn contains_ascii_ci(haystack: &str, needle_lower: &[u8]) -> bool {
    let h = haystack.as_bytes();
    if h.len() < needle_lower.len() {
        return false;
    }
    h.windows(needle_lower.len()).any(|w| {
        w.iter()
            .zip(needle_lower)
            .all(|(&a, &b)| a.to_ascii_lowercase() == b)
    })
}
