//! Gives the Rust modules and their Blood ports the same input and fails on the first kind of
//! difference. The Rust side is the file the app is built from, not a copy.

#[allow(dead_code, unused_imports)]
#[path = "../../../crates/inflect-text/src/phonetic.rs"]
mod phonetic;

/// `phonetic.rs` passes this on, and nothing here calls it.
mod common_words {
    pub(crate) fn is_common_english_word(_: &str) -> bool {
        false
    }
}

use phonetic::{ascii_letters_lower, damerau_levenshtein, normalize_spelling, phonetic_code};
use std::hint::black_box;
use std::process::ExitCode;
use std::time::Instant;

unsafe extern "C" {
    fn onset_phonetic_code(
        letters: *const u8,
        len: usize,
        fold: bool,
        out: *mut u8,
        cap: usize,
    ) -> u64;
    fn onset_phonetic_normalize(letters: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn onset_phonetic_distance(a: *const u8, a_len: usize, b: *const u8, b_len: usize) -> u64;
}

fn blood_code(letters: &[u8], fold: bool) -> ([u8; 16], usize) {
    let mut out = [0; 16];
    let len =
        unsafe { onset_phonetic_code(letters.as_ptr(), letters.len(), fold, out.as_mut_ptr(), 16) };
    (out, len as usize)
}

fn blood_normalize(letters: &[u8]) -> ([u8; 64], usize) {
    let mut out = [0; 64];
    let len =
        unsafe { onset_phonetic_normalize(letters.as_ptr(), letters.len(), out.as_mut_ptr(), 64) };
    (out, len as usize)
}

fn blood_distance(a: &[u8], b: &[u8]) -> usize {
    unsafe { onset_phonetic_distance(a.as_ptr(), a.len(), b.as_ptr(), b.len()) as usize }
}

/// The dictionary, then made-up words of the letters the rules look at, then any bytes at all.
fn words() -> (Vec<Vec<u8>>, usize) {
    let dictionary = std::fs::read_to_string("/usr/share/dict/words").expect("a word list");
    let mut words: Vec<Vec<u8>> = dictionary
        .lines()
        .map(|line| ascii_letters_lower(line).as_bytes().to_vec())
        .collect();
    let real = words.len();
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let letters = b"aeiouyhkngpswrctdqxzbmvfjl";
    for made in 0..1_200_000 {
        let len = next() % 70;
        words.push(
            (0..len)
                .map(|_| {
                    if made < 1_000_000 {
                        letters[(next() % 26) as usize]
                    } else {
                        (next() % 255 + 1) as u8
                    }
                })
                .collect(),
        );
    }
    (words, real)
}

fn time(name: &str, words: &[Vec<u8>], work: impl Fn(&[u8])) {
    let mut runs: Vec<f64> = (0..15)
        .map(|_| {
            let started = Instant::now();
            words.iter().for_each(|word| work(black_box(word)));
            started.elapsed().as_secs_f64() * 1e9 / words.len() as f64
        })
        .collect();
    runs.sort_by(f64::total_cmp);
    println!("{name:<16} {:>6.1} ns a word", runs[runs.len() / 2]);
}

fn main() -> ExitCode {
    let (words, real) = words();
    let (mut checks, mut wrong) = (0_u64, 0_u64);
    let mut check = |what: &str, word: &[u8], same: bool| {
        checks += 1;
        if !same {
            wrong += 1;
            if wrong <= 10 {
                eprintln!("{what} differs for {:?}", String::from_utf8_lossy(word));
            }
        }
    };
    for (at, word) in words.iter().enumerate() {
        for fold in [true, false] {
            let (out, len) = blood_code(word, fold);
            check(
                "code",
                word,
                phonetic_code(word, fold).as_bytes() == &out[..len],
            );
        }
        let (out, len) = blood_normalize(word);
        check(
            "normalize",
            word,
            normalize_spelling(word).as_bytes() == &out[..len],
        );
        let other = &words[(at * 7919 + 1) % words.len()];
        check(
            "distance",
            word,
            damerau_levenshtein(word, other) == blood_distance(word, other),
        );
    }
    println!("{checks} comparisons, {wrong} differences");

    let real = &words[..real];
    time("code, Rust", real, |w| {
        black_box(phonetic_code(w, true));
    });
    time("code, Blood", real, |w| {
        black_box(blood_code(w, true));
    });
    time("distance, Rust", real, |w| {
        black_box(damerau_levenshtein(w, black_box(b"kaitlyn")));
    });
    time("distance, Blood", real, |w| {
        black_box(blood_distance(w, black_box(b"kaitlyn")));
    });
    if wrong == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
