use crate::casual::is_abbreviation;
use crate::smart::Formatting;
use crate::vocab::VocabMatcher;
use inflect_core::{ModeKind, Result};

pub fn apply_formatting(text: &str, kind: &ModeKind) -> Result<String> {
    format_for(text, kind, Formatting::Plain, &VocabMatcher::default())
}

/// `apply_formatting`, except that with smart formatting a numbered list that ends the text
/// keeps its last item without a full stop, like the items before it, and that Casual keeps the
/// capital of a word of a term in `vocabulary` that starts a sentence.
pub(crate) fn format_for(
    text: &str,
    kind: &ModeKind,
    formatting: Formatting,
    vocabulary: &VocabMatcher,
) -> Result<String> {
    if matches!(kind, ModeKind::Raw) {
        return Ok(text.to_owned());
    }
    if text.trim().is_empty() {
        return Ok(String::new());
    }

    match kind {
        ModeKind::Raw => unreachable!(),
        // "Im", "ive" and "i" are words in other languages.
        _ if formatting == Formatting::Foreign => {
            let text = capitalize_sentences(&normalize_spacing(text));
            Ok(match kind {
                ModeKind::Professional | ModeKind::Custom { .. } => {
                    ensure_end_punctuation(&text, formatting)
                }
                _ => text,
            })
        }
        // A Prompt rewrite that is not used falls back to the Clean text, less its spoken fluff
        // (`cut_spoken_fluff`).
        ModeKind::Clean | ModeKind::Prompt => Ok(format_clean(text)),
        ModeKind::Casual => Ok(crate::casual::write(&format_clean(text), vocabulary)),
        ModeKind::Professional | ModeKind::Custom { .. } => {
            Ok(format_professional(text, formatting))
        }
    }
}

fn format_clean(text: &str) -> String {
    let spaced = normalize_spacing(text);
    let fixed_i = fix_standalone_i(&spaced);
    capitalize_sentences(&fixed_i)
}

fn format_professional(text: &str, formatting: Formatting) -> String {
    let spaced = if is_unmarked(text) {
        normalize_spacing(&apply_spoken_commands(text))
    } else {
        normalize_spacing(text)
    };
    let contracted = fix_contractions(&spaced);
    let capped = capitalize_sentences(&contracted);
    ensure_end_punctuation(&capped, formatting)
}

/// The recognizer wrote words and no marks, so the marks are the ones the speaker said. One that
/// writes them itself hears "comma" and "period" as marks, and the words that are left are words:
/// "The training period next week is full."
fn is_unmarked(text: &str) -> bool {
    !text.trim_start().starts_with(char::is_uppercase)
        && !text
            .split_whitespace()
            .any(|word| word.ends_with([',', '.', '!', '?', ';', ':']))
}

#[derive(Debug, Clone)]
struct WordToken<'a> {
    gap_before: &'a str,
    raw: &'a str,
    lower: std::ops::Range<usize>,
    protected: bool,
    ends_comma: bool,
    ends_terminal: bool,
}

impl WordToken<'_> {
    #[inline]
    fn lower_str<'b>(&self, arena: &'b str) -> &'b str {
        &arena[self.lower.clone()]
    }
}

