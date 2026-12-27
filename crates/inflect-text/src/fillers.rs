use inflect_core::{ModeKind, Result};
use std::ops::Range;

mod asides;
mod commas;
mod like;
mod marks;
mod repeats;
mod restarts;
mod second_try;
mod taken_back;

use asides::remove_asides;
use commas::settle_commas;
pub(crate) use commas::{clash, is_auxiliary, joins_with_a_comma};
use like::{is_filler_like, is_ly_adverb, is_quality, starts_a_noun_phrase};
pub(crate) use like::{is_plain_verb, names_what_it_takes};
use marks::{drop_a_loose_end, mend_marks};
use repeats::remove_stutters_and_repeats;
pub(crate) use restarts::collide;
use restarts::remove_restarts;
use second_try::remove_first_tries;
pub use taken_back::without_what_was_taken_back;

/// How far speech is taken towards what a person would write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Depth {
    /// A message to a friend: hesitations and restarts go, the way someone talks stays.
    Tone,
    /// What no reader misses goes too.
    Light,
    /// A text that comes to the point.
    Deep,
}

impl Depth {
    pub(crate) fn of(mode: &ModeKind) -> Self {
        match mode {
            ModeKind::Casual => Self::Tone,
            ModeKind::Prompt | ModeKind::Professional => Self::Deep,
            ModeKind::Raw | ModeKind::Clean | ModeKind::Custom { .. } => Self::Light,
        }
    }
}

pub fn remove_fillers(text: &str) -> Result<String> {
    from_speech(text, Depth::Light)
}

/// `text` without what was said and not meant to be written, and with the marks around each cut
/// mended.
pub(crate) fn from_speech(text: &str, depth: Depth) -> Result<String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }

    let (mut tokens, lower_arena) = tokenize(text);
    if tokens.is_empty() {
        return Ok(String::new());
    }
    if !looks_english_for_fillers(&tokens, &lower_arena) {
        return Ok(text.to_owned());
    }

    // Restarts and marks are read from English word order. A text that may be in another language,
    // "Ich war in dem Garten, in dem alten Garten", keeps them.
    let english = !crate::smart::looks_foreign(text);

    remove_hesitations(&mut tokens, &lower_arena);
    compact(&mut tokens);

    // "The, like, you know, the": without the second one the first stands before other words.
    for _ in 0..2 {
        let said = tokens.len();
        remove_filler_phrases_and_like(&mut tokens, &lower_arena);
        compact(&mut tokens);
        if tokens.len() == said {
            break;
        }
    }
    if english {
        remove_asides(&mut tokens, &lower_arena, depth);
        compact(&mut tokens);
    }
    remove_restarts(&mut tokens, &lower_arena);
    compact(&mut tokens);
    settle_commas(&mut tokens, &lower_arena);

    // "If, if we, if we could": once "if" stands there once, "if we" stands there twice.
    for _ in 0..3 {
        let said = tokens.len();
        remove_stutters_and_repeats(&mut tokens, &lower_arena);
        compact(&mut tokens);
        settle_commas(&mut tokens, &lower_arena);
        if tokens.len() == said {
            break;
        }
    }

    remove_false_starts(&mut tokens, &lower_arena);
    compact(&mut tokens);
    if english {
        // What stood between two copies of a word may be gone now.
        if remove_first_tries(&mut tokens, &lower_arena) {
            compact(&mut tokens);
            remove_stutters_and_repeats(&mut tokens, &lower_arena);
            compact(&mut tokens);
        }
        mend_marks(&mut tokens, &lower_arena);
        drop_a_loose_end(&mut tokens, &lower_arena);
        compact(&mut tokens);
    }

    Ok(render_tokens(&tokens))
}

#[derive(Debug, Clone)]
struct Token<'a> {
    gap_before: &'a str,
    leading: &'a str,
    word: &'a str,
    lower: Range<usize>,
    trailing: &'a str,
    extra_terminal: Option<char>,
    protected: bool,
    removed: bool,
    had_hesitation_after: bool,
    /// The speaker paused after the filler that was cut here.
    paused_after_cut: bool,
    /// What was cut here is a phrase ("you know"), which mostly stands between two clauses.
    phrase_after: bool,
    /// The last word of a phrase said more than once.
    repeated: bool,
    transfer_cap: bool,
    /// The sentence it opened goes on from the one before.
    lower_first: bool,
}

impl<'a> Token<'a> {
    #[inline]
    fn lower_str<'b>(&self, arena: &'b str) -> &'b str {
        &arena[self.lower.clone()]
    }

    fn ends_sentence(&self) -> bool {
        self.extra_terminal.is_some() || self.trailing.chars().any(|c| matches!(c, '.' | '!' | '?'))
    }

    fn ends_comma(&self) -> bool {
        self.extra_terminal.is_none() && self.trailing.ends_with(',')
    }

    /// A pause follows: a comma, or the comma of a filler that was cut.
    fn pauses(&self) -> bool {
        self.ends_comma() || (self.paused_after_cut && !self.ends_sentence())
    }

    fn has_newline_before(&self) -> bool {
        self.gap_before.contains('\n')
    }

    fn starts_uppercase(&self) -> bool {
        self.word.chars().next().is_some_and(char::is_uppercase)
    }

    fn is_numeric(&self) -> bool {
        !self.word.is_empty() && self.word.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    }

    fn strip_trailing_comma(&mut self) {
        if let Some(stripped) = self.trailing.strip_suffix(',') {
            self.trailing = stripped;
        }
    }

    fn terminal_punct(&self) -> Option<char> {
        self.extra_terminal.or_else(|| {
            self.trailing
                .chars()
                .rev()
                .find(|c| matches!(c, '.' | '!' | '?'))
        })
    }
}

fn tokenize(text: &str) -> (Vec<Token<'_>>, String) {
    let mut tokens = Vec::with_capacity(text.len() / 5 + 4);
    let mut lower_arena = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut in_double_quote = false;
    let mut in_curly_quote = false;
    let mut in_backtick = false;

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

        let started_protected = in_double_quote || in_curly_quote || in_backtick;
        let has_quote_or_code = chunk.contains('"')
            || chunk.contains('“')
            || chunk.contains('”')
            || chunk.contains('`');

        for ch in chunk.chars() {
            match ch {
                '"' => in_double_quote = !in_double_quote,
                '“' => in_curly_quote = true,
                '”' => in_curly_quote = false,
                '`' => in_backtick = !in_backtick,
                _ => {}
            }
        }

        let protected = started_protected
            || has_quote_or_code
            || in_double_quote
            || in_curly_quote
            || in_backtick;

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

        let lower_start = lower_arena.len();
        if word.is_ascii() {
            for b in word.bytes() {
                lower_arena.push(b.to_ascii_lowercase() as char);
            }
        } else {
            for ch in word.chars() {
                if ch == '’' {
                    lower_arena.push('\'');
                } else {
                    for lc in ch.to_lowercase() {
                        lower_arena.push(lc);
                    }
                }
            }
        }
        let lower_end = lower_arena.len();

        tokens.push(Token {
            gap_before: &text[gap_start..gap_end],
            leading,
            word,
            lower: lower_start..lower_end,
            trailing,
            extra_terminal: None,
            protected,
            removed: false,
            had_hesitation_after: false,
            paused_after_cut: false,
            phrase_after: false,
            repeated: false,
            transfer_cap: false,
            lower_first: false,
        });
    }

    (tokens, lower_arena)
}

fn mark_removed<'a>(tokens: &mut [Token<'a>], start: usize, end: usize) {
    let was_cap = tokens[start].starts_uppercase();
    let starts_boundary = is_sentence_start(tokens, start);
    let had_newline = tokens[start].has_newline_before();
    let saved_gap = tokens[start].gap_before;
    let end_comma = tokens[end - 1].pauses();
    let end_terminal = tokens[end - 1].terminal_punct();

    let prev_idx = (0..start).rev().find(|&k| !tokens[k].removed);
    let next_idx = (end..tokens.len()).find(|&k| !tokens[k].removed);

    for tok in &mut tokens[start..end] {
        tok.removed = true;
    }

    if let Some(p) = prev_idx {
        tokens[p].had_hesitation_after = true;
        tokens[p].paused_after_cut |= end_comma;
        tokens[p].phrase_after |= end - start > 1;
        if tokens[p].ends_comma() && (end_terminal.is_some() || next_idx.is_none()) {
            tokens[p].strip_trailing_comma();
        }
        if let Some(term) = end_terminal
            && !tokens[p].ends_sentence()
            && next_idx.is_none_or(|n| {
                tokens[n].starts_uppercase()
                    || tokens[n].word.starts_with(|c: char| c.is_ascii_digit())
                    || tokens[n].transfer_cap
                    || tokens[n].has_newline_before()
            })
        {
            tokens[p].extra_terminal = Some(term);
        }
    }

    if let Some(n) = next_idx {
        if had_newline && !tokens[n].has_newline_before() {
            tokens[n].gap_before = saved_gap;
        }
        if (was_cap || starts_boundary) && (prev_idx.is_none() || starts_boundary) {
            tokens[n].transfer_cap = true;
        }
    }
}

