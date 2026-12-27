use crate::table::Module;

use open_text::Formatting;
use open_text::smart::for_text;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Tag {
    smart: bool,
    language: Option<String>,
}

fn name(formatting: Formatting) -> &'static str {
    match formatting {
        Formatting::Foreign => "foreign",
        Formatting::Plain => "plain",
        Formatting::Smart => "smart",
    }
}

pub fn cases(module: &mut Module) {
    let tags = ["", "e", "en", "EN-us", "eng", "de", "é", "xé", "zh-Hans"];
    let tags = tags.iter().map(|tag| Some((*tag).to_owned()));
    let tags = tags.chain([None]).flat_map(|language| {
        [true, false].map(|smart| Tag {
            smart,
            language: language.clone(),
        })
    });
    module.case("for_language", tags, |tag| {
        name(Formatting::for_language(tag.smart, tag.language.as_deref()))
    });
    module.case("for_text", module.some_texts(2_000), |text| {
        [Formatting::Foreign, Formatting::Plain, Formatting::Smart]
            .map(|formatting| name(for_text(text, formatting)))
    });
}
