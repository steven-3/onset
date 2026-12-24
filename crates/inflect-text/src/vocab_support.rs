use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextGuard {
    None,
    SecretAlias,
    SingleSecretAlias,
    CloudAlias,
    /// An ordinary word too. Only where the text shows a name.
    InNames,
    /// An ordinary word that people hardly ever say ("clawed"). Not where the text shows that
    /// they did.
    RareWord,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PossessiveKind {
    None,
    Ascii,
    Curly,
    TrailingAscii,
    TrailingCurly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MatchSuffix {
    None,
    Plural,
    PossessiveAscii,
    PossessiveCurly,
    TrailingApostropheAscii,
    TrailingApostropheCurly,
    PluralPossessiveAscii,
    PluralPossessiveCurly,
}

impl PossessiveKind {
    pub(crate) fn as_suffix(self) -> MatchSuffix {
        match self {
            Self::None => MatchSuffix::None,
            Self::Ascii => MatchSuffix::PossessiveAscii,
            Self::Curly => MatchSuffix::PossessiveCurly,
            Self::TrailingAscii => MatchSuffix::TrailingApostropheAscii,
            Self::TrailingCurly => MatchSuffix::TrailingApostropheCurly,
        }
    }

    pub(crate) fn as_plural_suffix(self) -> Option<MatchSuffix> {
        match self {
            Self::None => Some(MatchSuffix::Plural),
            Self::TrailingAscii => Some(MatchSuffix::PluralPossessiveAscii),
            Self::TrailingCurly => Some(MatchSuffix::PluralPossessiveCurly),
            Self::Ascii | Self::Curly => None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TokenSpan {
    pub(crate) gap_before: Range<usize>,
    pub(crate) leading: Range<usize>,
    pub(crate) word: Range<usize>,
    pub(crate) trailing: Range<usize>,
    pub(crate) base_lower: Range<usize>,
    pub(crate) possessive: PossessiveKind,
    pub(crate) ends_clause: bool,
    pub(crate) has_newline_before: bool,
    /// Written with a capital, and not only capitals.
    pub(crate) capital: bool,
    pub(crate) ends_sentence: bool,
}

pub(crate) fn can_bridge(prev: &TokenSpan, next: &TokenSpan) -> bool {
    !prev.ends_clause
        && !next.has_newline_before
        && prev.trailing.is_empty()
        && next.leading.is_empty()
}

pub(crate) fn span_is_continuous(tokens: &[TokenSpan], start: usize, end: usize) -> bool {
    for idx in start..end.saturating_sub(1) {
        if !can_bridge(&tokens[idx], &tokens[idx + 1]) {
            return false;
        }
    }
    true
}

pub(crate) fn tokenize_for_vocab(text: &str) -> (Vec<TokenSpan>, String, usize) {
    let mut tokens = Vec::with_capacity(text.len() / 5 + 4);
    let mut lower_arena = String::with_capacity(text.len());
    let mut cursor = 0;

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
            return (tokens, lower_arena, gap_start);
        }

        let chunk_start = cursor;
        while cursor < text.len() {
            let ch = text[cursor..].chars().next().unwrap();
            if ch.is_whitespace() {
                break;
            }
            cursor += ch.len_utf8();
        }
        let chunk_end = cursor;
        let chunk = &text[chunk_start..chunk_end];

        if should_split_hyphen(chunk) {
            let mut sub_offset = 0;
            let mut first_part = true;
            for part in chunk.split('-') {
                let abs_start = chunk_start + sub_offset;
                let abs_end = abs_start + part.len();
                let gap = if first_part {
                    gap_start..gap_end
                } else {
                    (abs_start - 1)..abs_start
                };
                push_token(text, gap, abs_start, abs_end, &mut tokens, &mut lower_arena);
                sub_offset += part.len() + 1;
                first_part = false;
            }
        } else {
            push_token(
                text,
                gap_start..gap_end,
                chunk_start,
                chunk_end,
                &mut tokens,
                &mut lower_arena,
            );
        }
    }

    (tokens, lower_arena, text.len())
}

fn should_split_hyphen(chunk: &str) -> bool {
    if !chunk.contains('-') || chunk.contains("://") || chunk.contains('/') || chunk.contains('_') {
        return false;
    }
    let mut count = 0;
    for part in chunk.split('-') {
        if part.is_empty() || !part.chars().any(char::is_alphanumeric) {
            return false;
        }
        count += 1;
    }
    count >= 2
}

fn push_token(
    text: &str,
    gap_before: Range<usize>,
    abs_start: usize,
    abs_end: usize,
    tokens: &mut Vec<TokenSpan>,
    lower_arena: &mut String,
) {
    let slice = &text[abs_start..abs_end];
    let lead_len = slice
        .char_indices()
        .find(|(_, c)| !is_leading_punct(*c))
        .map_or(slice.len(), |(idx, _)| idx);

    let after_lead = &slice[lead_len..];
    let trail_start_rel = after_lead
        .char_indices()
        .rev()
        .find(|(_, c)| !is_trailing_punct(*c))
        .map_or(0, |(idx, c)| idx + c.len_utf8());

    let word_start = abs_start + lead_len;
    let word_end = word_start + trail_start_rel;
    let leading = abs_start..word_start;
    let word = word_start..word_end;
    let trailing = word_end..abs_end;

    let core = &text[word.clone()];
    let (base, possessive) = strip_possessive(core);

    let base_start = lower_arena.len();
    if base.is_ascii() {
        for b in base.bytes() {
            lower_arena.push(b.to_ascii_lowercase() as char);
        }
    } else {
        for ch in base.chars() {
            if ch == '’' {
                lower_arena.push('\'');
            } else {
                for lc in ch.to_lowercase() {
                    lower_arena.push(lc);
                }
            }
        }
    }
    let base_end = lower_arena.len();

    let ends_clause = text[trailing.clone()]
        .chars()
        .any(|c| matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '—' | '–' | '…'));
    let ends_sentence = text[trailing.clone()]
        .chars()
        .any(|c| matches!(c, '.' | '!' | '?' | ':' | '…'));
    let has_newline_before = text[gap_before.clone()].contains('\n');
    let capital = core.chars().next().is_some_and(char::is_uppercase)
        && (core.chars().any(char::is_lowercase) || core.chars().count() == 1);

    tokens.push(TokenSpan {
        gap_before,
        leading,
        word,
        trailing,
        base_lower: base_start..base_end,
        possessive,
        ends_clause,
        has_newline_before,
        capital,
        ends_sentence,
    });
}

fn strip_possessive(word: &str) -> (&str, PossessiveKind) {
    if let Some(stem) = word.strip_suffix("'s").or_else(|| word.strip_suffix("'S"))
        && !stem.is_empty()
    {
        return (stem, PossessiveKind::Ascii);
    }
    if let Some(stem) = word.strip_suffix("’s").or_else(|| word.strip_suffix("’S"))
        && !stem.is_empty()
    {
        return (stem, PossessiveKind::Curly);
    }
    if let Some(stem) = word.strip_suffix('\'')
        && (stem.ends_with('s') || stem.ends_with('S'))
        && stem.len() >= 3
    {
        return (stem, PossessiveKind::TrailingAscii);
    }
    if let Some(stem) = word.strip_suffix('’')
        && (stem.ends_with('s') || stem.ends_with('S'))
        && stem.len() >= 3
    {
        return (stem, PossessiveKind::TrailingCurly);
    }
    (word, PossessiveKind::None)
}

pub(crate) fn strip_plural_stem(word: &str) -> Option<(&str, bool)> {
    if word.len() <= 3 {
        return None;
    }
    if let Some(stem) = word.strip_suffix("es")
        && (stem.ends_with('s')
            || stem.ends_with('x')
            || stem.ends_with('z')
            || stem.ends_with("ch")
            || stem.ends_with("sh"))
    {
        return Some((stem, true));
    }
    if let Some(stem) = word.strip_suffix('s')
        && !stem.ends_with('s')
        && !stem.ends_with('u')
        && !stem.ends_with('i')
        && stem.len() >= 3
    {
        return Some((stem, false));
    }
    None
}

pub(crate) fn is_leading_punct(c: char) -> bool {
    matches!(c, '"' | '“' | '‘' | '\'' | '(' | '[' | '{')
}

pub(crate) fn is_trailing_punct(c: char) -> bool {
    matches!(
        c,
        '.' | ',' | '!' | '?' | ';' | ':' | '…' | '"' | '”' | ')' | ']' | '}' | '—' | '–'
    )
}

pub(crate) fn detect_guard(
    last_word: &str,
    alias_len: usize,
    term_has_secret: bool,
    term_has_cloud: bool,
) -> ContextGuard {
    if (last_word == "secret" || last_word == "secrets") && !term_has_secret {
        return if alias_len == 1 {
            ContextGuard::SingleSecretAlias
        } else {
            ContextGuard::SecretAlias
        };
    }
    if last_word == "cloud" && !term_has_cloud {
        return ContextGuard::CloudAlias;
    }
    ContextGuard::None
}

pub(crate) fn guard_allows(
    guard: ContextGuard,
    tokens: &[TokenSpan],
    arena: &str,
    start: usize,
    end: usize,
) -> bool {
    match guard {
        ContextGuard::None => true,
        ContextGuard::SecretAlias => secret_context_allows(tokens, arena, start, end, false),
        ContextGuard::SingleSecretAlias => secret_context_allows(tokens, arena, start, end, true),
        ContextGuard::CloudAlias => cloud_context_allows(tokens, arena, start, end),
        ContextGuard::InNames => shows_a_name(tokens, arena, start, end),
        ContextGuard::RareWord => {
            shows_a_name(tokens, arena, start, end) || !shows_the_word(tokens, arena, start, end)
        }
    }
}

fn right_word<'a>(tokens: &[TokenSpan], arena: &'a str, end: usize) -> Option<&'a str> {
    if end >= tokens.len() || tokens[end - 1].ends_clause || tokens[end].has_newline_before {
        return None;
    }
    Some(&arena[tokens[end].base_lower.clone()])
}

