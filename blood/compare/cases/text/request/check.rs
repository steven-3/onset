use crate::table::Module;
use crate::text_accept::edits;
use crate::text_request_words::said;

use open_text::request::check::{
    asks, is_all_in, is_all_of_it, is_said_again, names_something, opens_with_a_pronoun, rules_out,
};

pub fn cases(module: &mut Module) {
    let texts = said(module, 20_000);
    module.case("asks", texts.iter().cloned(), |text| asks(text));
    module.case("rules_out", texts.iter().cloned(), |text| rules_out(text));
    module.case("names_something", texts.iter().cloned(), |text| names_something(text));
    module.case("opens_with_a_pronoun", texts.iter().cloned(), |text| opens_with_a_pronoun(text));
    module.case("is_all_of_it", texts, |text| is_all_of_it(text));
    let edits = edits(module, 20_000);
    module.case("is_said_again", edits.iter().cloned(), |edit| is_said_again(&edit.raw, &edit.wrote));
    module.case("is_all_in", edits, |edit| is_all_in(&edit.raw, &edit.wrote));
}