fn split_word_tokens(text: &str) -> (Vec<WordToken<'_>>, String) {
    let mut out = Vec::with_capacity(text.len() / 5 + 4);
    let mut lower_arena = String::with_capacity(text.len());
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
        let word_start = cursor;
        while cursor < text.len() {
            let ch = text[cursor..].chars().next().unwrap();
            if ch.is_whitespace() {
                break;
            }
            cursor += ch.len_utf8();
        }
        let raw = &text[word_start..cursor];
        let was_protected = in_dq || in_cq || in_bt;
        let has_delim =
            raw.contains('"') || raw.contains('“') || raw.contains('”') || raw.contains('`');
        for ch in raw.chars() {
            match ch {
                '"' => in_dq = !in_dq,
                '“' => in_cq = true,
                '”' => in_cq = false,
                '`' => in_bt = !in_bt,
                _ => {}
            }
        }
        let protected = was_protected || has_delim || in_dq || in_cq || in_bt;
        let core = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’');
        let lower_start = lower_arena.len();
        if core.is_ascii() {
            for b in core.bytes() {
                lower_arena.push(b.to_ascii_lowercase() as char);
            }
        } else {
            for ch in core.chars() {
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
        let ends_comma = raw.ends_with(',');
        let ends_terminal = raw.ends_with('.') || raw.ends_with('!') || raw.ends_with('?');

        out.push(WordToken {
            gap_before: &text[gap_start..gap_end],
            raw,
            lower: lower_start..lower_end,
            protected,
            ends_comma,
            ends_terminal,
        });
    }

    (out, lower_arena)
}

fn apply_spoken_commands(text: &str) -> String {
    let (tokens, arena) = split_word_tokens(text);
    if tokens.is_empty() {
        return String::new();
    }

    let mut out = String::with_capacity(text.len());
    let mut i = 0;

    while i < tokens.len() {
        let tok = &tokens[i];

        // "When the tank is full, stop the pump" is no "full stop".
        if !tok.protected
            && i + 1 < tokens.len()
            && !tokens[i + 1].protected
            && !tok.ends_terminal
            && !tok.ends_comma
        {
            let pair = (tok.lower_str(&arena), tokens[i + 1].lower_str(&arena));
            let prev = if i > 0 { Some(&tokens[i - 1]) } else { None };
            let next = tokens.get(i + 2);

            let replacement = match pair {
                ("new", "paragraph") | ("next", "paragraph")
                    if allows_new_paragraph_cmd(prev, next, &arena) =>
                {
                    Some("\n\n")
                }
                ("new", "line") | ("next", "line") if allows_new_line_cmd(prev, next, &arena) => {
                    Some("\n")
                }
                ("question", "mark") if allows_punct_cmd(prev, next, &arena) => Some("?"),
                ("exclamation", "mark") | ("exclamation", "point")
                    if allows_punct_cmd(prev, next, &arena) =>
                {
                    Some("!")
                }
                ("full", "stop") if allows_punct_cmd(prev, next, &arena) => Some("."),
                _ => None,
            };

            if let Some(cmd) = replacement {
                append_command(&mut out, cmd);
                i += 2;
                continue;
            }
        }

        if !tok.protected {
            let prev = if i > 0 { Some(&tokens[i - 1]) } else { None };
            let next = tokens.get(i + 1);
            let replacement = match tok.lower_str(&arena) {
                "period" if allows_period_cmd(prev, tok, next, &arena) => Some("."),
                "comma" if allows_comma_cmd(prev, next, &arena) => Some(","),
                "semicolon" if allows_comma_cmd(prev, next, &arena) => Some(";"),
                "colon" if allows_colon_cmd(prev, next, &arena) => Some(":"),
                _ => None,
            };

            if let Some(cmd) = replacement {
                append_command(&mut out, cmd);
                i += 1;
                continue;
            }
        }

        if !out.is_empty() {
            if tok.gap_before.contains('\n') {
                if !out.ends_with('\n') {
                    let count = tok
                        .gap_before
                        .bytes()
                        .filter(|&b| b == b'\n')
                        .count()
                        .min(2);
                    for _ in 0..count {
                        out.push('\n');
                    }
                }
            } else if !out.ends_with('\n') {
                out.push(' ');
            }
        }
        out.push_str(tok.raw);
        i += 1;
    }

    out
}

fn append_command(out: &mut String, cmd: &str) {
    while out.ends_with(' ') {
        out.pop();
    }
    if cmd.starts_with('\n') || !out.ends_with(cmd) {
        out.push_str(cmd);
    }
}

fn allows_new_paragraph_cmd(
    prev: Option<&WordToken<'_>>,
    next: Option<&WordToken<'_>>,
    arena: &str,
) -> bool {
    if let Some(p) = prev
        && !p.ends_terminal
        && NEW_PARAGRAPH_PREV_BLOCKERS.contains(&p.lower_str(arena))
    {
        return false;
    }
    if let Some(n) = next
        && NEW_PARAGRAPH_NEXT_BLOCKERS.contains(&n.lower_str(arena))
    {
        return false;
    }
    prev.is_some()
}

/// A word before "new paragraph" that makes it a thing the speaker talks about.
pub(crate) const NEW_PARAGRAPH_PREV_BLOCKERS: &[&str] = &[
    "a", "an", "the", "this", "that", "each", "every", "first", "second", "third", "last", "one",
    "my", "your", "start", "add", "write", "insert",
];

/// A word after "new paragraph" that makes it a thing the speaker talks about.
pub(crate) const NEW_PARAGRAPH_NEXT_BLOCKERS: &[&str] = &[
    "is", "was", "looks", "starts", "ends", "has", "after", "before",
];

fn allows_new_line_cmd(
    prev: Option<&WordToken<'_>>,
    next: Option<&WordToken<'_>>,
    arena: &str,
) -> bool {
    if let Some(p) = prev
        && !p.ends_terminal
        && NEW_LINE_PREV_BLOCKERS.contains(&p.lower_str(arena))
    {
        return false;
    }
    if let Some(n) = next
        && NEW_LINE_NEXT_BLOCKERS.contains(&n.lower_str(arena))
    {
        return false;
    }
    prev.is_some()
}

/// A word before "new line" that makes it a thing the speaker talks about.
pub(crate) const NEW_LINE_PREV_BLOCKERS: &[&str] = &[
    "a", "an", "the", "this", "that", "each", "every", "on", "in", "at", "of", "with", "first",
    "second", "last", "one", "single", "blank", "empty", "extra", "add", "insert",
];

/// A word after "new line" that makes it a thing the speaker talks about.
pub(crate) const NEW_LINE_NEXT_BLOCKERS: &[&str] = &[
    "character",
    "characters",
    "char",
    "code",
    "item",
    "of",
    "in",
    "is",
    "was",
    "for",
    "at",
    "break",
    "breaks",
    "feed",
    "feeds",
];

fn allows_punct_cmd(
    prev: Option<&WordToken<'_>>,
    next: Option<&WordToken<'_>>,
    arena: &str,
) -> bool {
    if let Some(p) = prev
        && !p.ends_terminal
        && matches!(
            p.lower_str(arena),
            "a" | "an"
                | "the"
                | "this"
                | "that"
                | "no"
                | "extra"
                | "add"
                | "put"
                | "with"
                | "without"
                | "missing"
                | "use"
                | "insert"
        )
    {
        return false;
    }
    if let Some(n) = next
        && matches!(n.lower_str(arena), "is" | "was" | "in" | "at" | "on")
    {
        return false;
    }
    prev.is_some()
}

fn allows_period_cmd(
    prev: Option<&WordToken<'_>>,
    cur: &WordToken<'_>,
    next: Option<&WordToken<'_>>,
    arena: &str,
) -> bool {
    if cur.ends_terminal {
        return false;
    }
    let Some(p) = prev else {
        return false;
    };
    if p.ends_comma || p.ends_terminal {
        return false;
    }
    if PERIOD_PREV_BLOCKERS.contains(&p.lower_str(arena)) {
        return false;
    }
    if let Some(n) = next
        && PERIOD_NEXT_BLOCKERS.contains(&n.lower_str(arena))
    {
        return false;
    }
    true
}

fn allows_comma_cmd(
    prev: Option<&WordToken<'_>>,
    next: Option<&WordToken<'_>>,
    arena: &str,
) -> bool {
    let Some(p) = prev else {
        return false;
    };
    if p.ends_comma || p.ends_terminal {
        return false;
    }
    if COMMA_PREV_BLOCKERS.contains(&p.lower_str(arena)) {
        return false;
    }
    if let Some(n) = next
        && COMMA_NEXT_BLOCKERS.contains(&n.lower_str(arena))
    {
        return false;
    }
    true
}

fn allows_colon_cmd(
    prev: Option<&WordToken<'_>>,
    next: Option<&WordToken<'_>>,
    arena: &str,
) -> bool {
    if !allows_comma_cmd(prev, next, arena) {
        return false;
    }
    if let Some(n) = next
        && matches!(n.lower_str(arena), "cancer" | "screening" | "health")
    {
        return false;
    }
    true
}

fn normalize_spacing(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut i = 0;

    while i < n {
        let c = chars[i];

        if c == '\n' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push('\n');
            i += 1;
            while i < n && chars[i] == ' ' {
                i += 1;
            }
            continue;
        }

        if c.is_whitespace() {
            if out.is_empty() || out.ends_with(' ') || out.ends_with('\n') {
                i += 1;
                continue;
            }
            let next_non_ws = chars[i..].iter().position(|ch| !ch.is_whitespace());
            let Some(offset) = next_non_ws else {
                break;
            };
            let next_idx = i + offset;
            let next_ch = chars[next_idx];

            // " .env" and " ../lib" start a name.
            let starts_a_name = next_ch == '.'
                && chars[next_idx..]
                    .iter()
                    .find(|ch| **ch != '.')
                    .is_some_and(|ch| ch.is_ascii_alphabetic() || *ch == '/');
            if matches!(next_ch, ',' | '.' | '!' | '?' | ';' | ':' | ')' | ']' | '}')
                && !starts_a_name
            {
                i = next_idx;
                continue;
            }

            if next_ch == '%' && out.chars().last().is_some_and(|ch| ch.is_ascii_digit()) {
                i = next_idx;
                continue;
            }

            if let Some(prev_ch) = out.chars().last()
                && matches!(prev_ch, '(' | '[' | '{' | '$' | '€' | '£')
                && (matches!(prev_ch, '(' | '[' | '{') || next_ch.is_ascii_digit())
            {
                i = next_idx;
                continue;
            }

            if next_ch == '\''
                && next_idx + 1 < n
                && matches!(
                    chars[next_idx + 1].to_ascii_lowercase(),
                    't' | 'm' | 's' | 'r' | 'v' | 'l' | 'd'
                )
                && out.chars().last().is_some_and(char::is_alphabetic)
            {
                i = next_idx;
                continue;
            }

            out.push(' ');
            i = next_idx;
            continue;
        }

        if matches!(c, '.' | ',' | ':')
            && out.chars().last().is_some_and(|ch| ch.is_ascii_digit())
            && i + 1 < n
            && chars[i + 1] == ' '
        {
            let mut j = i + 1;
            while j < n && chars[j] == ' ' {
                j += 1;
            }
            if j < n && chars[j].is_ascii_digit() {
                let tighten = match c {
                    // "3 . 14" is one number. In "There were 25. 15 more came." a sentence ends.
                    '.' => chars[i - 1] == ' ',
                    ':' => {
                        let digits_after = chars[j..]
                            .iter()
                            .take_while(|ch| ch.is_ascii_digit())
                            .count();
                        digits_after == 2
                    }
                    // "1 , 000" is one number, "200, 300" are two.
                    ',' => {
                        let digits_after = chars[j..]
                            .iter()
                            .take_while(|ch| ch.is_ascii_digit())
                            .count();
                        digits_after == 3 && chars[i - 1] == ' '
                    }
                    _ => false,
                };
                if tighten {
                    out.push(c);
                    i = j;
                    continue;
                }
            }
        }

        out.push(c);
        if matches!(c, ',' | '!' | '?' | ';')
            && i + 1 < n
            && chars[i + 1].is_alphabetic()
            && !current_token_is_url_or_code(&out)
        {
            out.push(' ');
        }
        i += 1;
    }

    while out.ends_with(' ') {
        out.pop();
    }

    out
}