fn is_sentence_start(tokens: &[Token<'_>], idx: usize) -> bool {
    if tokens[idx].has_newline_before() {
        return true;
    }
    match (0..idx).rev().find(|&k| !tokens[k].removed) {
        None => true,
        Some(prev) => tokens[prev].ends_sentence(),
    }
}

fn compact(tokens: &mut Vec<Token<'_>>) {
    tokens.retain(|t| !t.removed);
}

fn looks_english_for_fillers(tokens: &[Token<'_>], arena: &str) -> bool {
    let mut english = 0usize;
    let mut hesitations = 0usize;
    let mut other = 0usize;
    let mut foreign = 0usize;

    for (idx, tok) in tokens.iter().enumerate() {
        if tok.word.is_empty() {
            continue;
        }
        let w = tok.lower_str(arena);
        if matches!(
            w,
            "um" | "umm" | "ummm" | "uh" | "uhh" | "uhhh" | "erm" | "ermm" | "hmm" | "hmmm" | "hm"
        ) {
            hesitations += 1;
            continue;
        }
        if w == "i" || is_common_contraction(w) {
            english += 1;
            continue;
        }
        let base = w.strip_suffix("'s").unwrap_or(w);
        if base.len() < 2 || !base.chars().all(char::is_alphabetic) {
            continue;
        }
        if !is_sentence_start(tokens, idx) && tok.starts_uppercase() {
            continue;
        }
        if base.chars().any(|c| !is_latin(c)) {
            continue;
        }
        if crate::smart::is_foreign_word(base) {
            foreign += 1;
            other += 1;
        } else if crate::common_words::is_common_english_word(base)
            || crate::smart::is_spoken_english_word(base)
        {
            english += 1;
        } else {
            other += 1;
        }
    }

    if english > 0 {
        foreign == 0 || english > foreign
    } else {
        hesitations > 0 && other == 0
    }
}

fn is_latin(c: char) -> bool {
    c.is_ascii() || ('\u{00C0}'..='\u{024F}').contains(&c)
}

fn is_common_contraction(lower: &str) -> bool {
    is_subject_contraction(lower)
        || matches!(
            lower,
            "don't"
                | "doesn't"
                | "didn't"
                | "can't"
                | "won't"
                | "wouldn't"
                | "couldn't"
                | "shouldn't"
                | "isn't"
                | "aren't"
                | "wasn't"
                | "weren't"
                | "haven't"
                | "hasn't"
                | "hadn't"
                | "that's"
                | "there's"
                | "here's"
                | "what's"
                | "who's"
                | "where's"
                | "when's"
                | "how's"
                | "let's"
        )
}

fn remove_hesitations(tokens: &mut [Token<'_>], arena: &str) {
    let len = tokens.len();
    // Read on the first hesitation only: most dictations have none.
    let mut talk = None;
    for i in 0..len {
        if tokens[i].protected
            || tokens[i].removed
            || !is_hesitation_word(tokens[i].lower_str(arena))
        {
            continue;
        }
        if is_the_wanted_word(tokens, i, arena) {
            tokens[i - 1].strip_trailing_comma();
            tokens[i].strip_trailing_comma();
            continue;
        }
        let talk = *talk.get_or_insert_with(|| talk_about_words(tokens, arena));
        match named_by_the_talk(tokens, i, talk, arena) {
            Some(true) => {
                if let Some(p) = prev_active(tokens, i) {
                    tokens[p].strip_trailing_comma();
                }
            }
            Some(false) => {}
            None if is_hesitation(tokens, i, arena) => mark_removed(tokens, i, i + 1),
            None => {}
        }
    }
}

/// How sure it is that a dictation talks about words themselves ("the word like", "fillers").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TalkAboutWords {
    No,
    /// "Say" or "word" with nothing named after it.
    Maybe,
    Yes,
}

fn talk_about_words(tokens: &[Token<'_>], arena: &str) -> TalkAboutWords {
    let mut talk = TalkAboutWords::No;
    for (i, tok) in tokens.iter().enumerate() {
        let word = tok.lower_str(arena);
        if matches!(word, "filler" | "fillers" | "hesitation" | "hesitations") {
            return TalkAboutWords::Yes;
        }
        if !matches!(word, "word" | "words" | "say" | "saying" | "says" | "said") {
            continue;
        }
        let names_one = !tok.ends_sentence()
            && tokens.get(i + 1).is_some_and(|next| {
                let next = next.lower_str(arena);
                // "He said um we should go" hesitates, so "said" needs "like" after it.
                next == "like" && !tok.ends_comma()
                    || is_hesitation_word(next) && !tok.ends_comma() && word != "said"
            });
        if names_one {
            return TalkAboutWords::Yes;
        }
        if word != "said" {
            talk = TalkAboutWords::Maybe;
        }
    }
    talk
}

/// A hesitation sound the dictation names although no mention word stands right before it: in a
/// row of named words ("fillers like, um, and uh", "it catches uh"), or as the end of a sentence
/// that points back at one ("the same idea as, um."). `Some(true)` when the comma before it is
/// the recognizer's and goes.
fn named_by_the_talk(
    tokens: &[Token<'_>],
    idx: usize,
    talk: TalkAboutWords,
    arena: &str,
) -> Option<bool> {
    let p = prev_active(tokens, idx)?;
    if tokens[p].ends_sentence() || tokens[idx].has_newline_before() {
        return None;
    }
    let prev = tokens[p].lower_str(arena);
    if matches!(prev, "and" | "or")
        && prev_active(tokens, p).is_some_and(|like| is_mentioned_like(tokens, like, arena))
    {
        return Some(false);
    }
    if talk == TalkAboutWords::No {
        return None;
    }
    let next = next_active(tokens, idx)
        .filter(|&n| !tokens[idx].ends_sentence() && !tokens[n].has_newline_before());
    if let Some(n) = next {
        if talk != TalkAboutWords::Yes {
            return None;
        }
        if !tokens[p].ends_comma() {
            return CATCHING_VERBS.contains(&prev).then_some(false);
        }
        let joins_another = matches!(tokens[n].lower_str(arena), "and" | "or")
            && next_active(tokens, n)
                .is_some_and(|after| is_hesitation_word(tokens[after].lower_str(arena)));
        return (joins_another && is_mentioned_like(tokens, p, arena)).then_some(true);
    }
    let points_back = (0..idx)
        .rev()
        .take_while(|&k| !tokens[k].ends_sentence())
        .any(|k| matches!(tokens[k].lower_str(arena), "same" | "also" | "too"));
    let left_open = LEADS_TO_A_WORD.contains(&prev);
    let named = match talk {
        TalkAboutWords::Yes => points_back || left_open || CATCHING_VERBS.contains(&prev),
        _ => points_back && left_open,
    };
    named.then_some(true)
}

/// "I did want the word, um, in it": the sound is the word they wanted. Without it nothing says
/// which word that was, unlike in "change the word, um, in the title".
fn is_the_wanted_word(tokens: &[Token<'_>], idx: usize, arena: &str) -> bool {
    let word_at = |back: usize| {
        idx.checked_sub(back)
            .map_or("", |at| tokens[at].lower_str(arena))
    };
    if word_at(1) != "word" || word_at(2) != "the" || !tokens[idx - 1].ends_comma() {
        return false;
    }
    let wanted = WANTS_A_WORD.contains(&word_at(3))
        || matches!(word_at(3), "have" | "keep" | "leave" | "see")
            && word_at(4) == "to"
            && WANTS_A_WORD.contains(&word_at(5));
    let ends_there = tokens[idx].ends_sentence()
        || tokens.get(idx + 1).is_none_or(|next| {
            let next = next.lower_str(arena);
            next == "because" || MENTION_AFTER_COMMA_CONTINUATIONS.contains(&next)
        });
    wanted && ends_there
}

/// `word` names a word or says one ("the word", "say"), so the one after it is what it names.
pub(crate) fn is_mention_word(word: &str) -> bool {
    MENTION_NOUNS.contains(&word) || MENTION_VERBS.contains(&word)
}

/// `wrote` has fewer words than `said` that are hesitation sounds in English ("um", "er").
pub(crate) fn drops_a_hesitation_word(said: &str, wrote: &str) -> bool {
    let count = |text: &str| {
        let (tokens, arena) = tokenize(text);
        tokens
            .iter()
            .filter(|tok| is_hesitation_word(tok.lower_str(&arena)))
            .count()
    };
    count(wrote) < count(said)
}

/// "Not" and "no" in the languages a phone may name. Where one also means something else, an edit
/// that cuts it is refused once too often, and the text stays as it was said.
const NOT_IN_OTHER_LANGUAGES: &[&str] = &[
    "aldri", "aldrig", "geen", "ikke", "inga", "ingen", "inget", "inte", "jamais", "kein", "keine",
    "keinem", "keinen", "keiner", "keines", "mai", "nada", "nenhum", "nenhuma", "nessun",
    "nessuna", "nessuno", "ne", "nicht", "nichts", "nie", "niemals", "niemand", "niente", "niet",
    "niets", "no", "non", "nooit", "nunca", "não", "pas", "rien", "sin", "sans", "senza", "sem",
    "ohne", "uden", "uten", "utan", "zonder",
];

/// `wrote` says no less often than `said`, in another language than English.
pub(crate) fn drops_a_foreign_not(said: &str, wrote: &str) -> bool {
    let count = |text: &str| {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| NOT_IN_OTHER_LANGUAGES.contains(&word.to_lowercase().as_str()))
            .count()
    };
    count(wrote) < count(said)
}

/// `wrote`, an edit of `said`, leaves out a word the dictation talks about: a hesitation sound
/// the rules keep because the speaker names it, or the filler of "the word like" and "don't say
/// you know", which an edit may cut anywhere else.
pub(crate) fn drops_a_named_word(said: &str, wrote: &str) -> bool {
    let lower = |text: &str| -> Vec<String> {
        let (tokens, arena) = tokenize(text);
        tokens
            .iter()
            .map(|tok| tok.lower_str(&arena).to_owned())
            .collect()
    };
    let names_one = |pair: &&[String]| {
        matches!(
            pair[0].as_str(),
            "word" | "words" | "phrase" | "fillers" | "say" | "says" | "saying"
        ) && FILLER_STARTS.contains(&pair[1].as_str())
    };
    let hesitations = |words: &[String]| words.iter().filter(|w| is_hesitation_word(w)).count();
    let (spoken, edited) = (lower(said), lower(wrote));
    let hesitates = hesitations(&spoken) > 0;
    let named = || remove_fillers(said).map_or(0, |kept| hesitations(&lower(&kept)));
    spoken
        .windows(2)
        .filter(names_one)
        .any(|pair| !edited.windows(2).any(|kept| kept == pair))
        || (hesitates && hesitations(&edited) < named())
}

/// "Like" as the word itself: "the word like", "say like", "remove like".
fn is_mentioned_like(tokens: &[Token<'_>], idx: usize, arena: &str) -> bool {
    if tokens[idx].lower_str(arena) != "like" {
        return false;
    }
    let Some(p) = prev_active(tokens, idx).filter(|&p| !tokens[p].ends_sentence()) else {
        return false;
    };
    let prev = tokens[p].lower_str(arena);
    prev == "word"
        || (!tokens[p].ends_comma()
            && (MENTION_NOUNS.contains(&prev) || MENTION_VERBS.contains(&prev)))
}

fn is_hesitation(tokens: &[Token<'_>], idx: usize, arena: &str) -> bool {
    let tok = &tokens[idx];
    let w = tok.lower_str(arena);
    if !is_hesitation_word(w) {
        return false;
    }
    if is_mentioned_hesitation(tokens, idx, arena) || is_half_of_a_word(tokens, idx, arena) {
        return false;
    }
    match w {
        "er" | "err" => {
            if tok.word == "ER" {
                return false;
            }
            let prev = prev_active(tokens, idx).map(|k| tokens[k].lower_str(arena));
            // "Err on the side of caution."
            let is_the_verb = w == "err"
                && tok.trailing.is_empty()
                && next_active(tokens, idx).is_some_and(|n| tokens[n].lower_str(arena) == "on");
            !is_the_verb && !matches!(prev, Some("the" | "an" | "to" | "in" | "at"))
        }
        "mm" | "mmm" => {
            // "Ten mm of padding", "a few mm too wide": a recognizer sets the sound off with a mark
            // and writes the unit right after a word.
            let is_the_unit = tok.word == "mm"
                && prev_active(tokens, idx).is_some_and(|p| {
                    tokens[p].is_numeric() || tokens[p].trailing.is_empty() && !tokens[p].pauses()
                });
            !is_the_unit
        }
        _ => true,
    }
}

/// "Uh oh", "uh huh", "nuh uh" and "mm hmm" are words. So is the sound a sentence is about: "mm is
/// the unit", "hmm is not an answer".
fn is_half_of_a_word(tokens: &[Token<'_>], idx: usize, arena: &str) -> bool {
    let word = |at: usize| tokens.get(at).map_or("", |tok| tok.lower_str(arena));
    let unbroken = |at: usize| tokens[at].trailing.is_empty();
    let before = idx.checked_sub(1).filter(|&b| unbroken(b));
    let after = if unbroken(idx) { word(idx + 1) } else { "" };
    if matches!(
        (word(idx), after),
        ("uh", "oh" | "huh") | ("mm", "hmm" | "hm")
    ) || before
        .is_some_and(|b| matches!((word(b), word(idx)), ("nuh", "uh") | ("mm", "hmm" | "hm")))
    {
        return true;
    }
    let asks = tokens[idx..]
        .iter()
        .find(|tok| tok.ends_sentence())
        .is_some_and(|tok| tok.terminal_punct() == Some('?'))
        || matches!(
            word(idx + 2),
            "it" | "that" | "this" | "there" | "he" | "she" | "they" | "anyone" | "someone"
        );
    matches!(word(idx), "er" | "mm" | "hmm" | "hm")
        && matches!(after, "is" | "isn't" | "was" | "stands" | "means")
        && is_sentence_start(tokens, idx)
        && !asks
}

pub(crate) fn is_hesitation_word(lower: &str) -> bool {
    matches!(
        lower,
        "um" | "umm"
            | "ummm"
            | "uh"
            | "uhh"
            | "uhhh"
            | "erm"
            | "ermm"
            | "hmm"
            | "hmmm"
            | "hm"
            | "er"
            | "err"
            | "mm"
            | "mmm"
    )
}

fn is_mentioned_hesitation(tokens: &[Token<'_>], idx: usize, arena: &str) -> bool {
    if tokens[idx].has_newline_before() {
        return false;
    }
    let Some(p) = prev_active(tokens, idx) else {
        return false;
    };
    if tokens[p].ends_sentence() {
        return false;
    }
    let prev_word = tokens[p].lower_str(arena);

    // Part of a coordinated list of already-kept mentioned hesitations: "um and uh", "um, uh, and er".
    if is_hesitation_word(prev_word) {
        return true;
    }
    if matches!(prev_word, "and" | "or")
        && let Some(pp) = prev_active(tokens, p)
        && !tokens[pp].ends_sentence()
        && is_hesitation_word(tokens[pp].lower_str(arena))
    {
        return true;
    }

    let next_word = next_active(tokens, idx)
        .filter(|&n| !tokens[idx].ends_sentence() && !tokens[n].has_newline_before())
        .map(|n| tokens[n].lower_str(arena));

    if !tokens[p].ends_comma() {
        if MENTION_NOUNS.contains(&prev_word) {
            return true;
        }
        if prev_word == "like"
            && let Some(pp) = prev_active(tokens, p)
            && !tokens[pp].ends_sentence()
            && MENTION_NOUNS.contains(&tokens[pp].lower_str(arena))
        {
            return true;
        }
        if prev_word == "out"
            && let Some(pp) = prev_active(tokens, p)
            && !tokens[pp].ends_sentence()
            && MENTION_OUT_VERBS.contains(&tokens[pp].lower_str(arena))
        {
            return true;
        }
        if prev_word == "for"
            && let Some(pp) = prev_active(tokens, p)
            && !tokens[pp].ends_sentence()
            && MENTION_FOR_VERBS.contains(&tokens[pp].lower_str(arena))
        {
            return true;
        }
        if MENTION_VERBS.contains(&prev_word) {
            // Unpunctuated "He said um we should go" still removes "um" when a reported clause
            // opens right after "said".
            if prev_word == "said"
                && next_word.is_some_and(|n| REPORTED_CLAUSE_OPENERS.contains(&n))
            {
                return false;
            }
            return true;
        }
    } else if MENTION_COMMA_VERBS.contains(&prev_word) {
        // Recognizers sometimes put commas around a mentioned filler after "say" ("Just say, um,
        // if you get stuck."). Keep it when what follows is not a direct object or clause complement.
        if next_word.is_none_or(|n| MENTION_AFTER_COMMA_CONTINUATIONS.contains(&n)) {
            return true;
        }
    }

    false
}

fn remove_filler_phrases_and_like(tokens: &mut [Token<'_>], arena: &str) {
    let len = tokens.len();
    let mut i = 0;

    while i < len {
        if tokens[i].removed || tokens[i].protected {
            i += 1;
            continue;
        }

        if i + 1 < len
            && !tokens[i + 1].protected
            && !tokens[i].ends_sentence()
            && !tokens[i].ends_comma()
            && !tokens[i + 1].has_newline_before()
        {
            let pair = (tokens[i].lower_str(arena), tokens[i + 1].lower_str(arena));
            let should_remove_pair = match pair {
                ("you", "know") => is_filler_you_know(tokens, i, arena),
                ("i", "mean") => is_filler_i_mean(tokens, i, arena),
                ("sort", "of") | ("kind", "of") => is_filler_sort_or_kind_of(tokens, i, arena),
                _ => false,
            };
            if should_remove_pair && !leaves_two_open_words(tokens, i, i + 1, arena) {
                mark_removed(tokens, i, i + 2);
                i += 2;
                continue;
            }
        }

        if tokens[i].lower_str(arena) == "like"
            && is_filler_like(tokens, i, arena)
            && !leaves_two_open_words(tokens, i, i, arena)
        {
            let before = prev_active(tokens, i);
            let paused = before.is_some_and(|p| tokens[p].paused_after_cut);
            mark_removed(tokens, i, i + 1);
            // The pause inside "like, like" is no pause before what follows.
            if let Some(p) = before
                && next_active(tokens, i).is_some_and(|n| tokens[n].lower_str(arena) == "like")
            {
                tokens[p].paused_after_cut = paused;
            }
            i += 1;
            continue;
        }

        i += 1;
    }
}

/// Without the words from `first` to `last` the ones around them would not read on.
fn leaves_two_open_words(tokens: &[Token<'_>], first: usize, last: usize, arena: &str) -> bool {
    let (Some(p), Some(n)) = (prev_active(tokens, first), next_active(tokens, last)) else {
        return false;
    };
    if tokens[p].ends_sentence() || tokens[last].ends_sentence() {
        return false;
    }
    let (prev, next) = (tokens[p].lower_str(arena), tokens[n].lower_str(arena));
    // Where a pause was heard a comma can stand between them.
    let paused = tokens[p].pauses() || tokens[last].pauses();
    let after = next_active(tokens, n)
        .filter(|_| !tokens[n].ends_sentence() && !tokens[n].pauses())
        .map_or("", |a| tokens[a].lower_str(arena));
    collide(prev, next) || (!paused && clash(prev, next, after))
}

fn prev_active(tokens: &[Token<'_>], idx: usize) -> Option<usize> {
    (0..idx).rev().find(|&k| !tokens[k].removed)
}

fn next_active(tokens: &[Token<'_>], idx: usize) -> Option<usize> {
    (idx + 1..tokens.len()).find(|&k| !tokens[k].removed)
}

fn is_filler_you_know(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let second = &tokens[i + 1];
    if second.trailing.contains('?') {
        return false;
    }
    let prev = prev_active(tokens, i);
    let next = next_active(tokens, i + 1);

    let prev_comma = prev.is_some_and(|p| tokens[p].pauses());
    let second_comma = second.pauses();
    // "She says she'll come, but, you know. I can't wait.": the rest is left to the reader, and
    // without the end of it two sentences would become one.
    if second.ends_sentence()
        && next.is_some()
        && prev.is_some_and(|p| {
            matches!(
                tokens[p].lower_str(arena),
                "but" | "and" | "so" | "because" | "or"
            )
        })
    {
        return false;
    }
    // "If you know, you know".
    let word = |at: Option<usize>| at.map_or("", |at| tokens[at].lower_str(arena));
    let subject = prev.and_then(|p| prev_active(tokens, p));
    if word(prev) == "know"
        && word(subject) == "you"
        && is_subordinate_opener_word(word(subject.and_then(|s| prev_active(tokens, s))))
    {
        return false;
    }
    if prev_comma && (second_comma || second.ends_sentence() || next.is_none()) {
        let joins = |at: usize| matches!(tokens[at].lower_str(arena), "and" | "but" | "so" | "or");
        let goes_on = !second.ends_sentence() && next.is_some_and(|n| !joins(n));
        return goes_on
            || prev.is_none_or(|p| {
                let opener = (0..=p)
                    .rev()
                    .take_while(|&k| k == p || !(tokens[k].pauses() || tokens[k].ends_sentence()))
                    .filter(|&k| !tokens[k].removed && !joins(k))
                    .filter(|&k| tokens[k].lower_str(arena) != "even")
                    .last();
                !opener.is_some_and(|k| waits_for_a_clause(tokens[k].lower_str(arena)))
            });
    }
    if second_comma && (is_sentence_start(tokens, i) || follows_a_joiner(tokens, i, arena)) {
        return true;
    }

    // After a word that must be followed by its object, "you know" cannot open a clause, so
    // it is a filler even when the recognizer left out the commas.
    if let (Some(p), Some(n)) = (prev, next)
        && !tokens[p].ends_sentence()
        && !second.ends_sentence()
        && YOU_KNOW_NEEDS_OBJECT.contains(&tokens[p].lower_str(arena))
        && !YOU_KNOW_CLAUSE_OPENERS.contains(&tokens[n].lower_str(arena))
    {
        return true;
    }

    if let Some(p) = prev
        && !tokens[p].ends_sentence()
        && YOU_KNOW_PREV_BLOCKERS.contains(&tokens[p].lower_str(arena))
    {
        return false;
    }

    if let Some(n) = next
        && !second.ends_sentence()
        && YOU_KNOW_NEXT_BLOCKERS.contains(&tokens[n].lower_str(arena))
    {
        return false;
    }

    prev_comma && next.is_none()
}

/// Opens a clause that says when the rest is so: "if you've been there, you know".
pub(crate) fn waits_for_a_clause(word: &str) -> bool {
    matches!(
        word,
        "if" | "when" | "whenever" | "once" | "after" | "as" | "until"
    )
}

fn is_filler_i_mean(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let second = &tokens[i + 1];
    if second.trailing.contains('?') {
        return false;
    }
    let prev = prev_active(tokens, i);
    let next = next_active(tokens, i + 1);

    if let Some(p) = prev
        && !tokens[p].ends_sentence()
        && matches!(
            tokens[p].lower_str(arena),
            "do" | "did" | "what" | "that" | "which" | "don't" | "didn't"
        )
    {
        return false;
    }

    if let Some(p) = prev
        && !tokens[p].ends_sentence()
        && !second.ends_sentence()
        && comes_again(tokens, p, i + 1, arena)
    {
        return false;
    }

    if let Some(n) = next
        && !second.ends_comma()
        && !second.ends_sentence()
        && matches!(
            tokens[n].lower_str(arena),
            "to" | "it" | "what" | "well" | "no" | "business" | "harm" | "that"
        )
    {
        return false;
    }

    let prev_comma = prev.is_some_and(|p| tokens[p].pauses());
    if second.pauses() && (prev_comma || follows_a_joiner(tokens, i, arena)) {
        return true;
    }
    if is_sentence_start(tokens, i) {
        if second.pauses() {
            return true;
        }
        if let Some(n) = next
            && CLAUSE_STARTERS.contains(&tokens[n].lower_str(arena))
        {
            return true;
        }
    }
    false
}

/// "I'm cook, I mean, maybe when I cook": the word at `p` is said again in the words after
/// `marker`, so those correct what stands before it and the marker is no filler.
fn comes_again(tokens: &[Token<'_>], p: usize, marker: usize, arena: &str) -> bool {
    let word = tokens[p].lower_str(arena);
    !is_function_stutter_word(word)
        && (marker + 1..tokens.len())
            .filter(|&k| !tokens[k].removed)
            .take(COMES_AGAIN_WITHIN)
            .take_while(|&k| k == marker + 1 || !tokens[k - 1].ends_sentence())
            .any(|k| tokens[k].lower_str(arena) == word)
}

const COMES_AGAIN_WITHIN: usize = 5;

/// "And you know, it works": the filler comes right after the word that joins the clauses.
fn follows_a_joiner(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    prev_active(tokens, i).is_some_and(|p| {
        !tokens[p].ends_sentence()
            && matches!(
                tokens[p].lower_str(arena),
                "and" | "but" | "because" | "well" | "yeah"
            )
    })
}

/// "Kind of" goes between two pauses and before a plain action ("I kind of want to"). Before an
/// adjective or a verb of judgement ("he's kind of slow", "I kind of agree") it is a hedge the
/// speaker means, and so is one before a word these lists do not know.
fn is_filler_sort_or_kind_of(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let second = &tokens[i + 1];
    let Some(n) = next_active(tokens, i + 1) else {
        return false;
    };
    if second.ends_sentence() || tokens[n].has_newline_before() {
        return false;
    }
    let prev = prev_active(tokens, i).filter(|&p| !tokens[p].ends_sentence());
    if prev.is_some_and(|p| {
        !tokens[p].pauses() && KIND_OF_TAXONOMIC_PREV.contains(&tokens[p].lower_str(arena))
    }) {
        return false;
    }
    if second.pauses() {
        return prev.is_some_and(|p| tokens[p].pauses());
    }
    let next = tokens[n].lower_str(arena);
    let prev = prev.map_or("", |p| tokens[p].lower_str(arena));
    if prev == "just" {
        return next != "like";
    }
    is_plain_action(next)
        && (KIND_OF_FILLER_PREV.contains(&prev) || matches!(prev, "to" | "can" | "could" | "gonna"))
}

/// A plain action, which nobody hedges with "kind of".
pub(crate) fn is_plain_action(word: &str) -> bool {
    KIND_OF_ACTIONS.contains(&word)
}

/// `word` is a verb in its plain form. One that is also a noun or an adjective ("push",
/// "open") counts when its object follows ("push the", not "push notifications").
pub(crate) fn opens_with_a_verb(word: &str, after: Option<&str>) -> bool {
    PLAIN_VERBS.contains(&word)
        || ((IMPERATIVE_STARTERS.contains(&word) || AMBIGUOUS_VERBS.contains(&word))
            && after.is_some_and(|word| {
                LIKE_OBJECT_FOLLOWERS.contains(&word)
                    || matches!(
                        word,
                        "all"
                            | "both"
                            | "every"
                            | "everything"
                            | "up"
                            | "out"
                            | "through"
                            | "back"
                            | "rid"
                            | "stuck"
                            | "started"
                            | "into"
                            | "on"
                            | "if"
                            | "whether"
                    )
            }))
}

fn is_pronoun_i(lower: &str) -> bool {
    matches!(lower, "i" | "i'm" | "i'll" | "i'd" | "i've")
}

pub(crate) fn is_function_stutter_word(lower: &str) -> bool {
    FUNCTION_STUTTER_WORDS.binary_search(&lower).is_ok()
}

fn is_single_ascii_letter(word: &str) -> bool {
    word.len() == 1 && word.as_bytes()[0].is_ascii_alphabetic()
}

fn stutter_base_lower<'a>(lower: &'a str, trailing: &str) -> &'a str {
    if trailing.is_empty()
        && let Some(stem) = lower.strip_suffix('-')
        && !stem.is_empty()
        && stem.bytes().all(|b| b.is_ascii_alphabetic() || b == b'\'')
    {
        return stem;
    }
    lower
}

fn is_stutter_trailing_sep(trailing: &str) -> bool {
    trailing.is_empty() || matches!(trailing, "," | "—" | "–")
}

fn is_dash_separator_token(tok: &Token<'_>) -> bool {
    !tok.removed
        && !tok.protected
        && !tok.has_newline_before()
        && tok.leading.is_empty()
        && ((tok.word.is_empty() && matches!(tok.trailing, "—" | "–"))
            || (tok.trailing.is_empty() && matches!(tok.word, "-" | "--" | "—" | "–")))
}

fn is_proper_name_repeat(tokens: &[Token<'_>], i: usize, j: usize, base: &str) -> bool {
    if !tokens[i].starts_uppercase() || !tokens[j].starts_uppercase() {
        return false;
    }
    if is_pronoun_i(base) {
        return false;
    }
    !is_sentence_start(tokens, i) || !is_function_stutter_word(base)
}

fn has_safe_clause_opener_for_comma_content(
    tokens: &[Token<'_>],
    start: usize,
    arena: &str,
) -> bool {
    let mut clause_start = start;
    let mut cur = start;
    while let Some(p) = prev_active(tokens, cur) {
        if tokens[p].ends_sentence() || tokens[p].ends_comma() || tokens[cur].has_newline_before() {
            break;
        }
        clause_start = p;
        cur = p;
    }
    let mut idx = clause_start;
    while idx < start {
        let w = tokens[idx].lower_str(arena);
        if LEADING_DISCOURSE_OPENERS.binary_search(&w).is_ok() {
            let Some(next) = next_active(tokens, idx) else {
                return false;
            };
            idx = next;
            continue;
        }
        return is_safe_comma_content_opener(w);
    }
    false
}

pub(crate) fn is_safe_comma_content_opener(w: &str) -> bool {
    SAFE_COMMA_CONTENT_OPENERS.binary_search(&w).is_ok()
}

pub(crate) fn is_leading_discourse_opener(w: &str) -> bool {
    LEADING_DISCOURSE_OPENERS.binary_search(&w).is_ok()
}

fn has_subordinate_or_relative_opener(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    let mut sent_start = start;
    let mut cur = start;
    while let Some(p) = prev_active(tokens, cur) {
        if tokens[p].ends_sentence() || tokens[cur].has_newline_before() {
            break;
        }
        if is_subordinate_opener_word(tokens[p].lower_str(arena)) {
            return true;
        }
        sent_start = p;
        cur = p;
    }
    if sent_start < start {
        let first = tokens[sent_start].lower_str(arena);
        let second = next_active(tokens, sent_start)
            .filter(|&n| n < start && !tokens[sent_start].ends_sentence())
            .map(|n| tokens[n].lower_str(arena));
        if starts_subordinate_clause(first, second) {
            return true;
        }
    }
    false
}

pub(crate) fn is_subordinate_opener_word(w: &str) -> bool {
    SUBORDINATE_OR_RELATIVE_OPENERS.binary_search(&w).is_ok()
}

pub(crate) fn starts_subordinate_clause(first: &str, second: Option<&str>) -> bool {
    match first {
        "to" | "had" | "should" | "were" | "those" | "these" | "each" => true,
        "in" => second == Some("case"),
        "the" => second.is_some_and(|s| {
            matches!(
                s,
                "more"
                    | "less"
                    | "only"
                    | "first"
                    | "last"
                    | "next"
                    | "one"
                    | "thing"
                    | "person"
                    | "people"
                    | "way"
                    | "moment"
                    | "minute"
                    | "second"
                    | "day"
                    | "time"
            ) || (s.len() >= 5 && s.ends_with("er"))
        }),
        _ => first.len() >= 5 && first.ends_with("ing"),
    }
}

fn has_safe_verb_slot_prev(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    if tokens[start].has_newline_before() {
        return false;
    }
    let Some(p) = prev_active(tokens, start) else {
        return false;
    };
    if tokens[p].ends_sentence() || tokens[p].ends_comma() {
        return false;
    }
    let pw = tokens[p].lower_str(arena);
    if VERB_SLOT_PREV.binary_search(&pw).is_ok() {
        return true;
    }
    // Adverbs like "probably", "quickly", "actually" before a verb ("we can probably clean, clean"),
    // provided the token before the adverb is not a determiner/possessive opening a noun phrase
    // ("a really clean, clean...").
    if pw.len() > 4 && pw.ends_with("ly") {
        let preceded_by_np_opener = prev_active(tokens, p).is_some_and(|pp| {
            !tokens[pp].ends_sentence()
                && !tokens[p].has_newline_before()
                && NP_OPENERS
                    .binary_search(&tokens[pp].lower_str(arena))
                    .is_ok()
        });
        return !preceded_by_np_opener;
    }
    false
}

fn has_double_is_opener(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    let mut cur = start;
    for _ in 0..5 {
        let Some(p) = prev_active(tokens, cur) else {
            break;
        };
        if tokens[p].ends_sentence() || tokens[cur].has_newline_before() {
            break;
        }
        if DOUBLE_IS_OPENERS
            .binary_search(&tokens[p].lower_str(arena))
            .is_ok()
        {
            return true;
        }
        cur = p;
    }
    false
}

fn has_repeat_mention_introducer(tokens: &[Token<'_>], start: usize, arena: &str) -> bool {
    if tokens[start].has_newline_before() {
        return false;
    }
    let Some(p) = prev_active(tokens, start) else {
        return false;
    };
    if tokens[p].ends_sentence() {
        return false;
    }
    let pw = tokens[p].lower_str(arena);
    if MENTION_NOUNS.contains(&pw) || MENTION_VERBS.contains(&pw) {
        return true;
    }
    if matches!(pw, "is" | "was" | "goes")
        && let Some(pp) = prev_active(tokens, p)
        && !tokens[pp].ends_sentence()
        && REPEAT_LABEL_NOUNS.contains(&tokens[pp].lower_str(arena))
    {
        return true;
    }
    false
}

fn remove_false_starts(tokens: &mut [Token<'_>], arena: &str) {
    let len = tokens.len();
    let mut i = 0;

    while i < len {
        if tokens[i].removed || tokens[i].protected {
            i += 1;
            continue;
        }

        let Some(root) = subject_root(tokens[i].lower_str(arena)) else {
            i += 1;
            continue;
        };

        let mut deleted = false;
        for span in [3usize, 2, 1] {
            let j = i + span;
            if j >= len {
                continue;
            }
            if tokens[i..=j].iter().any(|t| t.removed || t.protected) {
                continue;
            }
            if tokens[i..j].iter().any(|t| t.ends_sentence())
                || tokens[i + 1..=j].iter().any(|t| t.has_newline_before())
            {
                continue;
            }
            if subject_root(tokens[j].lower_str(arena)) != Some(root) {
                continue;
            }

            let hesitated = tokens[j - 1].had_hesitation_after;
            let had_break = hesitated
                || tokens[j - 1].ends_comma()
                || tokens[j - 1].trailing.contains('—')
                || tokens[j - 1].trailing.contains('-');
            let second = tokens[i + 1].lower_str(arena);
            let retry = tokens.get(j + 1).map_or("", |t| t.lower_str(arena));

            let aborted_shape = match span {
                1 => is_subject_contraction(tokens[i].lower_str(arena)) && had_break,
                // "It is, it just needs a push" answers, so a comma alone is no sign.
                2 => {
                    DANGLING_AUX.contains(&second)
                        && !tokens[i].pauses()
                        && (hesitated || !had_break)
                        // "You do you."
                        && !retry.is_empty()
                        && !tokens[j].ends_sentence()
                }
                3 => {
                    matches!(
                        second,
                        "want" | "need" | "have" | "had" | "used" | "going" | "try" | "trying"
                    ) && tokens[i + 2].lower_str(arena) == "to"
                        && RETRIES.contains(&retry)
                        // "We have to, we need the money" holds two clauses.
                        && (hesitated
                            || matches!(retry, "gotta" | "wanna")
                            || tokens.get(j + 2).is_some_and(|t| t.lower_str(arena) == "to"))
                }
                _ => false,
            };
            // "If you do, you don't need it" and "can I, do I": two clauses, not one said again.
            let aborted_shape = aborted_shape
                && !is_negated(retry)
                && !has_subordinate_or_relative_opener(tokens, i, arena)
                && !prev_active(tokens, i).is_some_and(|p| {
                    let word = tokens[p].lower_str(arena);
                    // "The things we have, um, we keep": the noun before owns the clause.
                    let owned = !tokens[p].pauses()
                        && !is_function_stutter_word(word)
                        && !is_leading_discourse_opener(word)
                        && !word.ends_with("ly")
                        && !matches!(word, "maybe" | "think" | "guess" | "mean" | "like");
                    !tokens[p].ends_sentence() && (is_auxiliary(word) || owned)
                });

            if aborted_shape {
                let was_cap = tokens[i].starts_uppercase();
                let had_nl = tokens[i].has_newline_before();
                let saved_gap = tokens[i].gap_before;
                for tok in &mut tokens[i..j] {
                    tok.removed = true;
                }
                if was_cap {
                    tokens[j].transfer_cap = true;
                }
                if had_nl && !tokens[j].has_newline_before() {
                    tokens[j].gap_before = saved_gap;
                }
                i = j;
                deleted = true;
                break;
            }
        }

        if !deleted {
            i += 1;
        }
    }
}

fn is_negated(word: &str) -> bool {
    word.ends_with("n't") || matches!(word, "not" | "never" | "cannot" | "no")
}

fn subject_root(lower: &str) -> Option<&'static str> {
    match lower {
        "i" | "i'm" | "i'll" | "i'd" | "i've" => Some("i"),
        "we" | "we're" | "we'll" | "we'd" | "we've" => Some("we"),
        "you" | "you're" | "you'll" | "you'd" | "you've" => Some("you"),
        "he" | "he's" | "he'll" | "he'd" => Some("he"),
        "she" | "she's" | "she'll" | "she'd" => Some("she"),
        "they" | "they're" | "they'll" | "they'd" | "they've" => Some("they"),
        "it" | "it's" | "it'll" | "it'd" => Some("it"),
        _ => None,
    }
}

fn is_subject_contraction(lower: &str) -> bool {
    matches!(
        lower,
        "i'm"
            | "i'll"
            | "i'd"
            | "i've"
            | "we're"
            | "we'll"
            | "we'd"
            | "we've"
            | "you're"
            | "you'll"
            | "you'd"
            | "you've"
            | "he's"
            | "he'll"
            | "he'd"
            | "she's"
            | "she'll"
            | "she'd"
            | "they're"
            | "they'll"
            | "they'd"
            | "they've"
            | "it's"
            | "it'll"
            | "it'd"
    )
}

fn render_tokens(tokens: &[Token<'_>]) -> String {
    if tokens.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(tokens.len() * 6);
    for (idx, tok) in tokens.iter().enumerate() {
        if idx > 0 {
            if tok.has_newline_before() {
                let newlines = tok
                    .gap_before
                    .bytes()
                    .filter(|&b| b == b'\n')
                    .count()
                    .min(2);
                for _ in 0..newlines {
                    out.push('\n');
                }
            } else {
                out.push(' ');
            }
        }

        out.push_str(tok.leading);
        if tok.transfer_cap && !has_internal_uppercase(tok.word) {
            push_capitalized(tok.word, &mut out);
        } else if tok.lower_first && !has_internal_uppercase(tok.word) {
            out.extend(tok.word.chars().flat_map(char::to_lowercase));
        } else {
            out.push_str(tok.word);
        }
        out.push_str(tok.trailing);
        if let Some(term) = tok.extra_terminal {
            out.push(term);
        }
    }

    out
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

const YOU_KNOW_PREV_BLOCKERS: &[&str] = &[
    "all", "as", "bet", "can", "could", "did", "didn't", "do", "don't", "hope", "how", "if", "let",
    "make", "should", "since", "that", "think", "what", "whether", "who", "will", "would",
];

const YOU_KNOW_NEEDS_OBJECT: &[&str] = &[
    "a", "an", "at", "for", "get", "gets", "got", "in", "my", "need", "needed", "needs", "of",
    "on", "our", "the", "their", "to", "use", "used", "uses", "want", "wanted", "wants", "with",
    "your",
];

const YOU_KNOW_CLAUSE_OPENERS: &[&str] = &[
    "how", "if", "what", "when", "where", "whether", "who", "why",
];

const YOU_KNOW_NEXT_BLOCKERS: &[&str] = &[
    "a",
    "about",
    "an",
    "anyone",
    "anything",
    "everyone",
    "her",
    "him",
    "his",
    "how",
    "if",
    "it",
    "me",
    "my",
    "nothing",
    "of",
    "our",
    "someone",
    "something",
    "that",
    "the",
    "their",
    "them",
    "these",
    "this",
    "those",
    "us",
    "what",
    "when",
    "where",
    "whether",
    "who",
    "why",
    "your",
];

const CLAUSE_STARTERS: &[&str] = &[
    "he",
    "he's",
    "honestly",
    "i",
    "i'd",
    "i'll",
    "i'm",
    "i've",
    "if",
    "it",
    "it's",
    "like",
    "maybe",
    "no",
    "obviously",
    "personally",
    "probably",
    "she",
    "she's",
    "that",
    "that's",
    "there",
    "there's",
    "they",
    "they're",
    "this",
    "we",
    "we'd",
    "we'll",
    "we're",
    "we've",
    "well",
    "when",
    "yeah",
    "yes",
    "you",
    "you're",
];

const IMPERATIVE_STARTERS: &[&str] = &[
    "add", "build", "check", "close", "create", "delete", "deploy", "edit", "fix", "go", "keep",
    "list", "make", "merge", "move", "open", "pull", "push", "refactor", "remove", "review", "run",
    "send", "ship", "show", "start", "stop", "test", "update", "use", "write",
];

const KIND_OF_TAXONOMIC_PREV: &[&str] = &[
    "a",
    "an",
    "another",
    "any",
    "bad",
    "best",
    "certain",
    "different",
    "each",
    "every",
    "good",
    "new",
    "no",
    "one",
    "other",
    "particular",
    "right",
    "same",
    "some",
    "specific",
    "that",
    "the",
    "these",
    "this",
    "those",
    "two",
    "what",
    "which",
    "worst",
    "wrong",
];

const KIND_OF_FILLER_PREV: &[&str] = &[
    "actually", "also", "are", "he", "he's", "i", "i'm", "is", "it", "it's", "just", "really",
    "she", "she's", "still", "that's", "they", "they're", "was", "we", "we're", "were", "you",
    "you're",
];

/// Actions a speaker does not mean to soften with "kind of".
const KIND_OF_ACTIONS: &[&str] = &[
    "did",
    "do",
    "get",
    "go",
    "going",
    "gonna",
    "got",
    "had",
    "have",
    "hoping",
    "just",
    "made",
    "make",
    "move",
    "moved",
    "need",
    "needed",
    "realized",
    "said",
    "saying",
    "start",
    "started",
    "stop",
    "thinking",
    "took",
    "trying",
    "wanna",
    "want",
    "wanted",
    "went",
    "wondering",
];

const INTENSIFIERS: &[&str] = &[
    "actually",
    "basically",
    "completely",
    "extremely",
    "literally",
    "pretty",
    "really",
    "so",
    "super",
    "too",
    "totally",
    "very",
    "way",
];

const LIKE_OBJECT_FOLLOWERS: &[&str] = &[
    "a", "an", "her", "him", "his", "it", "me", "my", "our", "that", "the", "their", "them",
    "these", "this", "those", "to", "us", "your",
];

/// A verb of saying or doing right after "like" and its subject: "like I said".
const REPORTED_AFTER_LIKE: &[&str] = &[
    "agreed",
    "asked",
    "described",
    "did",
    "discussed",
    "do",
    "does",
    "had",
    "mentioned",
    "planned",
    "said",
    "say",
    "says",
    "showed",
    "suggested",
    "told",
    "wrote",
];

const LIKE_AFTER_AS: &[&str] = &[
    "a", "an", "her", "his", "how", "my", "one", "our", "some", "the", "their", "this", "what",
    "when", "where", "who", "why", "your",
];

const MODALS: &[&str] = &[
    "can",
    "can't",
    "could",
    "couldn't",
    "didn't",
    "doesn't",
    "don't",
    "might",
    "must",
    "should",
    "shouldn't",
    "will",
    "won't",
    "would",
    "wouldn't",
];

const SUBJECTS: &[&str] = &[
    "he", "he's", "i", "i'd", "i'll", "i'm", "i've", "it", "it's", "she", "she's", "there's",
    "they", "they're", "we", "we'd", "we'll", "we're", "we've", "you", "you'd", "you'll", "you're",
    "you've",
];

/// Verbs in their plain form that are not also a noun or an adjective a sentence could "like".
const PLAIN_VERBS: &[&str] = &[
    "be",
    "become",
    "bring",
    "figure",
    "find",
    "give",
    "have",
    "keep",
    "know",
    "let",
    "make",
    "see",
    "take",
    "tell",
    "think",
    "try",
    "understand",
    "want",
];

const AMBIGUOUS_VERBS: &[&str] = &[
    "call", "change", "clean", "copy", "do", "drop", "get", "hide", "leave", "load", "look", "put",
    "read", "rename", "rewrite", "save", "set", "split", "switch", "turn", "wrap",
];

/// How the fillers an edit may cut begin: "basically", "you know", "kind of".
const FILLER_STARTS: &[&str] = &[
    "actually",
    "basically",
    "honestly",
    "kind",
    "like",
    "literally",
    "maybe",
    "okay",
    "please",
    "probably",
    "sort",
    "yeah",
    "you",
];

/// Verbs whose object is a named word once the dictation talks about words: "it catches uh".
const CATCHING_VERBS: &[&str] = &[
    "catches", "cuts", "drops", "ignore", "ignores", "keeps", "miss", "misses", "removes",
];

/// Words that leave a sentence open for the word it names: "the same idea as um".
const LEADS_TO_A_WORD: &[&str] = &[
    "about",
    "and",
    "as",
    "for",
    "including",
    "is",
    "like",
    "or",
    "than",
    "to",
    "with",
];

const KEEP_DOUBLES: &[&str] = &[
    "again", "bad", "big", "blah", "bye", "dash", "deep", "done", "dot", "down", "etc", "far",
    "fast", "go", "gone", "good", "great", "ha", "had", "hard", "hello", "help", "hey", "high",
    "hot", "huge", "knock", "la", "long", "love", "many", "more", "much", "never", "nice", "no",
    "now", "oh", "ok", "okay", "old", "please", "ready", "really", "right", "slow", "small", "so",
    "sorry", "stop", "sure", "that", "tiny", "too", "up", "very", "wait", "way", "well", "yeah",
    "yes",
];

const THAT_STUTTER_FOLLOWERS: &[&str] = &[
    "a", "an", "he", "her", "his", "i", "it", "my", "our", "she", "the", "their", "there", "they",
    "we", "you", "your",
];

const SO_OPENER_FOLLOWERS: &[&str] = &[
    "a", "an", "he", "her", "his", "i", "i'd", "i'll", "i'm", "i've", "if", "it", "it's", "let's",
    "my", "our", "she", "that", "the", "their", "there", "these", "they", "this", "those", "we",
    "we'll", "we're", "we've", "when", "you", "your",
];

const LEADING_DISCOURSE_OPENERS: &[&str] = &[
    "actually",
    "alright",
    "and",
    "anyway",
    "basically",
    "but",
    "hey",
    "hi",
    "honestly",
    "listen",
    "look",
    "no",
    "ok",
    "okay",
    "or",
    "right",
    "so",
    "sure",
    "well",
    "yeah",
    "yes",
];

const SAFE_COMMA_CONTENT_OPENERS: &[&str] = &[
    "can",
    "can't",
    "could",
    "couldn't",
    "did",
    "didn't",
    "do",
    "does",
    "doesn't",
    "don't",
    "he",
    "he'd",
    "he'll",
    "he's",
    "here",
    "here's",
    "i",
    "i'd",
    "i'll",
    "i'm",
    "i've",
    "it",
    "it'd",
    "it'll",
    "it's",
    "just",
    "let's",
    "maybe",
    "perhaps",
    "please",
    "probably",
    "she",
    "she'd",
    "she'll",
    "she's",
    "shouldn't",
    "there",
    "there's",
    "they",
    "they'd",
    "they'll",
    "they're",
    "they've",
    "we",
    "we'd",
    "we'll",
    "we're",
    "we've",
    "will",
    "won't",
    "would",
    "wouldn't",
    "you",
    "you'd",
    "you'll",
    "you're",
    "you've",
];

const SUBORDINATE_OR_RELATIVE_OPENERS: &[&str] = &[
    "after",
    "all",
    "although",
    "any",
    "anybody",
    "anyone",
    "anything",
    "anywhere",
    "as",
    "assuming",
    "because",
    "before",
    "considering",
    "even",
    "every",
    "everybody",
    "everyone",
    "everything",
    "everywhere",
    "given",
    "how",
    "however",
    "if",
    "lest",
    "no",
    "nobody",
    "nothing",
    "nowhere",
    "once",
    "provided",
    "providing",
    "since",
    "somebody",
    "someone",
    "something",
    "somewhere",
    "supposing",
    "than",
    "that",
    "though",
    "till",
    "unless",
    "until",
    "what",
    "whatever",
    "when",
    "whenever",
    "where",
    "whereas",
    "wherever",
    "whether",
    "which",
    "whichever",
    "while",
    "whilst",
    "who",
    "whoever",
    "whom",
    "whomever",
    "whose",
    "why",
];

const NP_OPENERS: &[&str] = &[
    "a", "an", "another", "any", "each", "every", "few", "her", "his", "its", "many", "more",
    "most", "my", "no", "one", "other", "our", "several", "some", "such", "that", "the", "their",
    "these", "this", "those", "three", "two", "your",
];

const VERB_SLOT_PREV: &[&str] = &[
    "also",
    "always",
    "am",
    "are",
    "aren't",
    "be",
    "been",
    "being",
    "can",
    "can't",
    "could",
    "couldn't",
    "did",
    "didn't",
    "do",
    "does",
    "doesn't",
    "don't",
    "even",
    "gonna",
    "had",
    "has",
    "hasn't",
    "have",
    "haven't",
    "he",
    "he'd",
    "he'll",
    "he's",
    "i",
    "i'd",
    "i'll",
    "i'm",
    "i've",
    "is",
    "isn't",
    "it",
    "it'd",
    "it'll",
    "it's",
    "just",
    "let's",
    "may",
    "might",
    "must",
    "not",
    "often",
    "please",
    "shall",
    "she",
    "she'd",
    "she'll",
    "she's",
    "should",
    "shouldn't",
    "still",
    "that's",
    "they",
    "they'd",
    "they'll",
    "they're",
    "they've",
    "to",
    "wanna",
    "was",
    "wasn't",
    "we",
    "we'd",
    "we'll",
    "we're",
    "we've",
    "were",
    "weren't",
    "will",
    "won't",
    "would",
    "wouldn't",
    "you",
    "you'd",
    "you'll",
    "you're",
    "you've",
];

const INCOMPLETE_PHRASE_TAILS: &[&str] = &[
    "a", "about", "am", "an", "are", "at", "be", "been", "by", "can", "could", "did", "do", "does",
    "for", "from", "gonna", "had", "has", "have", "her", "his", "in", "into", "is", "its", "may",
    "might", "must", "my", "of", "on", "our", "shall", "should", "that", "the", "their", "these",
    "this", "those", "to", "wanna", "was", "were", "will", "with", "would", "your",
];

pub(crate) const NUMBER_WORDS: &[&str] = &[
    "billion",
    "eight",
    "eighteen",
    "eighty",
    "eleven",
    "fifteen",
    "fifty",
    "five",
    "forty",
    "four",
    "fourteen",
    "hundred",
    "million",
    "nine",
    "nineteen",
    "ninety",
    "one",
    "seven",
    "seventeen",
    "seventy",
    "six",
    "sixteen",
    "sixty",
    "ten",
    "thirteen",
    "thirty",
    "thousand",
    "three",
    "twelve",
    "twenty",
    "two",
    "zero",
];

const DOUBLE_IS_OPENERS: &[&str] = &[
    "all",
    "answer",
    "catch",
    "difference",
    "fact",
    "goal",
    "hope",
    "idea",
    "issue",
    "key",
    "part",
    "plan",
    "point",
    "problem",
    "question",
    "reality",
    "reason",
    "result",
    "rule",
    "thing",
    "trick",
    "trouble",
    "truth",
    "what",
    "whatever",
];

const REPEAT_LABEL_NOUNS: &[&str] = &[
    "answer", "code", "lyrics", "name", "password", "phrase", "song", "text", "title", "word",
];

const FUNCTION_STUTTER_WORDS: &[&str] = &[
    "a",
    "about",
    "after",
    "all",
    "also",
    "although",
    "am",
    "an",
    "and",
    "any",
    "are",
    "aren't",
    "as",
    "at",
    "be",
    "because",
    "been",
    "before",
    "being",
    "between",
    "both",
    "but",
    "by",
    "can",
    "can't",
    "could",
    "couldn't",
    "did",
    "didn't",
    "do",
    "does",
    "doesn't",
    "don't",
    "during",
    "each",
    "every",
    "for",
    "from",
    "gonna",
    "has",
    "hasn't",
    "have",
    "haven't",
    "he",
    "he'd",
    "he'll",
    "he's",
    "her",
    "here",
    "here's",
    "him",
    "his",
    "how",
    "how's",
    "i",
    "i'd",
    "i'll",
    "i'm",
    "i've",
    "if",
    "in",
    "into",
    "is",
    "isn't",
    "it",
    "it'd",
    "it'll",
    "it's",
    "its",
    "just",
    "let's",
    "may",
    "me",
    "might",
    "must",
    "my",
    "nor",
    "not",
    "of",
    "on",
    "once",
    "onto",
    "or",
    "other",
    "our",
    "over",
    "per",
    "shall",
    "she",
    "she'd",
    "she'll",
    "she's",
    "should",
    "shouldn't",
    "since",
    "some",
    "still",
    "such",
    "than",
    "that's",
    "the",
    "their",
    "them",
    "then",
    "there",
    "there's",
    "these",
    "they",
    "they'd",
    "they'll",
    "they're",
    "they've",
    "this",
    "those",
    "though",
    "through",
    "to",
    "toward",
    "towards",
    "under",
    "unless",
    "until",
    "us",
    "via",
    "wanna",
    "was",
    "wasn't",
    "we",
    "we'd",
    "we'll",
    "we're",
    "we've",
    "were",
    "weren't",
    "what",
    "what's",
    "when",
    "when's",
    "where",
    "where's",
    "whereas",
    "whether",
    "which",
    "while",
    "who",
    "who's",
    "whom",
    "whose",
    "why",
    "why's",
    "will",
    "with",
    "within",
    "without",
    "won't",
    "would",
    "wouldn't",
    "you",
    "you'd",
    "you'll",
    "you're",
    "you've",
    "your",
];

/// Verbs that say "I want to" another way: "I want to, I need to".
const RETRIES: &[&str] = &[
    "am", "gotta", "had", "have", "need", "should", "wanna", "want", "wanted", "will", "would",
];

const DANGLING_AUX: &[&str] = &[
    "am", "are", "can", "could", "did", "do", "does", "gonna", "had", "has", "have", "is", "may",
    "might", "must", "should", "to", "wanna", "was", "were", "will", "would",
];

const MENTION_NOUNS: &[&str] = &[
    "example",
    "filler",
    "fillers",
    "hesitation",
    "hesitations",
    "letter",
    "letters",
    "phrase",
    "sound",
    "sounds",
    "string",
    "term",
    "text",
    "token",
    "word",
    "words",
];

const MENTION_VERBS: &[&str] = &[
    "call",
    "called",
    "catch",
    "delete",
    "deleted",
    "deletes",
    "detect",
    "emit",
    "filter",
    "hear",
    "heard",
    "hearing",
    "insert",
    "keep",
    "keeps",
    "kept",
    "match",
    "mumble",
    "named",
    "output",
    "print",
    "pronounce",
    "pronounced",
    "remove",
    "removed",
    "removes",
    "removing",
    "said",
    "say",
    "saying",
    "says",
    "shout",
    "spell",
    "spelled",
    "spelling",
    "spells",
    "spelt",
    "strip",
    "stripped",
    "strips",
    "type",
    "typed",
    "types",
    "typing",
    "use",
    "used",
    "uses",
    "using",
    "whisper",
    "write",
    "writes",
    "writing",
    "wrote",
];

const MENTION_OUT_VERBS: &[&str] = &[
    "call", "cross", "cut", "filter", "leave", "print", "shout", "spell", "strip", "take", "type",
    "write",
];

const MENTION_FOR_VERBS: &[&str] = &["check", "listen", "look", "match", "search"];

const MENTION_COMMA_VERBS: &[&str] = &[
    "said", "say", "saying", "says", "spell", "type", "typed", "write", "wrote",
];

const WANTS_A_WORD: &[&str] = &[
    "keep", "kept", "leave", "need", "needed", "needs", "want", "wanted", "wants",
];

const REPORTED_CLAUSE_OPENERS: &[&str] = &[
    "he", "i", "it", "she", "that", "the", "there", "they", "this", "we", "you",
];

const MENTION_AFTER_COMMA_CONTINUATIONS: &[&str] = &[
    "after", "again", "and", "at", "before", "during", "for", "if", "in", "instead", "into", "not",
    "on", "or", "so", "to", "twice", "until", "when", "while",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_search_tables_are_strictly_sorted() {
        for table in [
            KEEP_DOUBLES,
            THAT_STUTTER_FOLLOWERS,
            SO_OPENER_FOLLOWERS,
            LEADING_DISCOURSE_OPENERS,
            SAFE_COMMA_CONTENT_OPENERS,
            SUBORDINATE_OR_RELATIVE_OPENERS,
            NP_OPENERS,
            VERB_SLOT_PREV,
            INCOMPLETE_PHRASE_TAILS,
            NUMBER_WORDS,
            DOUBLE_IS_OPENERS,
            FUNCTION_STUTTER_WORDS,
        ] {
            assert!(
                table.windows(2).all(|pair| pair[0] < pair[1]),
                "unsorted table: {table:?}"
            );
        }
    }

    #[test]
    fn let_me_repeat_collapses_like_main() {
        assert_eq!(remove_fillers("Let me let me").unwrap(), "Let me");
        assert_eq!(
            remove_fillers("Let me let me check the logs.").unwrap(),
            "Let me check the logs."
        );
    }
}