fn left_word<'a>(tokens: &[TokenSpan], arena: &'a str, start: usize) -> Option<&'a str> {
    if start == 0 || tokens[start - 1].ends_clause || tokens[start].has_newline_before {
        return None;
    }
    Some(&arena[tokens[start - 1].base_lower.clone()])
}

fn secret_context_allows(
    tokens: &[TokenSpan],
    arena: &str,
    start: usize,
    end: usize,
    single_word: bool,
) -> bool {
    if let Some(next) = right_word(tokens, arena, end)
        && SECRET_FOLLOW_NOUNS.contains(&next)
    {
        return false;
    }

    if single_word
        && let Some(prev) = left_word(tokens, arena, start)
        && SINGLE_SECRET_LEFT_BLOCKERS.contains(&prev)
    {
        return false;
    }

    let mut idx = start;
    let mut modifiers_seen = 0;
    while idx > 0 && modifiers_seen < 3 {
        if tokens[idx - 1].ends_clause || tokens[idx].has_newline_before {
            break;
        }
        idx -= 1;
        let word = &arena[tokens[idx].base_lower.clone()];
        if SECRET_LEFT_VERBS.contains(&word) {
            return false;
        }
        if SECRET_BRIDGE_MODIFIERS.contains(&word) {
            modifiers_seen += 1;
        } else {
            break;
        }
    }

    true
}

