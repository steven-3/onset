use crate::table::Module;

use open_text::smart::english::{
    is_foreign_word, is_spoken_english_word, looks_english, looks_foreign,
};

/// Texts, and short mixes of their words and the words of the lists, where one word decides.
pub fn mixed(module: &Module) -> Vec<String> {
    let mut texts = module.texts();
    let words: Vec<String> = module
        .some_texts(500)
        .iter()
        .flat_map(|text| text.split_whitespace().map(str::to_owned))
        .collect();
    let mut random = module.random();
    for _ in 0..60_000 {
        let some: Vec<String> = (0..1 + random.below(6))
            .map(|_| {
                let word = random.pick(&words).clone();
                match random.below(12) {
                    0 => word.to_uppercase(),
                    1 => format!("{word}'s"),
                    2 => format!("“{word}’s,”"),
                    3 => format!("{word}."),
                    _ => word,
                }
            })
            .collect();
        texts.push(some.join(" "));
    }
    texts
}

pub fn cases(module: &mut Module) {
    let texts = mixed(module);
    module.case("looks_english", texts.iter().cloned(), |text| {
        looks_english(text)
    });
    module.case("looks_foreign", texts, |text| looks_foreign(text));
    let words = crate::text_learn_ordinary::words(module);
    module.case("is_foreign_word", words.iter().cloned(), |word| {
        is_foreign_word(word)
    });
    module.case("is_spoken_english_word", words, |word| {
        is_spoken_english_word(word)
    });
}
