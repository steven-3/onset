use crate::table::Module;

use open_text::casual::is_abbreviation;

pub fn cases(module: &mut Module) {
    let words = module.some_texts(5_000).into_iter().flat_map(|text| {
        text.split_whitespace()
            .flat_map(|word| {
                let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
                [word.to_owned(), bare.to_owned(), bare.to_uppercase()]
            })
            .collect::<Vec<_>>()
    });
    let mut random = module.random();
    let dotted = (0..20_000).map(|_| {
        (0..random.below(7))
            .map(|_| *random.pick(&["a", "P", ".", ".", "é", "1", "李"]))
            .collect::<String>()
    });
    let words = words.chain(dotted).collect::<Vec<_>>();
    module.case("is_abbreviation", words, |word| is_abbreviation(word));
}
