use crate::table::Module;

use open_text::accept::tidy::{capitalized, split_sentences};

pub fn cases(module: &mut Module) {
    let mut texts = module.texts();
    let mut random = module.random();
    for at in 0..texts.len() {
        let lines: Vec<String> = texts[at]
            .split_inclusive(". ")
            .map(|part| format!("{}{part}", random.pick(&["", "", "\n", "\n- ", "\n3. ", "  "])))
            .collect();
        texts.push(lines.concat());
    }
    module.case("split_sentences", texts.iter().cloned(), |text| {
        let sentences = split_sentences(text);
        sentences
            .iter()
            .map(|s| [s.marker, s.text, s.gap].map(str::to_owned))
            .collect::<Vec<_>>()
    });
    let tails = texts.iter().flat_map(|text| {
        let from = text.match_indices(' ').take(12);
        from.map(|(at, _)| text[at + 1..].to_owned()).collect::<Vec<_>>()
    });
    module.case("capitalized", tails, |text| capitalized(text));
}
