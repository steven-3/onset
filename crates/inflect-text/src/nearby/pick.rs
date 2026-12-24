//! What is worth knowing of the text on the screen: names, products with their versions, files,
//! identifiers, and words that no list of ordinary words has.

use crate::learn::{is_calendar_word, is_function_word, is_ordinary, plain_letters};
use std::collections::HashMap;

/// A term as the screen has it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Term {
    pub(crate) text: String,
    pub(crate) kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A name or a product: "Kaitlyn", "Opus 5.6", "Thessaly Street".
    Name,
    /// Something written in one piece that is said in several words: "useAuthStore",
    /// "invoice_0423.pdf", "HL-211".
    Code,
    /// A word in lower case that is no ordinary one: "kubectl".
    Rare,
    /// A name that is likely in any dictation, whatever the window shows: "Vercel".
    Known,
}

/// The most terms kept, those nearest to the cursor first.
const MAX_TERMS: usize = 250;
/// Longer ones are hashes and links, which nobody says.
const MAX_LEN: usize = 48;

/// The terms of `pieces`, those of the first piece first.
pub(crate) fn pick<'a>(pieces: impl IntoIterator<Item = &'a str>) -> Vec<Term> {
    let mut found = Found::default();
    for piece in pieces {
        for line in piece.lines() {
            found.line(line);
            if found.terms.len() >= MAX_TERMS {
                return found.terms;
            }
        }
    }
    found.terms
}

#[derive(Default)]
struct Found {
    terms: Vec<Term>,
    seen: HashMap<String, ()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Starts with a capital and has lower-case letters after it, or is an acronym.
    Capital,
    /// Digits, with points between them: "5.6", "14".
    Number,
    Code,
    /// The first word of a product, written in one piece: "T3", "GPT-6", "MacBook".
    Brand,
    Lower,
    Other,
}

impl Shape {
    fn is_name(self) -> bool {
        matches!(self, Self::Capital | Self::Brand)
    }
}

struct Word<'a> {
    text: &'a str,
    shape: Shape,
    /// Something other than a space stands between it and the word before.
    breaks: bool,
}

impl Found {
    fn add(&mut self, text: &str, kind: Kind) {
        let text = text.trim();
        if text.len() < 2 || text.len() > MAX_LEN || self.terms.len() >= MAX_TERMS {
            return;
        }
        if self.seen.insert(text.to_lowercase(), ()).is_none() {
            self.terms.push(Term {
                text: text.to_owned(),
                kind,
            });
        }
    }

    fn line(&mut self, line: &str) {
        let words = words(line);
        // Where most words are no ordinary ones the text is in another language, or a table of
        // numbers. A word in lower case says nothing there.
        let plain = words.iter().filter(|w| w.shape == Shape::Lower);
        let (mut known, mut all) = (0, 0);
        for word in plain {
            all += 1;
            known += usize::from(is_ordinary(&plain_letters(word.text)));
        }
        let english = all < 4 || known * 2 > all;

        let mut at = 0;
        while at < words.len() {
            let word = &words[at];
            match word.shape {
                Shape::Capital => at += self.name(&words[at..]),
                Shape::Brand => {
                    self.code(word.text);
                    at += self.name(&words[at..]);
                }
                Shape::Code => {
                    self.code(word.text);
                    at += 1;
                }
                Shape::Lower => {
                    let letters = plain_letters(word.text);
                    if english && letters.len() >= 4 && !is_ordinary(&letters) {
                        self.add(word.text, Kind::Rare);
                    }
                    at += 1;
                }
                Shape::Number | Shape::Other => at += 1,
            }
        }
    }

    fn code(&mut self, text: &str) {
        // Of a path or an address the last part is what people say.
        let text = text.trim_end_matches('/');
        if let Some((user, _)) = text.split_once('@') {
            for part in user.split(['.', '_', '-']) {
                if part.len() >= 3 && !is_ordinary(&part.to_lowercase()) && all_letters(part) {
                    self.add(&capitalized(part), Kind::Name);
                }
            }
            return;
        }
        for part in text.split('/').rev().take(3) {
            // "27B" and "14th" are numbers, and are said as they are written.
            let letters = part.chars().filter(|c| c.is_alphabetic()).count();
            let number = part.starts_with(|c: char| c.is_ascii_digit()) && letters <= 2;
            if letters > 0 && !number && !is_hash(part) {
                self.add(part, Kind::Code);
            }
        }
    }

