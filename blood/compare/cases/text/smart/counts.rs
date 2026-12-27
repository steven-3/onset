use crate::table::Module;
use crate::text_smart_numbers::number_texts;

use open_text::smart::counts::{
    Figures, counts_no_name, counts_something, follows_label, is_figure, is_plural, is_unit,
    range_around, starts_sentence,
};
use open_text::smart::numbers::small_cardinal;
use open_text::smart::words::split;
use serde::Serialize;

#[derive(Serialize)]
struct Read {
    figure: Option<[bool; 4]>,
    range: Option<usize>,
    starts: bool,
    label: bool,
    plural: bool,
    unit: bool,
    counts: bool,
    no_name: bool,
}

pub fn cases(module: &mut Module) {
    let texts = number_texts(module, 120_000);
    module.case("read", texts, |text| {
        let words = split(text);
        (0..words.len())
            .map(|i| Read {
                figure: small_cardinal(&words[i]).map(|value| {
                    [
                        is_figure(&words, i, value, Figures::Formal, false),
                        is_figure(&words, i, value, Figures::Plain, false),
                        is_figure(&words, i, value, Figures::Terse, false),
                        is_figure(&words, i, value, Figures::Terse, true),
                    ]
                }),
                range: range_around(&words, i).map(|range| range.from),
                starts: starts_sentence(&words, i),
                label: follows_label(&words, i),
                plural: is_plural(&words[i]),
                unit: is_unit(&words[i]),
                counts: i > 0 && counts_something(&words, i),
                no_name: i > 0 && counts_no_name(&words, i),
            })
            .collect::<Vec<_>>()
    });
}
