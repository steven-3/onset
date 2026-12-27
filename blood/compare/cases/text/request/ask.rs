use crate::table::Module;
use crate::text_request_words::said;

use open_text::prompt_instructions;
use open_text::request::ask::{is_item, is_lettered, item_text};

pub fn cases(module: &mut Module) {
    module.case("prompt_instructions", [false, true], |leads| prompt_instructions(*leads));
    let mut random = module.random();
    let marks = ["- ", "* ", "• ", "A. ", "É. ", "2. ", "12) ", "3.", "1) ", "  - ", "-", "a. ", "4 ", ""];
    let texts: Vec<String> = said(module, 4_000).iter().map(|text| format!("{}{text}", random.pick(&marks))).collect();
    module.case("item_text", texts.iter().cloned(), |text| item_text(text).to_owned());
    module.case("is_item", texts.iter().cloned(), |text| is_item(text));
    module.case("is_lettered", texts, |text| is_lettered(text));
}