fn cloud_context_allows(tokens: &[TokenSpan], arena: &str, start: usize, end: usize) -> bool {
    let next = right_word(tokens, arena, end);
    if let Some(next_word) = next
        && CLOUD_FOLLOW_NOUNS.contains(&next_word)
    {
        return false;
    }

    if let Some(prev) = left_word(tokens, arena, start) {
        if CLOUD_LEFT_MODIFIERS.contains(&prev) {
            return false;
        }
        if prev == "the" && !matches!(next, Some("code" | "desktop" | "api" | "model" | "app")) {
            return false;
        }
    }

    true
}

/// Whether the text around an ordinary word shows that a name was said there: "ask Mark" and
/// "Mark said", not "mark the date". Says no unless something plainly speaks for a name, because a
/// name in its other spelling is a small mistake and a wrong name in place of a word is a big one.
fn shows_a_name(tokens: &[TokenSpan], arena: &str, start: usize, end: usize) -> bool {
    let word = &arena[tokens[start].base_lower.clone()];
    let (first, last) = (&tokens[start], &tokens[end - 1]);
    let left = left_word(tokens, arena, start);
    let next = right_word(tokens, arena, end);
    if left.is_some_and(|left| BEFORE_A_NOUN.contains(&left)) {
        return false;
    }
    let starts_sentence = start == 0
        || first.has_newline_before
        || tokens[start - 1].ends_sentence
        || !first.leading.is_empty();

    // The recognizer writes a name with a capital. A month has one too.
    if first.capital && !starts_sentence && !crate::learn::is_calendar_word(word) {
        return true;
    }
    if let Some(left) = left {
        if GREETINGS.contains(&left) {
            return next.is_none_or(|next| !BEFORE_A_NOUN.contains(&next));
        }
        let is_noun = start >= 2
            && left_word(tokens, arena, start - 1).is_some_and(|w| BEFORE_A_NOUN.contains(&w));
        // In "ask frank questions" a small letter and the next word speak for the word.
        let may_be_a_name = first.capital || next.is_none_or(crate::learn::is_function_word);
        if BEFORE_A_PERSON.contains(&left) && !is_noun && may_be_a_name {
            return true;
        }
    }
    if !first.capital || !starts_sentence {
        return false;
    }
    if last.possessive != PossessiveKind::None {
        return true;
    }
    // "Mark, can you …"
    if last.ends_clause {
        let after = tokens.get(end).map(|t| &arena[t.base_lower.clone()]);
        return !last.ends_sentence && after.is_some_and(|w| AFTER_AN_ADDRESS.contains(&w));
    }
    let Some(next) = next else {
        return false;
    };
    // "Mark Olsen", "Mark said", "Mark is coming"
    let person_does =
        || right_word(tokens, arena, end + 1).is_some_and(|w| PEOPLE_ARE.contains(&w));
    (tokens[end].capital && next != "i" && !next.starts_with("i'"))
        || PEOPLE_DO.contains(&next)
        || (matches!(next, "is" | "was" | "will" | "isn't" | "wasn't" | "has") && person_does())
}

