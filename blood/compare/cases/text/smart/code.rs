use crate::table::Module;

use open_text::smart::code::{is_code, keeps_its_case};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Word {
    word: String,
    rest: String,
}

pub fn cases(module: &mut Module) {
    let texts = module.texts();
    let mut words: Vec<String> = texts
        .iter()
        .flat_map(|text| text.split_whitespace().map(str::to_owned))
        .collect();
    let mut random = module.random();
    let parts = module.some_texts(200);
    for _ in 0..60_000 {
        let mut word = String::new();
        for _ in 0..1 + random.below(4) {
            word.push_str(random.pick(&["", "", ".", "-", "/", "@", "_", "~", "$", "..", "localhost:", "é"]));
            let part = random.pick(&parts).split(' ').next().unwrap_or_default();
            word.push_str(part);
        }
        words.push(word);
    }
    words.sort_unstable();
    words.dedup();
    module.case("is_code", words.iter().cloned(), |word| is_code(word));
    let literals = module.literals().to_vec();
    let programs = ["cargo", "docker", "gh", "git", "yarn", "npm", "Git"];
    let said = programs.iter().flat_map(|program| {
        literals.iter().flat_map(move |word| {
            [word.clone(), format!(" {}., x", word.to_uppercase())].map(|rest| Word {
                word: (*program).to_owned(),
                rest,
            })
        })
    });
    let alone = words.iter().map(|word| Word {
        word: word.clone(),
        rest: String::new(),
    });
    module.case("keeps_its_case", alone.chain(said), |input| {
        keeps_its_case(&input.word, &input.rest)
    });
}
