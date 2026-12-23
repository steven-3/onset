//! The network: how well each word of a group fits a place. The numbers are in `network.bin`,
//! which `scripts/sound-alikes/train.py` writes in the order they are read here.

use super::Token;
use super::words::WORDS;

/// How many words have a vector, and how many numbers a vector has.
const KNOWN: usize = 20_000;
const WIDTH: usize = 64;
/// Words that are read by their place on each side, and how far the rest reaches.
const NEAR: usize = 6;
const FAR: usize = 16;
const INPUTS: usize = (2 * NEAR + 2) * WIDTH;
const HIDDEN: usize = 256;

/// The known words as hashes in rising order, a vector for each, then the two layers: weights,
/// what one step of a row's weights is worth, and what a row starts from.
static NUMBERS: &[u8; SIZE] = include_bytes!("network.bin");
const VECTORS: usize = KNOWN * 4;
const FIRST: usize = VECTORS + KNOWN * WIDTH;
const FIRST_STEPS: usize = FIRST + HIDDEN * INPUTS;
const FIRST_START: usize = FIRST_STEPS + HIDDEN * 4;
const SECOND: usize = FIRST_START + HIDDEN * 4;
const SECOND_STEPS: usize = SECOND + WORDS.len() * HIDDEN;
const SECOND_START: usize = SECOND_STEPS + WORDS.len() * 4;
const SIZE: usize = SECOND_START + WORDS.len() * 4;

/// What the network makes of one place.
pub(super) struct Fits {
    hidden: [f32; HIDDEN],
}

impl Fits {
    /// Reads the words around `at`, but not the word there.
    pub fn at(tokens: &[Token], at: usize) -> Self {
        let mut inputs = [0i16; INPUTS];
        let (near, heaps) = inputs.split_at_mut(2 * NEAR * WIDTH);
        let (far_before, far_after) = heaps.split_at_mut(WIDTH);
        for away in 1..=FAR {
            if let Some(known) = before(tokens, at, away) {
                let into = if away <= NEAR {
                    &mut near[(NEAR - away) * WIDTH..][..WIDTH]
                } else {
                    &mut *far_before
                };
                add(known, into);
            }
            if let Some(known) = after(tokens, at + away) {
                let into = if away <= NEAR {
                    &mut near[(NEAR + away - 1) * WIDTH..][..WIDTH]
                } else {
                    &mut *far_after
                };
                add(known, into);
            }
        }
        let mut hidden = [0f32; HIDDEN];
        for (row, out) in hidden.iter_mut().enumerate() {
            let sum: i32 = NUMBERS[FIRST + row * INPUTS..][..INPUTS]
                .iter()
                .zip(&inputs)
                .map(|(&weight, &input)| i32::from(weight.cast_signed()) * i32::from(input))
                .sum();
            let sum = sum as f32 * float(FIRST_STEPS, row) + float(FIRST_START, row);
            *out = sum.max(0.0);
        }
        Self { hidden }
    }

    /// How well the word at `word` in `WORDS` fits. Only the distance to another word counts.
    pub fn word(&self, word: usize) -> f32 {
        let sum: f32 = NUMBERS[SECOND + word * HIDDEN..][..HIDDEN]
            .iter()
            .zip(&self.hidden)
            .map(|(&weight, &hidden)| f32::from(weight.cast_signed()) * hidden)
            .sum();
        sum * float(SECOND_STEPS, word) + float(SECOND_START, word)
    }
}

/// The word `away` words before `at`. A text opens with "<".
fn before(tokens: &[Token], at: usize, away: usize) -> Option<Option<usize>> {
    match at.checked_sub(away) {
        Some(at) => Some(known_as(&tokens[at])),
        None => (away == at + 1).then(|| look_up("<")),
    }
}

/// The word at `at`, which may lie past the end of the text. A text closes with "." and "<".
fn after(tokens: &[Token], at: usize) -> Option<Option<usize>> {
    let open = tokens.last().is_some_and(|last| last.text != ".");
    let end = tokens.len() + usize::from(open);
    if at < tokens.len() {
        Some(known_as(&tokens[at]))
    } else if at < end {
        Some(look_up("."))
    } else {
        (at == end).then(|| look_up("<"))
    }
}

fn add(known: Option<usize>, into: &mut [i16]) {
    let Some(known) = known else { return };
    let vector = &NUMBERS[VECTORS + known * WIDTH..][..WIDTH];
    for (into, &number) in into.iter_mut().zip(vector) {
        *into += i16::from(number.cast_signed());
    }
}

/// Which vector stands for a word: its own, or that of a name or of a word with its ending.
fn known_as(token: &Token) -> Option<usize> {
    if let Some(known) = look_up(&token.text) {
        return Some(known);
    }
    if token.name {
        return look_up("\u{1}name");
    }
    ["ing", "ed", "s", "ly", "er", "tion", "y"]
        .iter()
        .find(|ending| token.text.ends_with(*ending))
        .map_or_else(
            || look_up("\u{1}"),
            |ending| look_up(&format!("\u{1}{ending}")),
        )
}

fn look_up(word: &str) -> Option<usize> {
    let key = word.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let (mut low, mut high) = (0, KNOWN);
    while low < high {
        let middle = low.midpoint(high);
        if u32::from_le_bytes(four(middle * 4)) < key {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    (low < KNOWN && u32::from_le_bytes(four(low * 4)) == key).then_some(low)
}

fn float(from: usize, at: usize) -> f32 {
    f32::from_le_bytes(four(from + at * 4))
}

fn four(at: usize) -> [u8; 4] {
    [
        NUMBERS[at],
        NUMBERS[at + 1],
        NUMBERS[at + 2],
        NUMBERS[at + 3],
    ]
}