/// Whether the text around a rare ordinary word shows that it was meant: "the cat clawed the
/// sofa", "a crock of soup".
fn shows_the_word(tokens: &[TokenSpan], arena: &str, start: usize, end: usize) -> bool {
    let word = &arena[tokens[start].base_lower.clone()];
    let left = left_word(tokens, arena, start);
    let next = right_word(tokens, arena, end);
    if next == Some("of") || left.is_some_and(|w| matches!(w, "a" | "an" | "to")) && next.is_none()
    {
        return true;
    }
    if !word.ends_with("ed") && !word.ends_with("ing") {
        return false;
    }
    // Something somebody did, with who did it before or with what they did it to behind.
    left.is_some_and(|w| WHO_DID.contains(&w))
        || (next.is_some_and(|w| BEFORE_A_NOUN.contains(&w) || AFTER_A_DEED.contains(&w))
            && left.is_some_and(|w| !BEFORE_A_PERSON.contains(&w) && !GIVES_TO.contains(&w)))
}

const WHO_DID: &[&str] = &[
    "be", "been", "being", "had", "has", "have", "he", "i", "it", "she", "they", "was", "we",
    "were", "who", "you",
];

const AFTER_A_DEED: &[&str] = &[
    "at", "away", "back", "down", "it", "me", "off", "open", "out", "them", "through", "up", "us",
];

/// Verbs and prepositions with a name behind them, and something else behind the name.
const GIVES_TO: &[&str] = &[
    "about", "and", "at", "by", "for", "from", "gave", "give", "giving", "in", "into", "let",
    "like", "of", "on", "or", "open", "send", "sent", "show", "showed", "than", "through", "to",
    "use", "used", "using", "via", "with", "without",
];

/// What stands before a noun or an object, and not before a person's name.
const BEFORE_A_NOUN: &[&str] = &[
    "a", "an", "any", "each", "every", "her", "his", "its", "my", "no", "our", "some", "that",
    "the", "their", "these", "this", "those", "what", "which", "your",
];

