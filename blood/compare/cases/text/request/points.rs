use crate::table::Module;
use crate::text_request_words::said;

use open_text::request::lines::lines;
use open_text::request::points::{
    in_a_row, opens_a_point, opens_with_a_thing, ordinal, points, points_back, wants_something_made,
};

pub fn cases(module: &mut Module) {
    let texts = said(module, 20_000);
    // Both sides make the lines of the text first.
    module.case("points", texts.iter().cloned(), |text| points(&lines(text)));
    module.case("in_a_row", texts.iter().cloned(), |text| in_a_row(&lines(text)));
    module.case("wants_something_made", texts.iter().cloned(), |text| {
        lines(text).iter().map(wants_something_made).collect::<Vec<_>>()
    });
    module.case("ordinal", texts.iter().cloned(), |text| ordinal(text));
    module.case("opens_a_point", texts.iter().cloned(), |text| opens_a_point(text));
    module.case("opens_with_a_thing", texts.iter().cloned(), |text| opens_with_a_thing(text));
    module.case("points_back", texts, |text| points_back(text));
}