    /// The run of names at the start of `words`, and how many words it has.
    fn name(&mut self, words: &[Word]) -> usize {
        let mut end = 1;
        while end < words.len()
            && end < 5
            && !words[end].breaks
            && (words[end].shape.is_name() || words[end].shape == Shape::Number)
        {
            end += 1;
            if words[end - 1].shape == Shape::Number {
                break;
            }
        }
        let run = &words[..end];
        let plain = |w: &Word| {
            if w.shape == Shape::Brand {
                return false;
            }
            let letters = plain_letters(w.text);
            is_ordinary(&letters) || is_function_word(&letters) || is_calendar_word(&letters)
        };
        // "The", "From", "Reply": a capital that only starts a line or a sentence.
        let lead = run
            .iter()
            .take_while(|w| is_function_word(&w.text.to_lowercase()))
            .count();
        let run = &run[lead..];
        if run.is_empty() {
            return end;
        }
        let names = run.iter().filter(|w| w.shape.is_name()).count();
        let has_number = run.last().is_some_and(|w| w.shape == Shape::Number);
        let whole = joined(run);
        if has_number && names > 0 {
            // "Opus 5.6". Not "Tuesday 14" or "Page 3", which are said as they are written.
            let model = run[..run.len() - 1].iter().any(|w| !plain(w))
                || run.last().is_some_and(|w| w.text.contains('.'));
            if model {
                // "Assistant Opus 5.6": what stands before the name can be a label.
                let from = run
                    .iter()
                    .position(|w| w.shape.is_name() && !plain(w))
                    .unwrap_or(0);
                self.add(&joined(&run[from..]), Kind::Name);
                self.add(&whole, Kind::Name);
            }
        } else if names >= 2 && run.iter().any(|w| !plain(w)) {
            self.add(&whole, Kind::Name);
            // "T3 Code Settings".
            if run[0].shape == Shape::Brand && run.len() > 2 {
                self.add(&joined(&run[..2]), Kind::Name);
            }
        }
        for word in run.iter().filter(|w| w.shape == Shape::Capital) {
            let letters = plain_letters(word.text);
            // An ordinary word with a capital is only a name beside others.
            if letters.len() >= 3 && !plain(word) {
                self.add(word.text, Kind::Name);
            }
        }
        end
    }
}

fn joined(words: &[Word]) -> String {
    words.iter().map(|w| w.text).collect::<Vec<_>>().join(" ")
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn all_letters(word: &str) -> bool {
    word.chars().all(char::is_alphabetic)
}

/// "4c1e9ab" and other things no person says.
fn is_hash(word: &str) -> bool {
    let digits = word.bytes().filter(u8::is_ascii_digit).count();
    let letters = word.bytes().filter(u8::is_ascii_alphabetic).count();
    word.len() >= 7
        && word.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
        && digits >= 2
        && letters >= 1
}

fn words(line: &str) -> Vec<Word<'_>> {
    let mut out: Vec<Word> = Vec::new();
    let mut breaks = true;
    // Columns are apart: "Assistant    Opus 5.6". So is what a tab or a null character parts.
    for (at, chunk) in line
        .split(|c: char| c == '|' || c.is_control())
        .flat_map(|column| column.split("   "))
        .flat_map(|column| column.split_whitespace().enumerate())
    {
        breaks |= at == 0;
        // Brackets and quotes also stand inside: "create<AuthState>((set)".
        for part in chunk.split(|c: char| "()[]{}<>\"“”‘’'`,;|=!?*•·…→↑↓:".contains(c))
        {
            // "Kaitlyn's" is about Kaitlyn.
            if part == "s" && !out.is_empty() {
                continue;
            }
            let text = part
                .trim_start_matches(['-', '–', '—', '/', '#', '~', '+', '&', '$', '%'])
                .trim_end_matches(['.', '-', '–', '—', '/', '~', '+', '&', '%']);
            if text.is_empty() {
                breaks = true;
                continue;
            }
            // Cut at a bracket or a quote: the next part is not beside this one.
            let cut = part.len() < chunk.len() && !chunk.starts_with(part);
            out.push(Word {
                text,
                shape: shape(text),
                breaks: breaks || cut || part.starts_with(['-', '–', '—', '/', '#']),
            });
            breaks = part.ends_with(['.', '-', '–', '—']);
        }
        breaks |= chunk.ends_with(|c: char| ",;:.!?)]}|\"”".contains(c));
    }
    out
}

