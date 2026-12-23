use inflect_core::Result;
use std::ops::Range;

pub fn remove_fillers(text: &str) -> Result<String> {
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

    remove_hesitations(&mut tokens, &lower_arena);
    compact(&mut tokens);

    remove_filler_phrases_and_like(&mut tokens, &lower_arena);
    compact(&mut tokens);

    remove_stutters_and_repeats(&mut tokens, &lower_arena);
    compact(&mut tokens);

    remove_false_starts(&mut tokens, &lower_arena);
    compact(&mut tokens);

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
    transfer_cap: bool,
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
            transfer_cap: false,
        });
    }

    (tokens, lower_arena)
}

fn mark_removed<'a>(tokens: &mut [Token<'a>], start: usize, end: usize) {
    let was_cap = tokens[start].starts_uppercase();
    let starts_boundary = is_sentence_start(tokens, start);
    let had_newline = tokens[start].has_newline_before();
    let saved_gap = tokens[start].gap_before;
    let end_comma = tokens[end - 1].ends_comma();
    let end_terminal = tokens[end - 1].terminal_punct();

    let prev_idx = (0..start).rev().find(|&k| !tokens[k].removed);
    let next_idx = (end..tokens.len()).find(|&k| !tokens[k].removed);

    for tok in &mut tokens[start..end] {
        tok.removed = true;
    }

    if let Some(p) = prev_idx {
        tokens[p].had_hesitation_after = true;
        if tokens[p].ends_comma() && (end_comma || end_terminal.is_some() || next_idx.is_none()) {
            tokens[p].strip_trailing_comma();
        }
        if let Some(term) = end_terminal
            && !tokens[p].ends_sentence()
            && next_idx
                .is_none_or(|n| tokens[n].starts_uppercase() || tokens[n].has_newline_before())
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

/// `word` names a word or says one ("the word", "say"), so the one after it is what it names.
pub(crate) fn is_mention_word(word: &str) -> bool {
    MENTION_NOUNS.contains(&word) || MENTION_VERBS.contains(&word)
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
    if is_mentioned_hesitation(tokens, idx, arena) {
        return false;
    }
    match w {
        "er" | "err" => {
            if tok.word == "ER" {
                return false;
            }
            let prev = prev_active(tokens, idx).map(|k| tokens[k].lower_str(arena));
            !matches!(prev, Some("the" | "an" | "to" | "in" | "at"))
        }
        "mm" | "mmm" => {
            let prev_is_num = prev_active(tokens, idx).is_some_and(|k| tokens[k].is_numeric());
            !prev_is_num
        }
        _ => true,
    }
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
            if should_remove_pair {
                mark_removed(tokens, i, i + 2);
                i += 2;
                continue;
            }
        }

        if tokens[i].lower_str(arena) == "like" && is_filler_like(tokens, i, arena) {
            mark_removed(tokens, i, i + 1);
            i += 1;
            continue;
        }

        i += 1;
    }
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

    let prev_comma = prev.is_some_and(|p| tokens[p].ends_comma());
    let second_comma = second.ends_comma();
    if prev_comma && (second_comma || second.ends_sentence() || next.is_none()) {
        return true;
    }
    if is_sentence_start(tokens, i) && second_comma {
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

    let prev_comma = prev.is_some_and(|p| tokens[p].ends_comma());
    if prev_comma && second.ends_comma() {
        return true;
    }
    if is_sentence_start(tokens, i) {
        if second.ends_comma() {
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

fn is_filler_sort_or_kind_of(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let second = &tokens[i + 1];
    let prev = prev_active(tokens, i);
    let next = next_active(tokens, i + 1);

    let Some(n) = next else {
        return false;
    };
    if second.ends_sentence() || tokens[n].has_newline_before() {
        return false;
    }

    if let Some(p) = prev
        && !tokens[p].ends_sentence()
        && !tokens[p].ends_comma()
        && KIND_OF_TAXONOMIC_PREV.contains(&tokens[p].lower_str(arena))
    {
        return false;
    }

    let prev_comma = prev.is_some_and(|p| tokens[p].ends_comma());
    if prev_comma && second.ends_comma() {
        return true;
    }
    if tokens[n].lower_str(arena) == "like" {
        return true;
    }

    if let Some(p) = prev
        && !tokens[p].ends_sentence()
        && KIND_OF_FILLER_PREV.contains(&tokens[p].lower_str(arena))
    {
        return true;
    }
    false
}

fn is_filler_like(tokens: &[Token<'_>], i: usize, arena: &str) -> bool {
    let tok = &tokens[i];
    let prev = prev_active(tokens, i);
    let next = next_active(tokens, i);

    let Some(n) = next else {
        return false;
    };
    if tok.ends_sentence() || tokens[n].has_newline_before() || is_mentioned_like(tokens, i, arena)
    {
        return false;
    }

    let prev_comma = prev.is_some_and(|p| tokens[p].ends_comma());
    if prev_comma && tok.ends_comma() {
        return true;
    }

    if is_sentence_start(tokens, i) && tok.ends_comma() {
        return true;
    }

    let Some(p) = prev.filter(|&p| !tokens[p].ends_sentence()) else {
        return false;
    };
    let p_word = tokens[p].lower_str(arena);
    let n_word = tokens[n].lower_str(arena);
    let after_next = next_active(tokens, n)
        .filter(|&a| {
            !tokens[n].ends_sentence() && !tokens[n].ends_comma() && !tokens[a].has_newline_before()
        })
        .map(|a| tokens[a].lower_str(arena));

    // "So like I said" and "and like we did last time" compare: "like" means "as".
    let as_someone_did = after_next.is_some_and(|word| REPORTED_AFTER_LIKE.contains(&word));
    if matches!(p_word, "so" | "well" | "and" | "but" | "or")
        && (CLAUSE_STARTERS.contains(&n_word) || IMPERATIVE_STARTERS.contains(&n_word))
    {
        // "But like this page, it scrolls" compares; "but like this is broken" does not.
        let points = matches!(n_word, "this" | "that") && !after_next.is_some_and(is_finite_verb);
        return !as_someone_did && !points;
    }

    // "We just like really simple tools" holds the verb.
    let just_like_it = p_word == "just"
        && prev_active(tokens, p).is_some_and(|s| SUBJECTS.contains(&tokens[s].lower_str(arena)));
    if INTENSIFIERS.contains(&n_word)
        && LIKE_BEFORE_DEGREE.contains(&p_word)
        && !just_like_it
        && !(n_word == "so" && matches!(after_next, Some("many" | "much" | "what")))
        && !(n_word == "way" && matches!(after_next, Some("back" | "the" | "they" | "we" | "you")))
    {
        return true;
    }

    // "Can like posts", "will like seeing it" and "can like photo albums" hold the verb: a verb
    // of its own must follow. Nobody "must like" a thing, so there only a plural speaks for it.
    match p_word {
        "can" | "will" => {
            is_like_no_grammar_allows(tokens, p, n, after_next, arena)
                || (!n_word.ends_with("ing")
                    && !LIKE_OBJECT_FOLLOWERS.contains(&n_word)
                    && after_next.is_some_and(|word| LIKE_OBJECT_FOLLOWERS.contains(&word)))
        }
        "should" | "must" => {
            !LIKE_OBJECT_FOLLOWERS.contains(&n_word)
                && !n_word.ends_with("ing")
                && (!n_word.ends_with('s') || n_word.ends_with("ss"))
        }
        _ => is_like_no_grammar_allows(tokens, p, n, after_next, arena),
    }
}

/// "Like" between two words that neither the verb, a comparison nor an example can join:
/// "gonna like have", "as like the", "that's like could be", "takes like forever". Each shape names
/// the word before and the word after, so a "like" it does not know stays.
fn is_like_no_grammar_allows(
    tokens: &[Token<'_>],
    p: usize,
    n: usize,
    after_next: Option<&str>,
    arena: &str,
) -> bool {
    let prev = tokens[p].lower_str(arena);
    let next = tokens[n].lower_str(arena);
    if tokens[n].starts_uppercase() && !is_pronoun_i(next) {
        return false;
    }
    let before_prev = prev_active(tokens, p)
        .filter(|&b| !tokens[b].ends_sentence() && !tokens[b].ends_comma())
        .map(|b| tokens[b].lower_str(arena));
    let opens_a_clause = matches!(
        before_prev,
        None | Some("and" | "but" | "so" | "because" | "then")
    );
    let after_a_subject = after_next.is_some_and(|word| SUBJECTS.contains(&word));
    match prev {
        "gonna" | "wanna" | "gotta" | "to" | "just" | "could" | "might" | "may" | "can"
        | "will" => {
            // "Gonna like basically have it run": the verb may follow a word of manner.
            if INTENSIFIERS.contains(&next) || matches!(next, "just" | "maybe" | "honestly") {
                next_active(tokens, n).is_some_and(|verb| {
                    let object = next_active(tokens, verb).map(|o| tokens[o].lower_str(arena));
                    after_next.is_some() && opens_with_a_verb(tokens[verb].lower_str(arena), object)
                })
            } else {
                opens_with_a_verb(next, after_next)
            }
        }
        "as" => LIKE_AFTER_AS.contains(&next),
        "that's" | "it's" | "that" | "which" if MODALS.contains(&next) => !after_a_subject,
        "it" | "he" | "she" | "they" | "we" | "i" | "you" | "this"
            if opens_a_clause && MODALS.contains(&next) =>
        {
            !after_a_subject
        }
        "it" | "he" | "she" | "this" => {
            opens_a_clause
                && matches!(
                    next,
                    "just" | "never" | "always" | "keeps" | "gets" | "takes" | "says" | "goes"
                )
        }
        "takes" | "take" | "took" | "taking" => matches!(next, "forever" | "ages"),
        "there's" => matches!(next, "a" | "an" | "some" | "no"),
        "there" => {
            matches!(before_prev, Some("is" | "was" | "are" | "were"))
                && matches!(next, "a" | "an" | "some" | "any")
        }
        "with" | "of" | "has" | "have" | "had" | "need" | "needs" | "got" | "getting" => {
            matches!(next, "a" | "an")
        }
        "because" | "then" | "if" | "when" | "until" | "since" => {
            SUBJECTS.contains(&next)
                && !after_next.is_some_and(|word| {
                    REPORTED_AFTER_LIKE.contains(&word) || matches!(word, "was" | "were")
                })
        }
        "i'm" | "we're" | "they're" | "you're" => {
            matches!(next, "trying" | "gonna" | "still" | "already" | "almost")
        }
        _ => false,
    }
}

fn is_finite_verb(word: &str) -> bool {
    MODALS.contains(&word)
        || matches!(
            word,
            "is" | "isn't" | "was" | "wasn't" | "has" | "needs" | "works" | "looks" | "breaks"
        )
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
                    )
            }))
}

fn remove_stutters_and_repeats(tokens: &mut [Token<'_>], arena: &str) {
    let len = tokens.len();
    let mut i = 0;

    while i < len {
        if tokens[i].removed || tokens[i].protected {
            i += 1;
            continue;
        }

        let cur_lower = tokens[i].lower_str(arena);
        if let Some(stem) = cur_lower.strip_suffix('-')
            && !stem.is_empty()
            && stem.bytes().all(|b| b.is_ascii_alphabetic())
            && tokens[i].trailing.is_empty()
            && i + 1 < len
            && !tokens[i + 1].protected
            && !tokens[i + 1].has_newline_before()
            && tokens[i + 1].lower_str(arena).starts_with(stem)
            && tokens[i + 1].lower_str(arena).len() > stem.len()
        {
            let was_cap = tokens[i].starts_uppercase();
            tokens[i].removed = true;
            if was_cap {
                tokens[i + 1].transfer_cap = true;
            }
            i += 1;
            continue;
        }

        let cur_base = stutter_base_lower(cur_lower, tokens[i].trailing);
        if !cur_base.is_empty()
            && (is_stutter_trailing_sep(tokens[i].trailing) || cur_lower.ends_with('-'))
        {
            let mut last = i;
            let mut copies = 1usize;
            let mut has_comma = false;
            let mut has_dash = false;
            while last + 1 < len {
                let cur = &tokens[last];
                let cur_step_lower = cur.lower_str(arena);
                let has_attached_dash = cur.trailing.is_empty() && cur_step_lower.ends_with('-');
                if cur.ends_sentence()
                    || !(is_stutter_trailing_sep(cur.trailing) || has_attached_dash)
                {
                    break;
                }
                let standalone_dash = cur.trailing.is_empty()
                    && !has_attached_dash
                    && last + 2 < len
                    && is_dash_separator_token(&tokens[last + 1]);
                let next_idx = if standalone_dash { last + 2 } else { last + 1 };
                let next = &tokens[next_idx];
                let next_base = stutter_base_lower(next.lower_str(arena), next.trailing);
                if next.removed
                    || next.protected
                    || next.has_newline_before()
                    || !next.leading.is_empty()
                    || next_base != cur_base
                {
                    break;
                }
                if cur.ends_comma() {
                    has_comma = true;
                }
                if has_attached_dash || standalone_dash || matches!(cur.trailing, "—" | "–") {
                    has_dash = true;
                }
                last = next_idx;
                copies += 1;
            }
            if copies >= 2
                && !should_keep_single_repeat(
                    tokens, i, last, copies, has_comma, has_dash, cur_base, arena,
                )
            {
                if let Some(stripped) = tokens[i].word.strip_suffix('-') {
                    tokens[i].word = stripped;
                }
                tokens[i].trailing = tokens[last].trailing;
                tokens[i].extra_terminal = tokens[last].extra_terminal;
                for tok in &mut tokens[i + 1..=last] {
                    tok.removed = true;
                }
                i = last + 1;
                continue;
            }
        }

        let mut matched_phrase = false;
        for span in [3usize, 2] {
            if let Some(run_end) = phrase_repeat_end(tokens, i, span, arena) {
                if let Some(stripped) = tokens[i + span - 1].word.strip_suffix('-') {
                    tokens[i + span - 1].word = stripped;
                }
                tokens[i + span - 1].trailing = tokens[run_end - 1].trailing;
                tokens[i + span - 1].extra_terminal = tokens[run_end - 1].extra_terminal;
                for tok in &mut tokens[i + span..run_end] {
                    tok.removed = true;
                }
                i = run_end;
                matched_phrase = true;
                break;
            }
        }
        if matched_phrase {
            continue;
        }

        i += 1;
    }
}

fn is_pronoun_i(lower: &str) -> bool {
    matches!(lower, "i" | "i'm" | "i'll" | "i'd" | "i've")
}

fn is_function_stutter_word(lower: &str) -> bool {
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

#[allow(clippy::too_many_arguments)]
fn should_keep_single_repeat(
    tokens: &[Token<'_>],
    start: usize,
    last: usize,
    copies: usize,
    has_comma: bool,
    has_dash: bool,
    w: &str,
    arena: &str,
) -> bool {
    if w.is_empty() || tokens[start].is_numeric() {
        return true;
    }
    if NUMBER_WORDS.binary_search(&w).is_ok() {
        return true;
    }
    if w == "that" {
        let next_w = next_active(tokens, last)
            .filter(|_| !tokens[last].ends_sentence())
            .map(|n| tokens[n].lower_str(arena));
        let clearly_stutter =
            has_dash || next_w.is_some_and(|nw| THAT_STUTTER_FOLLOWERS.binary_search(&nw).is_ok());
        return !clearly_stutter;
    } else if w == "so" {
        let next_w = next_active(tokens, last)
            .filter(|_| !tokens[last].ends_sentence())
            .map(|n| tokens[n].lower_str(arena));
        let clearly_opener_stutter = is_sentence_start(tokens, start)
            && next_w.is_some_and(|nw| SO_OPENER_FOLLOWERS.binary_search(&nw).is_ok());
        return !clearly_opener_stutter;
    } else if KEEP_DOUBLES.binary_search(&w).is_ok() {
        return true;
    }
    if is_proper_name_repeat(tokens, start, last, w) {
        return true;
    }

    // Single letters being listed or spelled ("A, A, B", "X, X, Y", "H, I, I, J").
    if is_single_ascii_letter(w) {
        let prev_is_letter = prev_active(tokens, start)
            .is_some_and(|p| !tokens[p].ends_sentence() && is_single_ascii_letter(tokens[p].word));
        let next_is_letter = next_active(tokens, last).is_some_and(|n| {
            !tokens[last].ends_sentence() && is_single_ascii_letter(tokens[n].word)
        });
        if prev_is_letter || next_is_letter {
            return true;
        }
        if w != "i" && tokens[start].starts_uppercase() && tokens[last].starts_uppercase() {
            return true;
        }
    }

    // Grammatical double "is" ("What it is is a caching bug", "The thing is, is that...").
    if w == "is" && has_double_is_opener(tokens, start, arena) {
        return true;
    }

    // Idiomatic three-part countdown ("It's going, going, gone.").
    if w == "going"
        && next_active(tokens, last)
            .filter(|_| !tokens[last].ends_sentence())
            .is_some_and(|n| tokens[n].lower_str(arena) == "gone")
    {
        return true;
    }

    // Content words (not function words) are kept when standalone, sentence-final, or introduced
    // as a mentioned/code word ("Banana banana", "The code word is banana banana.").
    // When comma-joined, only collapse a content word in a clear mid-clause verb/adverb slot
    // (never at sentence start, never 3+ emphatic copies, and never when the first copy could be
    // the head of a noun phrase after a determiner, possessive, or adjective).
    if !is_function_stutter_word(w) {
        let prev = prev_active(tokens, start);
        let next = next_active(tokens, last);
        if prev.is_none() && next.is_none() {
            return true;
        }
        if next.is_none() || tokens[last].ends_sentence() {
            return true;
        }
        if has_repeat_mention_introducer(tokens, start, arena) {
            return true;
        }
        if has_comma
            && (is_sentence_start(tokens, start)
                || copies >= 3
                || has_subordinate_or_relative_opener(tokens, start, arena)
                || !has_safe_clause_opener_for_comma_content(tokens, start, arena)
                || !has_safe_verb_slot_prev(tokens, start, arena))
        {
            return true;
        }
    }

    false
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

fn phrase_repeat_end(
    tokens: &[Token<'_>],
    start: usize,
    span: usize,
    arena: &str,
) -> Option<usize> {
    let len = tokens.len();
    if start + span * 2 > len {
        return None;
    }

    let mut all_keep_or_num = true;
    let mut all_function = true;
    let mut first_lower = "";
    let mut last_lower = "";
    for k in 0..span {
        let a = &tokens[start + k];
        if a.removed || a.protected || a.is_numeric() || a.word.is_empty() {
            return None;
        }
        let a_lower = if k + 1 == span {
            stutter_base_lower(a.lower_str(arena), a.trailing)
        } else {
            a.lower_str(arena)
        };
        if a_lower.is_empty() {
            return None;
        }
        if k == 0 {
            first_lower = a_lower;
        }
        if k + 1 == span {
            last_lower = a_lower;
        }
        if k > 0 && a.starts_uppercase() && !is_pronoun_i(a_lower) {
            return None;
        }
        if k + 1 < span
            && (a.ends_sentence()
                || a.ends_comma()
                || tokens[start + k + 1].has_newline_before()
                || !tokens[start + k + 1].leading.is_empty())
        {
            return None;
        }
        if KEEP_DOUBLES.binary_search(&a_lower).is_err()
            && NUMBER_WORDS.binary_search(&a_lower).is_err()
        {
            all_keep_or_num = false;
        }
        if !is_function_stutter_word(a_lower) {
            all_function = false;
        }
    }
    if all_keep_or_num {
        return None;
    }

    // Only collapse a repeated 2- or 3-word phrase when its form cannot be a comma-spliced noun
    // phrase ("Check the logs, the logs will tell you."), an emphatic clause ("I love you, I love
    // you, I love you."), or coordinated emphasis ("She waited, and waited, and waited.").
    let is_incomplete_tail = INCOMPLETE_PHRASE_TAILS.binary_search(&last_lower).is_ok();
    let is_let_opener = span == 2
        && first_lower == "let"
        && matches!(last_lower, "me" | "us" | "him" | "her" | "them");
    let is_epistemic_opener = span == 2
        && matches!(first_lower, "i" | "we" | "you" | "he" | "she" | "they")
        && matches!(last_lower, "think" | "guess" | "suppose" | "mean");
    let is_coord_emphatic = matches!(first_lower, "and" | "or") && !is_incomplete_tail;
    if is_coord_emphatic {
        return None;
    }
    if !(all_function || is_incomplete_tail || is_let_opener || is_epistemic_opener) {
        return None;
    }
    // Keep sentence-final or standalone complete phrases like "I love you, I love you." or
    // "I think, I think."
    let safe_clause_opener = all_function || is_incomplete_tail || is_let_opener;

    let mut copies = 1usize;
    let mut run_end = start + span;
    while run_end < len {
        let boundary = &tokens[run_end - 1];
        let boundary_has_dash =
            boundary.trailing.is_empty() && boundary.lower_str(arena).ends_with('-');
        if boundary.ends_sentence()
            || !(is_stutter_trailing_sep(boundary.trailing) || boundary_has_dash)
        {
            break;
        }
        let next_start = if boundary.trailing.is_empty()
            && !boundary_has_dash
            && run_end + span < len
            && is_dash_separator_token(&tokens[run_end])
        {
            run_end + 1
        } else {
            run_end
        };
        if next_start + span > len {
            break;
        }
        if tokens[next_start].has_newline_before() || !tokens[next_start].leading.is_empty() {
            break;
        }

        let mut matches = true;
        for k in 0..span {
            let a = &tokens[start + k];
            let b = &tokens[next_start + k];
            if b.removed || b.protected || b.is_numeric() {
                matches = false;
                break;
            }
            let a_lower = if k + 1 == span {
                stutter_base_lower(a.lower_str(arena), a.trailing)
            } else {
                a.lower_str(arena)
            };
            let b_lower = if k + 1 == span {
                stutter_base_lower(b.lower_str(arena), b.trailing)
            } else {
                b.lower_str(arena)
            };
            if a_lower != b_lower {
                matches = false;
                break;
            }
            if k == 0 && is_proper_name_repeat(tokens, start, next_start, a_lower) {
                matches = false;
                break;
            }
            if k + 1 < span
                && (b.ends_sentence()
                    || b.ends_comma()
                    || tokens[next_start + k + 1].has_newline_before()
                    || !tokens[next_start + k + 1].leading.is_empty())
            {
                matches = false;
                break;
            }
        }
        if !matches {
            break;
        }
        copies += 1;
        run_end = next_start + span;
    }

    if copies < 2 {
        return None;
    }
    // A repeated short phrase at the start of a sentence followed by a comma is emphasis
    // ("Come on, come on, we're late.", "Hold on, hold on, let me check.").
    if is_sentence_start(tokens, start) && tokens[run_end - 1].ends_comma() {
        return None;
    }
    if span == 2
        && matches!(
            (first_lower, last_lower),
            ("come", "on") | ("hold", "on") | ("go", "on") | ("hang", "on") | ("come", "in")
        )
    {
        return None;
    }
    if !safe_clause_opener
        && (next_active(tokens, run_end - 1).is_none() || tokens[run_end - 1].ends_sentence())
    {
        return None;
    }
    Some(run_end)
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

            let had_break = tokens[j - 1].had_hesitation_after
                || tokens[j - 1].ends_comma()
                || tokens[j - 1].trailing.contains('—')
                || tokens[j - 1].trailing.contains('-');

            let aborted_shape = match span {
                1 => is_subject_contraction(tokens[i].lower_str(arena)) && had_break,
                2 => {
                    let second = tokens[i + 1].lower_str(arena);
                    DANGLING_AUX.contains(&second)
                        || (had_break && matches!(second, "think" | "know" | "want" | "need"))
                }
                3 => {
                    matches!(
                        tokens[i + 1].lower_str(arena),
                        "want" | "need" | "have" | "had" | "used" | "going" | "try" | "trying"
                    ) && tokens[i + 2].lower_str(arena) == "to"
                }
                _ => false,
            };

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

/// Words before "like" and a word of degree ("is like really slow"). "Looks" and "feels" are left
/// out: "it looks like really old code" compares.
const LIKE_BEFORE_DEGREE: &[&str] = &[
    "should", "can", "could", "will", "won't", "can't", "must", "was", "were", "is", "it's",
    "that's", "just", "are", "i'm", "we're", "they're", "you're", "he's", "she's", "be", "been",
    "being", "gets", "getting", "take", "takes", "took", "taking",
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
    "again", "blah", "bye", "done", "down", "etc", "far", "go", "gone", "ha", "had", "hello",
    "help", "hey", "knock", "la", "long", "love", "many", "more", "much", "never", "no", "now",
    "oh", "ok", "okay", "please", "ready", "really", "so", "sorry", "stop", "sure", "that", "too",
    "up", "very", "wait", "way", "well", "yes",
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

const NUMBER_WORDS: &[&str] = &[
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
