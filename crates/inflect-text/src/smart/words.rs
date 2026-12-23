/// A word as the recognizer wrote it: the space before it, the punctuation around it, and the
/// word the rules read. "(quote," is lead "(", core "quote", trail ",". "$10,000." is lead "$",
/// core "10,000", trail ".".
#[derive(Debug, Clone, Copy)]
pub(super) struct Word<'a> {
    pub gap: &'a str,
    pub lead: &'a str,
    pub core: &'a str,
    pub trail: &'a str,
}

impl Word<'_> {
    pub fn is(&self, word: &str) -> bool {
        self.core.eq_ignore_ascii_case(word)
    }

    pub fn is_any(&self, words: &[&str]) -> bool {
        words.iter().any(|w| self.is(w))
    }

    /// The word ends a sentence: a full stop, question mark or exclamation mark follows it.
    pub fn ends_sentence(&self) -> bool {
        self.trail.contains(['.', '!', '?'])
    }

    /// Punctuation follows the word, so the speaker paused or a sentence ended.
    pub fn ends_clause(&self) -> bool {
        self.trail.contains([',', ';', ':', '.', '!', '?'])
    }

    pub fn starts_line(&self) -> bool {
        self.gap.contains('\n')
    }

    pub fn starts_upper(&self) -> bool {
        self.core.chars().next().is_some_and(char::is_uppercase)
    }
}

pub(super) fn split(text: &str) -> Vec<Word<'_>> {
    let mut words = Vec::with_capacity(text.len() / 5 + 1);
    let mut rest = text;
    while !rest.is_empty() {
        let chunk_start = rest.len() - rest.trim_start().len();
        let gap = &rest[..chunk_start];
        rest = &rest[chunk_start..];
        if rest.is_empty() {
            break;
        }
        let chunk_len = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let chunk = &rest[..chunk_len];
        rest = &rest[chunk_len..];
        let Some(core_start) = chunk.find(char::is_alphanumeric) else {
            // A word of symbols ("&&", "/", a lone ".") is the word itself, less a pause after
            // it: "&&." is "&&" and a full stop.
            let core = chunk.trim_end_matches([',', '.', ';', ':', '!', '?']);
            let core = if core.is_empty() { chunk } else { core };
            words.push(Word {
                gap,
                lead: "",
                core,
                trail: &chunk[core.len()..],
            });
            continue;
        };
        let core_end = chunk.rfind(char::is_alphanumeric).map_or(core_start, |i| {
            i + chunk[i..].chars().next().map_or(0, char::len_utf8)
        });
        words.push(Word {
            gap,
            lead: &chunk[..core_start],
            core: &chunk[core_start..core_end],
            trail: &chunk[core_end..],
        });
    }
    words
}

/// Builds the rewritten text one word at a time.
pub(super) struct Out {
    text: String,
}

impl Out {
    pub fn with_capacity(len: usize) -> Self {
        Self {
            text: String::with_capacity(len + 16),
        }
    }

    /// Appends a word as it was written, with the space or line break before it.
    pub fn word(&mut self, word: &Word<'_>) {
        self.gap(word.gap);
        self.text.push_str(word.lead);
        self.text.push_str(word.core);
        self.text.push_str(word.trail);
    }

    /// Appends a word that starts a line, with its first letter in upper case unless it is
    /// written like a name ("iPhone").
    pub fn word_starting_line(&mut self, word: &Word<'_>) {
        if word.core.chars().skip(1).any(char::is_uppercase) {
            self.word(word);
            return;
        }
        self.gap(word.gap);
        self.text.push_str(word.lead);
        push_capitalized(&mut self.text, word.core);
        self.text.push_str(word.trail);
    }

    /// Appends the space or line break that separates the next word from the text so far.
    pub fn gap(&mut self, gap: &str) {
        if self.text.is_empty() || self.text.ends_with('\n') {
            return;
        }
        if gap.contains('\n') {
            self.text.push_str(if gap.matches('\n').count() > 1 {
                "\n\n"
            } else {
                "\n"
            });
        } else {
            self.text.push(' ');
        }
    }

    pub fn push(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// Ends the current line, dropping spaces before the break.
    pub fn line_break(&mut self, breaks: usize) {
        while self.text.ends_with(' ') {
            self.text.pop();
        }
        if self.text.is_empty() {
            return;
        }
        let have = self.text.len() - self.text.trim_end_matches('\n').len();
        for _ in have..breaks {
            self.text.push('\n');
        }
    }

    pub fn trim_end_matches(&mut self, chars: &[char]) {
        let keep = self.text.trim_end_matches(chars).len();
        self.text.truncate(keep);
    }

    pub fn ends_with(&self, pat: char) -> bool {
        self.text.ends_with(pat)
    }

    /// The text ends in a figure and a full stop: "55."
    pub fn ends_in_a_figure(&self) -> bool {
        self.text
            .strip_suffix('.')
            .is_some_and(|text| text.ends_with(|c: char| c.is_ascii_digit()))
    }

    /// The text written since the last line break.
    pub fn current_line(&self) -> &str {
        self.text.rsplit('\n').next().unwrap_or("")
    }

    pub fn finish(self) -> String {
        self.text
    }
}

/// Writes `text` with its first letter in upper case.
pub(super) fn push_capitalized(out: &mut String, text: &str) {
    let mut done = false;
    for ch in text.chars() {
        if !done && ch.is_alphabetic() {
            out.extend(ch.to_uppercase());
            done = true;
        } else {
            out.push(ch);
        }
    }
}
