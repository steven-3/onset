use crate::table::Module;
use crate::text_accept::{Edit, edits};
use crate::text_accept_cuts::talked;
use crate::texts;

use open_text::pieces::{fit_between, pieces};

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let edits: Vec<Edit> = edits(module, 20_000).into_iter().chain(talked(module, 5_000)).collect();
    // Dictations of many sentences, with and without marks.
    let short: Vec<String> = texts::fixtures().into_iter().filter(|text| text.contains(' ') && text.len() < 400).collect();
    let long = (0..15_000).map(|_| {
        let mark = *random.pick(&[" ", " ", ", ", "\n", "  "]);
        let parts: Vec<String> = (0..2 + random.below(9))
            .map(|_| {
                let text = random.pick(&short);
                if random.one_in(3) { text.replace(['.', '?'], if random.one_in(2) { "," } else { "" }) } else { text.clone() }
            })
            .collect();
        parts.join(mark)
    });
    let mut all: Vec<String> = module.texts();
    all.extend(long);
    module.case("pieces", all, |text| {
        pieces(text).iter().map(|piece| [piece.text.to_owned(), piece.gap.to_owned()]).collect::<Vec<_>>()
    });
    // Pieces that were cut in the middle of a sentence too.
    let mut between = edits.clone();
    between.extend(edits.into_iter().map(|edit| Edit {
        raw: format!("{}{}", edit.raw.to_lowercase(), random.pick(&[",", "", "?", ".", "…", ":", "\"", " "])),
        wrote: edit.wrote,
    }));
    module.case("fit_between", between, |edit| fit_between(&edit.raw, &edit.wrote));
}