fn current_token_is_url_or_code(out: &str) -> bool {
    let token_start = out.rfind(char::is_whitespace).map_or(0, |idx| idx + 1);
    let current = &out[token_start..];
    current.contains("://")
        || current.contains('`')
        || out.bytes().filter(|&b| b == b'`').count() % 2 == 1
}

fn fix_standalone_i(text: &str) -> String {
    map_words(text, |word| match word {
        "i" => Some("I".to_owned()),
        "i'm" => Some("I'm".to_owned()),
        "i've" => Some("I've".to_owned()),
        "i'll" => Some("I'll".to_owned()),
        "i'd" => Some("I'd".to_owned()),
        "i’m" => Some("I’m".to_owned()),
        "i’ve" => Some("I’ve".to_owned()),
        "i’ll" => Some("I’ll".to_owned()),
        "i’d" => Some("I’d".to_owned()),
        _ => None,
    })
}

fn fix_contractions(text: &str) -> String {
    map_words(text, |word| {
        if word.len() > 10 {
            return None;
        }
        let mut buf = [0u8; 16];
        let lower: &str = if word.is_ascii() {
            for (dst, &src) in buf.iter_mut().zip(word.as_bytes()) {
                *dst = src.to_ascii_lowercase();
            }
            std::str::from_utf8(&buf[..word.len()]).ok()?
        } else {
            return fix_contractions_non_ascii(word);
        };
        contraction_replacement(word, lower)
    })
}

