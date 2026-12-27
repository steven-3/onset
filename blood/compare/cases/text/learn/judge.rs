use crate::table::Module;
use crate::text_learn::{correction, edits};

use open_text::learn::judge::{is_calendar_word, judge, said_apart, words};
use serde::Serialize;

#[derive(Serialize)]
struct Word {
    text: String,
    start: usize,
    end: usize,
    starts_sentence: bool,
}

pub fn cases(module: &mut Module) {
    let mut some = crate::text_learn_ordinary::words(module);
    module.case("is_calendar_word", some.iter().cloned(), |word| {
        is_calendar_word(word)
    });
    some.extend(module.texts());
    some.extend(["NoteSector", "éÉa", "iOS 18", "aBCd"].map(str::to_owned));
    module.case("said_apart", some, |term| said_apart(term));
    let mut random = module.random();
    let edits = edits(60_000, &mut random);
    let mut texts = module.texts();
    texts.extend(edits.iter().map(|edit| edit.edited.clone()));
    texts.extend(
        [
            "Ask Dr. Marlow. \"Mark\" said: yes!\n\nMrs. Kay",
            "... \u{fffc}Name’s, 'tis",
        ]
        .map(str::to_owned),
    );
    module.case("words", texts, |text| {
        let found = words(text).into_iter().map(|w| Word {
            text: w.text,
            start: w.start,
            end: w.end,
            starts_sentence: w.starts_sentence,
        });
        found.collect::<Vec<_>>()
    });
    module.case("judge", edits, |edit| {
        judge(&words(&edit.heard), &words(&edit.meant), &edit.inserted).map(correction)
    });
}
