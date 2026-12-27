use crate::table::Module;

use open_text::learn::judge::{is_calendar_word, said_apart};

pub fn cases(module: &mut Module) {
    let mut words = crate::text_learn_ordinary::words(module);
    module.case("is_calendar_word", words.iter().cloned(), |word| {
        is_calendar_word(word)
    });
    words.extend(module.texts());
    words.extend(["NoteSector", "éÉa", "iOS 18", "aBCd"].map(str::to_owned));
    module.case("said_apart", words, |term| said_apart(term));
}