fn fix_contractions_non_ascii(word: &str) -> Option<String> {
    let lower = word.replace('’', "'").to_lowercase();
    contraction_replacement(word, &lower)
}

fn contraction_replacement(word: &str, lower: &str) -> Option<String> {
    let target = match lower {
        "i" => return Some("I".to_owned()),
        "i'm" | "im" => return Some("I'm".to_owned()),
        "i've" | "ive" => return Some("I've".to_owned()),
        "i'll" => return Some("I'll".to_owned()),
        "i'd" => return Some("I'd".to_owned()),
        "dont" => "don't",
        "doesnt" => "doesn't",
        "didnt" => "didn't",
        "cant" => "can't",
        "wont" => "won't",
        "isnt" => "isn't",
        "arent" => "aren't",
        "wasnt" => "wasn't",
        "werent" => "weren't",
        "hasnt" => "hasn't",
        "havent" => "haven't",
        "hadnt" => "hadn't",
        "wouldnt" => "wouldn't",
        "couldnt" => "couldn't",
        "shouldnt" => "shouldn't",
        "mustnt" => "mustn't",
        "youre" => "you're",
        "youve" => "you've",
        "youll" => "you'll",
        "youd" => "you'd",
        "theyre" => "they're",
        "theyve" => "they've",
        "theyll" => "they'll",
        "theyd" => "they'd",
        "weve" => "we've",
        "hes" => "he's",
        "shes" => "she's",
        "thats" => "that's",
        "whats" => "what's",
        "whos" => "who's",
        "heres" => "here's",
        "theres" => "there's",
        _ => return None,
    };
    Some(match_word_casing(word, target))
}

