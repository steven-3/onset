use crate::table::Module;

use open_text::learn::teach::edge_of;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Within {
    phrase: String,
    word: String,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut inputs = Vec::new();
    for text in module.some_texts(10_000) {
        let words: Vec<&str> = text.split(' ').collect();
        let from = random.below(words.len());
        let phrase = words[from..(from + 1 + random.below(4)).min(words.len())].join(" ");
        let word = match random.below(4) {
            0 => words[from].to_owned(),
            1 => words[from].to_uppercase(),
            2 => phrase.split(' ').next_back().unwrap().to_lowercase(),
            _ => phrase.chars().skip(random.below(6)).collect(),
        };
        inputs.push(Within { phrase, word });
    }
    module.case("edge_of", inputs, |i| {
        edge_of(&i.phrase, &i.word).map(|(before, behind)| [before.to_owned(), behind.to_owned()])
    });
}