const GREETINGS: &[&str] = &["dear", "hello", "hey", "hi", "thanks"];

const BEFORE_A_PERSON: &[&str] = &[
    "ask", "asked", "asking", "email", "emailed", "invite", "invited", "meet", "met", "remind",
    "tell", "telling", "told",
];

const AFTER_AN_ADDRESS: &[&str] = &[
    "are", "can", "could", "did", "do", "have", "how", "please", "thank", "thanks", "what", "when",
    "where", "why", "will", "would", "you", "your",
];

const PEOPLE_DO: &[&str] = &[
    "agreed",
    "agrees",
    "asked",
    "asks",
    "called",
    "came",
    "emailed",
    "forgot",
    "joined",
    "knew",
    "knows",
    "left",
    "liked",
    "likes",
    "loved",
    "loves",
    "mentioned",
    "replied",
    "said",
    "says",
    "sent",
    "suggested",
    "texted",
    "thinks",
    "thought",
    "told",
    "wanted",
    "wants",
    "went",
    "wrote",
];

/// Not "still" or "not": "Rice is still cooking."
const PEOPLE_ARE: &[&str] = &[
    "asked", "asking", "away", "bringing", "calling", "coming", "getting", "going", "here",
    "joining", "late", "leaving", "looking", "out", "running", "sick", "taking", "talking",
    "trying", "waiting", "working",
];

const SECRET_FOLLOW_NOUNS: &[&str] = &[
    "agent",
    "code",
    "credential",
    "credentials",
    "door",
    "env",
    "file",
    "files",
    "garden",
    "identity",
    "key",
    "keys",
    "location",
    "manager",
    "menu",
    "message",
    "mission",
    "passage",
    "password",
    "passwords",
    "plan",
    "plans",
    "project",
    "recipe",
    "room",
    "santa",
    "sauce",
    "store",
    "token",
    "tokens",
    "value",
    "values",
    "var",
    "variable",
    "variables",
    "vars",
    "vault",
    "weapon",
];

const SECRET_LEFT_VERBS: &[&str] = &[
    "expose",
    "exposed",
    "hid",
    "hide",
    "hiding",
    "hold",
    "held",
    "holding",
    "keep",
    "keeping",
    "kept",
    "leak",
    "leaked",
    "leaking",
    "leave",
    "leaving",
    "left",
    "made",
    "make",
    "making",
    "remain",
    "remained",
    "remaining",
    "reveal",
    "revealed",
    "rotate",
    "rotated",
    "share",
    "shared",
    "spill",
    "spilled",
    "stay",
    "stayed",
    "staying",
];

const SECRET_BRIDGE_MODIFIERS: &[&str] = &[
    "a",
    "all",
    "an",
    "both",
    "completely",
    "entire",
    "her",
    "his",
    "its",
    "my",
    "new",
    "our",
    "staging",
    "still",
    "strictly",
    "that",
    "the",
    "their",
    "these",
    "this",
    "those",
    "whole",
    "your",
];

const SINGLE_SECRET_LEFT_BLOCKERS: &[&str] = &[
    "a", "an", "api", "best", "big", "client", "dark", "deep", "dirty", "her", "his", "its",
    "little", "my", "open", "our", "private", "shared", "the", "their", "top", "trade", "your",
];

const CLOUD_FOLLOW_NOUNS: &[&str] = &[
    "backup",
    "backups",
    "burst",
    "computing",
    "cover",
    "deck",
    "drive",
    "formation",
    "formations",
    "function",
    "functions",
    "hosting",
    "infrastructure",
    "layer",
    "native",
    "platform",
    "provider",
    "providers",
    "run",
    "server",
    "servers",
    "service",
    "services",
    "storage",
    "sync",
];

const CLOUD_LEFT_MODIFIERS: &[&str] = &[
    "alibaba", "apple", "aws", "azure", "cirrus", "cumulus", "dark", "dust", "gas", "google",
    "gray", "grey", "hybrid", "ibm", "multi", "mushroom", "oracle", "private", "public", "rain",
    "smoke", "storm", "stratus", "thunder", "white",
];