fn match_word_casing(original: &str, replacement: &str) -> String {
    if original
        .chars()
        .all(|c| !c.is_alphabetic() || c.is_uppercase())
    {
        return replacement.to_uppercase();
    }
    if original.chars().next().is_some_and(char::is_uppercase) {
        let mut chars = replacement.chars();
        if let Some(first) = chars.next() {
            let mut out = String::with_capacity(replacement.len());
            for uc in first.to_uppercase() {
                out.push(uc);
            }
            out.push_str(chars.as_str());
            return out;
        }
    }
    replacement.to_owned()
}

fn map_words<F>(text: &str, mut f: F) -> String
where
    F: FnMut(&str) -> Option<String>,
{
    let mut out = String::with_capacity(text.len() + 8);
    let mut cursor = 0;
    let mut in_backtick = false;

    while cursor < text.len() {
        let ch = text[cursor..].chars().next().unwrap();
        if ch == '`' {
            in_backtick = !in_backtick;
            out.push(ch);
            cursor += 1;
            continue;
        }
        if in_backtick || ch.is_whitespace() {
            out.push(ch);
            cursor += ch.len_utf8();
            continue;
        }

        let start = cursor;
        while cursor < text.len() {
            let c = text[cursor..].chars().next().unwrap();
            if c.is_whitespace() || c == '`' {
                break;
            }
            cursor += c.len_utf8();
        }
        let chunk = &text[start..cursor];
        // The "-i" of "git rebase -i" is no "I".
        let option = chunk
            .strip_prefix('-')
            .is_some_and(|name| name.starts_with(|c: char| c.is_ascii_alphabetic()));
        if option || chunk.contains("://") || chunk.contains('/') || chunk.contains('_') {
            out.push_str(chunk);
            continue;
        }

        let lead = chunk
            .char_indices()
            .find(|(_, c)| c.is_alphanumeric())
            .map_or(chunk.len(), |(idx, _)| idx);
        let after_lead = &chunk[lead..];
        let end_rel = after_lead
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_alphanumeric() || *c == '\'' || *c == '’')
            .map_or(0, |(idx, c)| idx + c.len_utf8());

        let core = &after_lead[..end_rel];
        out.push_str(&chunk[..lead]);
        if let Some(replaced) = f(core) {
            out.push_str(&replaced);
        } else {
            out.push_str(core);
        }
        out.push_str(&after_lead[end_rel..]);
    }

    out
}

