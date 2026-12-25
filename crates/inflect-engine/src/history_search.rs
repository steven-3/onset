//! Tells whether a line of `history.jsonl` holds the words of a search, without copying it.
//!
//! A search ignores case, and lower-casing a line to compare it copies every word of it. Almost
//! every line of a long History does not hold the words, and comparing its bytes as they lie in
//! the file is enough to say so. Where it is not enough, the caller looks at the line whole.

use memchr::memmem::Finder;

/// This many places of a line are compared at once, with vector instructions.
const BLOCK: usize = 64;

/// Letters with a second capital: the dotted I, the Kelvin, Ångström and Ohm signs, and the
/// theta symbol. Whether a line with the second capital holds the letter is not decided here.
const STRAYS: [(char, &str); 5] = [
    ('i', "\u{130}"),
    ('k', "\u{212A}"),
    ('å', "\u{212B}"),
    ('ω', "\u{2126}"),
    ('θ', "\u{3F4}"),
];

/// A byte of the search. A line's byte fits when it equals `value` once the bits of `either` are
/// set, which are those in which the capital differs from the small letter.
struct Byte {
    /// How far into the search it is.
    at: usize,
    either: u8,
    value: u8,
}

impl Byte {
    fn fits(&self, byte: u8) -> bool {
        byte | self.either == self.value
    }
}

pub(crate) struct LineSearch {
    /// The longest part of the search that can be compared byte by byte. The first byte of a
    /// letter outside ASCII says little, because its whole alphabet shares it, so those are last.
    bytes: Vec<Byte>,
    /// The bytes are the whole search and fit nothing else.
    exact: bool,
    strays: Vec<Finder<'static>>,
}

impl LineSearch {
    /// For a search already in lower case. `None` when no part of it can be compared.
    pub(crate) fn new(needle: &str) -> Option<Self> {
        let part = needle
            .split(|c| capital(c).is_none())
            .max_by_key(|part| part.len())
            .filter(|part| !part.is_empty())?;
        let mut bytes = Vec::with_capacity(part.len());
        for small in part.chars() {
            let (mut a, mut b) = ([0; 4], [0; 4]);
            let small_bytes = small.encode_utf8(&mut a).bytes();
            let capital_bytes = capital(small)?.encode_utf8(&mut b).bytes();
            for (small, capital) in small_bytes.zip(capital_bytes) {
                bytes.push(Byte {
                    at: bytes.len(),
                    either: small ^ capital,
                    value: small | capital,
                });
            }
        }
        bytes.sort_by_key(|byte| byte.value >= 0xC0);
        Some(Self {
            bytes,
            exact: needle.is_ascii(),
            strays: STRAYS
                .iter()
                .filter(|(small, _)| part.contains(*small))
                .map(|(_, stray)| Finder::new(*stray))
                .collect(),
        })
    }

    /// Whether `line` in lower case holds the search. `None` when its bytes do not tell.
    pub(crate) fn holds(&self, line: &[u8]) -> Option<bool> {
        if self.fits_somewhere(line) {
            return self.exact.then_some(true);
        }
        let stray = !self.strays.is_empty()
            && !line.is_ascii()
            && self.strays.iter().any(|stray| stray.find(line).is_some());
        (!stray).then_some(false)
    }

    fn fits_somewhere(&self, line: &[u8]) -> bool {
        // The places the search could start at.
        let Some(starts) = (line.len() + 1).checked_sub(self.bytes.len()) else {
            return false;
        };
        let Some(last_block) = starts.checked_sub(BLOCK) else {
            return (0..starts).any(|start| {
                self.bytes
                    .iter()
                    .all(|byte| byte.fits(line[start + byte.at]))
            });
        };
        // The last block goes back over some places of the one before it.
        (0..last_block)
            .step_by(BLOCK)
            .chain([last_block])
            .any(|start| self.fits_in_block(&line[start..]))
    }

    /// Whether the search fits at one of the first `BLOCK` places of `line`.
    fn fits_in_block(&self, line: &[u8]) -> bool {
        let mut fits = [u8::MAX; BLOCK];
        self.bytes.iter().all(|byte| {
            let mut any = 0;
            for (fits, at) in fits.iter_mut().zip(&line[byte.at..byte.at + BLOCK]) {
                *fits &= u8::from(byte.fits(*at));
                any |= *fits;
            }
            any != 0
        })
    }
}

