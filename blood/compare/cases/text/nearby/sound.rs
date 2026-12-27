use crate::table::Module;

use open_text::nearby::sound::{
    DISTANCES, Phone, is_number_word, number_words, of_word, spelled_out,
};

/// Every sound with the letter that stands for it in the Blood, in the order of the Rust.
const LETTERS: &str = "iIeEaAOoUu@YWQRpbtdkgfvTszSCJmnNlrwyh";

pub fn letters(sounds: &[Phone]) -> String {
    sounds
        .iter()
        .map(|&sound| char::from(LETTERS.as_bytes()[sound as usize]))
        .collect()
}

pub fn cases(module: &mut Module) {
    let numbers = (0..1_100).flat_map(|n| [format!("{n}"), format!("{n:02}"), format!("0{n}")]);
    let others = ["", "a", "1a", "4.5", "é1", "00", "-1"].map(str::to_owned);
    module.case("number_words", numbers.chain(others), |number| {
        number_words(number)
    });

    let mut words: Vec<String> =
        include_str!("../../../../../crates/inflect-text/data/everyday_words.txt")
            .lines()
            .chain(
                include_str!("../../../../../crates/inflect-text/data/peoples_names.txt").lines(),
            )
            .map(str::to_owned)
            .collect();
    words.extend(module.some_texts(20_000));
    let mut random = module.random();
    // Letters by chance, where the rules for single ones meet those for several.
    for _ in 0..60_000 {
        let letters = b"aeiouyaeiouybcdfghjklmnpqrstvwxzghrchst";
        words.push(
            (0..1 + random.below(8))
                .map(|_| char::from(*random.pick(letters)))
                .collect(),
        );
    }
    module.case("of_word", words.iter().cloned(), |word| {
        letters(&of_word(word))
    });
    module.case("is_number_word", words.iter().cloned(), |word| {
        is_number_word(word)
    });
    module.case("spelled_out", words, |word| letters(&spelled_out(word)));

    // The bits of every distance.
    let all: Vec<(usize, usize)> = (0..LETTERS.len())
        .flat_map(|a| (0..LETTERS.len()).map(move |b| (a, b)))
        .collect();
    let bytes = LETTERS.as_bytes();
    module.case(
        "distance",
        all.into_iter().map(|(a, b)| [bytes[a], bytes[b]]),
        |&[a, b]| {
            let at = |letter: u8| LETTERS.find(char::from(letter)).unwrap();
            f64::from(DISTANCES[at(a)][at(b)])
        },
    );
}