fn capitalize_sentences(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut need_cap = true;
    let mut cursor = 0;

    while cursor < text.len() {
        let ch = text[cursor..].chars().next().unwrap();
        if ch == '\n' {
            out.push(ch);
            need_cap = true;
            cursor += 1;
            continue;
        }
        if ch.is_whitespace() {
            out.push(ch);
            cursor += ch.len_utf8();
            continue;
        }

        let start = cursor;
        while cursor < text.len() {
            let c = text[cursor..].chars().next().unwrap();
            if c.is_whitespace() {
                break;
            }
            cursor += c.len_utf8();
        }
        let chunk = &text[start..cursor];

        if need_cap
            && !should_skip_cap(chunk)
            && !crate::smart::keeps_its_case(chunk, &text[cursor..])
        {
            let mut done = false;
            for c in chunk.chars() {
                if !done && c.is_alphabetic() {
                    for uc in c.to_uppercase() {
                        out.push(uc);
                    }
                    done = true;
                } else {
                    out.push(c);
                }
            }
            need_cap = false;
        } else {
            out.push_str(chunk);
            if chunk.chars().any(char::is_alphanumeric) {
                need_cap = false;
            }
        }

        let trimmed = chunk.trim_end_matches(['"', '”', '\'', '’', ')', ']']);
        // "Bring cups, plates, etc. and a cloth": the recognizer wrote no capital there.
        let of_the_word = trimmed
            .strip_suffix('.')
            .is_some_and(|word| is_abbreviation(word.trim_start_matches(['(', '"', '“'])));
        if trimmed.ends_with(['.', '!', '?']) && !of_the_word {
            need_cap = true;
        }
    }

    out
}

fn should_skip_cap(chunk: &str) -> bool {
    if chunk.contains("://") || chunk.contains('/') || chunk.contains('_') || chunk.starts_with('`')
    {
        return true;
    }
    let core = chunk.trim_matches(|c: char| !c.is_alphanumeric());
    core.chars().skip(1).any(char::is_uppercase)
}

pub(crate) fn ensure_end_punctuation(text: &str, formatting: Formatting) -> String {
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        return String::new();
    }

    if formatting == Formatting::Smart
        && is_list_item(trimmed.rsplit('\n').next().unwrap_or_default())
    {
        return trimmed.to_owned();
    }

    let check = trimmed.trim_end_matches(['"', '”', '\'', '’', ')', ']']);
    if check.ends_with('.')
        || check.ends_with('!')
        || check.ends_with('?')
        || check.ends_with(':')
        || check.ends_with('…')
    {
        return trimmed.to_owned();
    }

    let last_sentence_start = trimmed
        .rfind(['.', '!', '?', '\n'])
        .map_or(0, |idx| idx + 1);
    let last_sentence = trimmed[last_sentence_start..].trim();
    if last_sentence.is_empty() {
        return trimmed.to_owned();
    }

    // A dictation stopped in the middle of a sentence may end with a comma.
    let mut out = trimmed.trim_end_matches([',', ';']).to_owned();
    if asks(last_sentence) {
        out.push('?');
    } else {
        out.push('.');
    }
    out
}