/// The capital of a letter in lower case, or the character itself when it has none. `None` when
/// a line can hold the letter in a way the comparison does not know.
fn capital(small: char) -> Option<char> {
    // Stands for bytes that are no text, or for part of a dotted capital I, or has a third case.
    if matches!(small, '\u{FFFD}' | '\u{307}' | 'ǆ' | 'ǉ' | 'ǌ' | 'ǳ') {
        return None;
    }
    let mut upper = small.to_uppercase();
    let (Some(capital), None) = (upper.next(), upper.next()) else {
        return None;
    };
    // The small sigma that ends a word shares its capital with the other one.
    if small != 'ς' && !capital.to_lowercase().eq([small]) {
        return Some(small);
    }
    (capital.len_utf8() == small.len_utf8()).then_some(capital)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the comparison stands in for.
    fn holds(line: &[u8], needle: &str) -> bool {
        String::from_utf8_lossy(line)
            .to_lowercase()
            .contains(needle)
    }

    fn told(line: &[u8], needle: &str) -> Option<bool> {
        LineSearch::new(needle)?.holds(line)
    }

    #[test]
    fn no_letter_is_missed_by_a_search_for_its_lower_case() {
        for letter in '\0'..=char::MAX {
            if letter.to_lowercase().eq([letter]) {
                continue;
            }
            // Alone, and at the end of a word, where a capital sigma has another lower case.
            for line in [letter.to_string(), format!("a{letter}")] {
                let lower = line.to_lowercase();
                assert_ne!(told(line.as_bytes(), &lower), Some(false), "{line}");
                for small in lower.chars() {
                    assert_ne!(
                        told(line.as_bytes(), &small.to_string()),
                        Some(false),
                        "{line}"
                    );
                }
            }
        }
    }

    #[test]
    fn what_the_bytes_tell_is_what_the_lower_case_of_the_line_says() {
        const PIECES: [&[u8]; 40] = [
            b"a",
            b"A",
            b"k",
            b"K",
            b"i",
            b"I",
            b"s",
            b"@",
            b"`",
            b"[",
            b"{",
            b" ",
            b".",
            b"\\n",
            b"\\u00e9",
            b"\"id\":",
            b"deploy",
            b"DePloy",
            b"\xff",
            b"\xe2\x84",
            b"\xd0",
            "é".as_bytes(),
            "É".as_bytes(),
            "\u{212A}".as_bytes(),
            "İ".as_bytes(),
            "\u{307}".as_bytes(),
            "\u{212B}".as_bytes(),
            "å".as_bytes(),
            "Σ".as_bytes(),
            "σ".as_bytes(),
            "ς".as_bytes(),
            "ẞ".as_bytes(),
            "ß".as_bytes(),
            "Ⱥ".as_bytes(),
            "п".as_bytes(),
            "П".as_bytes(),
            "Р".as_bytes(),
            "会议".as_bytes(),
            "😀".as_bytes(),
            "ǅ".as_bytes(),
        ];
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 16) as usize % n
        };
        let (mut held, mut not_held, mut untold) = (0, 0, 0);
        for _ in 0..40_000 {
            // Up to a few blocks long, so a match can lie anywhere in or across them.
            let pieces: Vec<&[u8]> = (0..below(50)).map(|_| PIECES[below(40)]).collect();
            let line = pieces.concat();
            let from = below(pieces.len() + 1);
            let to = pieces.len().min(from + 1 + below(4));
            let needle = if below(2) == 0 {
                pieces[from..to].concat()
            } else {
                [PIECES[below(40)], PIECES[below(40)]].concat()
            };
            let needle = String::from_utf8_lossy(&needle).to_lowercase();
            if needle.is_empty() {
                continue;
            }
            let holds = holds(&line, &needle);
            match told(&line, &needle) {
                None => untold += 1,
                Some(told) => {
                    assert_eq!(told, holds, "{needle:?} in {line:?}");
                    *(if holds { &mut held } else { &mut not_held }) += 1;
                }
            }
        }
        assert!(
            held > 2_000 && not_held > 5_000 && untold > 2_000,
            "{held} {not_held} {untold}"
        );
    }
}