fn shape(word: &str) -> Shape {
    let digit = word.contains(|c: char| c.is_ascii_digit());
    let letter = word.contains(char::is_alphabetic);
    if !letter {
        let number = digit && word.chars().all(|c| c.is_ascii_digit() || c == '.');
        return if number { Shape::Number } else { Shape::Other };
    }
    let glued = word
        .trim_start_matches('.')
        .contains(['_', '/', '@', '.', '\\'])
        || (word.contains('-') && (digit || word.contains(|c: char| c.is_lowercase())));
    let inner_capital = {
        let mut before: Option<char> = None;
        word.chars().any(|c| {
            let inside = before.is_some_and(char::is_lowercase) && c.is_uppercase();
            before = Some(c);
            inside
        })
    };
    if glued || inner_capital || digit {
        let brand = word.starts_with(char::is_uppercase)
            && word.len() <= 12
            && word
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.'))
            && (!digit || !word.contains(|c: char| c.is_lowercase()));
        return if brand { Shape::Brand } else { Shape::Code };
    }
    if word.starts_with(char::is_uppercase) {
        return Shape::Capital;
    }
    if word.chars().all(char::is_alphabetic) {
        return Shape::Lower;
    }
    Shape::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(screen: &str) -> Vec<String> {
        pick([screen]).into_iter().map(|t| t.text).collect()
    }

    #[test]
    fn products_keep_their_version() {
        let found = texts("Assistant   Opus 5.6   High effort\nHaiku 4.9 answers in a second.");
        assert!(found.contains(&"Opus 5.6".to_owned()), "{found:?}");
        assert!(found.contains(&"Haiku 4.9".to_owned()), "{found:?}");
        assert!(!found.iter().any(|t| t == "High" || t == "Assistant"));
    }

    #[test]
    fn a_product_can_start_with_a_letter_and_a_digit() {
        let found = texts("T3 Code Settings\nGPT-6 Astra   MacBook Pro   README.md");
        for name in ["T3 Code", "T3", "GPT-6 Astra", "MacBook Pro", "README.md"] {
            assert!(found.contains(&name.to_owned()), "{name} in {found:?}");
        }
    }

    #[test]
    fn people_and_streets_are_names() {
        let found = texts(
            "From: Kaitlyn Meyers <kaitlyn@fernhollow.example>\nThe Thessaly Street office opens on Tuesday.",
        );
        for name in ["Kaitlyn Meyers", "Kaitlyn", "Meyers", "Thessaly Street"] {
            assert!(found.contains(&name.to_owned()), "{name} in {found:?}");
        }
        for word in ["From", "The", "Tuesday", "office"] {
            assert!(!found.contains(&word.to_owned()), "{word} in {found:?}");
        }
    }

    #[test]
    fn code_is_taken_in_one_piece() {
        let found = texts(
            "export const useAuthStore = create<AuthState>((set) => {})\ncat src/ledger_test.py invoice_0423.pdf 4c1e9ab",
        );
        for name in [
            "useAuthStore",
            "AuthState",
            "ledger_test.py",
            "invoice_0423.pdf",
        ] {
            assert!(found.contains(&name.to_owned()), "{name} in {found:?}");
        }
        assert!(!found.contains(&"4c1e9ab".to_owned()));
    }

    #[test]
    fn another_language_gives_only_its_names() {
        let found =
            texts("Danke für die schnelle Antwort, wir treffen uns bei Wrenfield am Montag.");
        assert!(!found.contains(&"schnelle".to_owned()), "{found:?}");
        assert!(found.contains(&"Wrenfield".to_owned()), "{found:?}");
    }
}
