use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

#[inline]
pub(crate) fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[derive(Default)]
pub(crate) struct FnvHasher(u64);

impl Hasher for FnvHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 {
            0xcbf2_9ce4_8422_2325
        } else {
            self.0
        };
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = h;
    }
}

pub(crate) type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FnvHasher>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PhoneticCode {
    bytes: [u8; 16],
    len: u8,
}

impl PhoneticCode {
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }

    fn push(&mut self, b: u8) {
        let idx = usize::from(self.len);
        if idx == self.bytes.len() {
            return;
        }
        if idx > 0 && self.bytes[idx - 1] == b {
            return;
        }
        self.bytes[idx] = b;
        self.len += 1;
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct StackBuf {
    bytes: [u8; 64],
    len: usize,
}

impl StackBuf {
    pub(crate) fn new() -> Self {
        Self {
            bytes: [0; 64],
            len: 0,
        }
    }

    #[inline]
    pub(crate) fn push(&mut self, b: u8) {
        if self.len < self.bytes.len() {
            self.bytes[self.len] = b;
            self.len += 1;
        }
    }

    #[inline]
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[inline]
fn is_vowel(b: u8) -> bool {
    matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}

pub(crate) fn ascii_letters_lower(input: &str) -> StackBuf {
    let mut out = StackBuf::new();
    for b in input.bytes() {
        if b.is_ascii_alphabetic() {
            out.push(b.to_ascii_lowercase());
        }
    }
    out
}

pub(crate) fn phonetic_code(letters: &[u8], fold_voicing: bool) -> PhoneticCode {
    let mut code = PhoneticCode {
        bytes: [0; 16],
        len: 0,
    };
    let n = letters.len();
    if n == 0 {
        return code;
    }

    if is_vowel(letters[0]) {
        code.push(b'A');
    }

    let mut i = 0;
    if n >= 2 {
        match (letters[0], letters[1]) {
            (b'k', b'n') | (b'g', b'n') | (b'p', b'n') | (b'p', b's') | (b'w', b'r') => {
                i = 1;
            }
            _ => {}
        }
    }

    while i < n {
        let cur = letters[i];
        let next = letters.get(i + 1).copied();
        let next2 = letters.get(i + 2).copied();

        if cur == b'g' && next == Some(b'h') {
            if i == 0 || !is_vowel(letters[i - 1]) {
                code.push(if fold_voicing { b'K' } else { b'G' });
            }
            i += 2;
            continue;
        }
        if cur == b'p' && next == Some(b'h') {
            code.push(b'F');
            i += 2;
            continue;
        }
        if cur == b'c' && next == Some(b'k') {
            code.push(b'K');
            i += 2;
            continue;
        }
        if cur == b'q' && next == Some(b'u') {
            code.push(b'K');
            code.push(b'W');
            i += 2;
            continue;
        }
        if cur == b's' && next == Some(b'c') && next2 == Some(b'h') {
            code.push(b'S');
            code.push(b'K');
            i += 3;
            continue;
        }
        if cur == b's' && next == Some(b'h') {
            code.push(b'X');
            i += 2;
            continue;
        }
        if cur == b't' && next == Some(b'c') && next2 == Some(b'h') {
            code.push(b'X');
            i += 3;
            continue;
        }
        if cur == b'c' && next == Some(b'h') {
            code.push(b'X');
            i += 2;
            continue;
        }
        if cur == b't' && next == Some(b'h') {
            code.push(b'T');
            i += 2;
            continue;
        }
        if cur == b'w' && next == Some(b'h') {
            code.push(b'W');
            i += 2;
            continue;
        }
        if cur == b'd' && next == Some(b'g') && matches!(next2, Some(b'e' | b'i' | b'y')) {
            code.push(b'J');
            i += 2;
            continue;
        }

        match cur {
            b'a' | b'e' | b'i' | b'o' | b'u' | b'y' | b'h' => {}
            b'b' => {
                if !(i == n - 1 && i > 0 && letters[i - 1] == b'm') {
                    code.push(if fold_voicing { b'P' } else { b'B' });
                }
            }
            b'p' => code.push(b'P'),
            b'c' => {
                if matches!(next, Some(b'e' | b'i' | b'y')) {
                    code.push(b'S');
                } else {
                    code.push(b'K');
                }
            }
            b'd' => code.push(if fold_voicing { b'T' } else { b'D' }),
            b't' => code.push(b'T'),
            b'f' => code.push(b'F'),
            b'v' => code.push(if fold_voicing { b'F' } else { b'V' }),
            b'g' => code.push(if fold_voicing { b'K' } else { b'G' }),
            b'k' | b'q' => code.push(b'K'),
            b'j' => code.push(b'J'),
            b'l' => code.push(b'L'),
            b'm' => code.push(b'M'),
            b'n' => code.push(b'N'),
            b'r' => code.push(b'R'),
            b's' => code.push(b'S'),
            b'z' => code.push(if fold_voicing { b'S' } else { b'Z' }),
            b'w' => {
                if matches!(next, Some(v) if is_vowel(v)) {
                    code.push(b'W');
                }
            }
            b'x' => {
                code.push(b'K');
                code.push(b'S');
            }
            _ => {}
        }
        i += 1;
    }

    if let Some(&last) = letters.last()
        && matches!(last, b'a' | b'i' | b'o' | b'u' | b'y')
        && n >= 3
    {
        code.push(last.to_ascii_uppercase());
    }

    code
}

pub(crate) fn normalize_spelling(letters: &[u8]) -> StackBuf {
    let mut out = StackBuf::new();
    let n = letters.len();
    let mut i = 0;

    if n >= 2 {
        match (letters[0], letters[1]) {
            (b'k', b'n') | (b'w', b'r') | (b'p', b's') => {
                i = 1;
            }
            _ => {}
        }
    }

    while i < n {
        let cur = letters[i];
        let next = letters.get(i + 1).copied();
        let next2 = letters.get(i + 2).copied();

        let emitted = if cur == b'i' && next == Some(b'g') && next2 == Some(b'h') {
            i += 3;
            Some(b'i')
        } else if cur == b'p' && next == Some(b'h') {
            i += 2;
            Some(b'f')
        } else if cur == b'c' && next == Some(b'k') {
            i += 2;
            Some(b'k')
        } else if cur == b'c' {
            i += 1;
            if matches!(next, Some(b'e' | b'i' | b'y')) {
                Some(b's')
            } else {
                Some(b'k')
            }
        } else {
            i += 1;
            Some(cur)
        };

        if let Some(b) = emitted
            && out.as_bytes().last().copied() != Some(b)
        {
            out.push(b);
        }
    }

    out
}

pub(crate) fn damerau_levenshtein(a: &[u8], b: &[u8]) -> usize {
    let m = a.len();
    let n = b.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    if m >= 64 || n >= 64 {
        return m.abs_diff(n) + 16;
    }

    let mut prev2 = [0u8; 65];
    let mut prev1 = [0u8; 65];
    let mut curr = [0u8; 65];

    for (j, slot) in prev1.iter_mut().enumerate().take(n + 1) {
        *slot = j as u8;
    }

    for i in 1..=m {
        curr[0] = i as u8;
        for j in 1..=n {
            let cost = u8::from(a[i - 1] != b[j - 1]);
            let mut best = (prev1[j] + 1).min(curr[j - 1] + 1).min(prev1[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(prev2[j - 2] + 1);
            }
            curr[j] = best;
        }
        prev2[..=n].copy_from_slice(&prev1[..=n]);
        prev1[..=n].copy_from_slice(&curr[..=n]);
    }

    usize::from(prev1[n])
}

pub(crate) use crate::common_words::is_common_english_word;
