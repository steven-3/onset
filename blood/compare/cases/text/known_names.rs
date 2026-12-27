use crate::table::Module;

use open_text::known_names::leads_to_a_place;

pub fn cases(module: &mut Module) {
    let words = module.some_texts(5_000).into_iter().flat_map(|text| {
        let words = text.split(' ').map(str::to_owned);
        words
            .flat_map(|word| [word.to_uppercase(), word])
            .collect::<Vec<_>>()
    });
    module.case("leads_to_a_place", words, |word| leads_to_a_place(word));
}
