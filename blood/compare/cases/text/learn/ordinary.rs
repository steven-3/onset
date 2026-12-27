use crate::table::Module;
use open_text::learn::ordinary::{
    is_everyday, is_function_word, is_known_name, is_ordinary, is_ordinary_phrase,
    is_somebodys_name, plain_words,
};

/// Words of the texts and of the four lists as they are, with an ending, cut short, changed by a
/// letter and in capitals, for whatever takes one word.
pub fn words(module: &Module) -> Vec<String> {
    let lists = concat!(
        include_str!("../../../../../crates/inflect-text/data/ordinary_words.txt"),
        include_str!("../../../../../crates/inflect-text/data/known_names.txt"),
        include_str!("../../../../../crates/inflect-text/data/peoples_names.txt"),
        include_str!("../../../../../crates/inflect-text/src/common_words.rs"),
    );
    let mut words: Vec<String> = lists
        .split(|c: char| c.is_whitespace() || c == '"')
        .map(str::to_owned)
        .collect();
    for text in module.some_texts(2_000) {
        words.extend(text.split_whitespace().map(str::to_owned));
    }
    const ENDINGS: &[&str] = &[
        "s", "es", "ies", "ed", "ing", "ly", "ily", "ness", "iness", "'s", "e", "é", "\n",
    ];
    let mut random = module.random();
    for at in 0..words.len() {
        let word = words[at].clone();
        words.push(match random.below(4) {
            0 => word.to_uppercase(),
            1 => word.chars().skip(1).collect(),
            _ => {
                let cut = word.trim_end_matches(['e', 'y', 's']);
                format!("{cut}{}", random.pick(ENDINGS))
            }
        });
    }
    words.push(String::new());
    words.sort_unstable();
    words.dedup();
    words
}

pub fn cases(module: &mut Module) {
    let words = words(module);
    module.case("is_ordinary", words.iter().cloned(), |word| is_ordinary(word));
    module.case("is_everyday", words.iter().cloned(), |word| is_everyday(word));
    module.case("is_known_name", words.iter().cloned(), |word| {
        is_known_name(word)
    });
    module.case("is_somebodys_name", words.iter().cloned(), |word| {
        is_somebodys_name(word)
    });
    module.case("is_function_word", words, |word| is_function_word(word));
    let texts = module.texts();
    module.case("plain_words", texts.iter().cloned(), |text| {
        plain_words(text)
    });
    let phrases = texts.iter().flat_map(|text| {
        let words: Vec<&str> = text.split(' ').take(12).collect();
        (1..=3)
            .flat_map(|n| words.windows(n).map(|some| some.join(" ")))
            .collect::<Vec<_>>()
    });
    module.case("is_ordinary_phrase", phrases, |phrase| {
        is_ordinary_phrase(phrase)
    });
}