/// "3. Order lunch": a numbered line, whose items carry no full stop.
fn is_list_item(line: &str) -> bool {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && line[digits..].starts_with(". ")
}

/// `sentence` asks something, a person or a day named after its first word included: "Would
/// Tuesday work", "Does Marcus know".
pub(crate) fn asks(sentence: &str) -> bool {
    let mut words = sentence.split_whitespace();
    let first = words.next().unwrap_or_default().to_lowercase();
    let named = words
        .next()
        .is_some_and(|word| word.starts_with(char::is_uppercase));
    looks_like_question(sentence)
        || (named
            && matches!(
                first.as_str(),
                "are"
                    | "can"
                    | "could"
                    | "did"
                    | "does"
                    | "is"
                    | "should"
                    | "was"
                    | "were"
                    | "would"
            ))
}

fn looks_like_question(sentence: &str) -> bool {
    let mut words = sentence.split_whitespace().map(|w| {
        w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
            .replace('’', "'")
            .to_lowercase()
    });
    let Some(first) = words.next() else {
        return false;
    };
    let second = words.next();
    let third = words.next();

    if matches!(
        first.as_str(),
        "what's" | "where's" | "when's" | "who's" | "why's" | "how's"
    ) {
        return true;
    }

    if matches!(
        first.as_str(),
        "who" | "what" | "where" | "when" | "why" | "how" | "which"
    ) {
        if let Some(s) = second.as_deref() {
            if QUESTION_AUX.contains(&s) {
                return true;
            }
            if matches!(
                s,
                "many" | "much" | "long" | "often" | "far" | "old" | "time" | "one"
            ) && third
                .as_deref()
                .is_some_and(|t| QUESTION_AUX.contains(&t) || QUESTION_SUBJECTS.contains(&t))
            {
                return true;
            }
        }
        return false;
    }

    if QUESTION_AUX.contains(&first.as_str()) {
        return second
            .as_deref()
            .is_some_and(|s| QUESTION_SUBJECTS.contains(&s));
    }

    false
}

const QUESTION_AUX: &[&str] = &[
    "am",
    "are",
    "aren't",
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
    "had",
    "has",
    "hasn't",
    "have",
    "haven't",
    "is",
    "isn't",
    "may",
    "might",
    "should",
    "shouldn't",
    "was",
    "wasn't",
    "were",
    "weren't",
    "will",
    "won't",
    "would",
    "wouldn't",
];

const QUESTION_SUBJECTS: &[&str] = &[
    "anyone", "anybody", "anything", "everyone", "he", "i", "it", "she", "someone", "that", "the",
    "there", "these", "they", "this", "those", "we", "you",
];

const PERIOD_PREV_BLOCKERS: &[&str] = &[
    "a",
    "after",
    "an",
    "at",
    "before",
    "billing",
    "brief",
    "by",
    "certain",
    "cooling",
    "during",
    "each",
    "entire",
    "every",
    "for",
    "given",
    "grace",
    "in",
    "into",
    "long",
    "notice",
    "of",
    "one",
    "over",
    "pay",
    "per",
    "probation",
    "retention",
    "same",
    "short",
    "study",
    "that",
    "the",
    "this",
    "three",
    "time",
    "trial",
    "two",
    "waiting",
    "whole",
    "within",
];

const PERIOD_NEXT_BLOCKERS: &[&str] = &[
    "between", "during", "ended", "ends", "for", "from", "has", "have", "in", "is", "lasted",
    "lasts", "of", "started", "starts", "to", "was", "were", "when", "where",
];

const COMMA_PREV_BLOCKERS: &[&str] = &[
    "a", "add", "after", "an", "and", "before", "by", "delete", "extra", "insert", "missing", "no",
    "of", "or", "oxford", "put", "remove", "serial", "that", "the", "this", "trailing", "use",
    "with", "without",
];

const COMMA_NEXT_BLOCKERS: &[&str] = &[
    "after",
    "at",
    "before",
    "delimited",
    "here",
    "in",
    "is",
    "on",
    "separated",
    "splice",
    "splices",
    "there",
    "was",
];
