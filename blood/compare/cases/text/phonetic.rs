use crate::table::Module;
use open_text::phonetic::{ascii_letters_lower, damerau_levenshtein, normalize_spelling, phonetic_code};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Code {
    letters: Vec<u8>,
    fold: bool,
}

#[derive(Serialize, Deserialize)]
struct Pair {
    a: Vec<u8>,
    b: Vec<u8>,
}

/// Only ASCII ever gets here, and only that is written on the other side.
fn text_of(letters: &[u8]) -> String {
    letters
        .iter()
        .filter(|b| b.is_ascii())
        .map(|&b| char::from(b))
        .collect()
}

/// The dictionary, then made-up words of the letters the rules look at, then any bytes at all.
fn words(module: &Module) -> Vec<Vec<u8>> {
    let dictionary = std::fs::read_to_string("/usr/share/dict/words").expect("a word list");
    let mut words: Vec<Vec<u8>> = dictionary
        .lines()
        .map(|line| ascii_letters_lower(line).as_bytes().to_vec())
        .collect();
    let mut random = module.random();
    for made in 0..1_200_000 {
        let len = random.below(70);
        words.push(
            (0..len)
                .map(|_| {
                    if made < 1_000_000 {
                        *random.pick(b"aeiouyhkngpswrctdqxzbmvfjl")
                    } else {
                        random.below(255) as u8 + 1
                    }
                })
                .collect(),
        );
    }
    words
}

pub fn cases(module: &mut Module) {
    module.case("letters", module.texts(), |text| {
        text_of(ascii_letters_lower(text).as_bytes())
    });
    let words = words(module);
    let codes = words.iter().flat_map(|letters| {
        [true, false].map(|fold| Code {
            letters: letters.clone(),
            fold,
        })
    });
    module.case("code", codes, |code| {
        text_of(phonetic_code(&code.letters, code.fold).as_bytes())
    });
    module.case("normalize", words.iter().cloned(), |letters| {
        text_of(normalize_spelling(letters).as_bytes())
    });
    let pairs = words.iter().enumerate().map(|(at, a)| Pair {
        a: a.clone(),
        b: words[(at * 7919 + 1) % words.len()].clone(),
    });
    module.case("distance", pairs, |pair| {
        damerau_levenshtein(&pair.a, &pair.b)
    });
}
