use crate::table::Module;
use crate::text_accept::edits;

use open_text::accept::mail::{changes_who, loses_a_word, with_contractions_of, with_quotes_of};

/// The words a short form stands for, which an edit writes out.
const LONG: &[(&str, &str)] = &[
    ("I'm", "I am"),
    ("I've", "I have"),
    ("it's", "it is"),
    ("don't", "do not"),
    ("can't", "can not"),
    ("we'll", "we will"),
    ("they’re", "they are"),
    ("she'd", "she would"),
];

pub fn cases(module: &mut Module) {
    let mut edits = edits(module, 30_000);
    let mut random = module.random();
    for edit in &mut edits {
        if random.one_in(3) {
            let (short, long) = random.pick(LONG);
            let place = random.pick(&["the", "a", "to", "I", "is"]);
            edit.raw = format!(" {} ", edit.raw).replace(&format!(" {place} "), &format!(" {place} {short} "));
            edit.wrote = format!(" {} ", edit.wrote).replace(&format!(" {place} "), &format!(" {place} {long}, "));
        }
        if random.one_in(4) {
            let mark = random.pick(&["\"", "“", "”"]);
            edit.raw = format!("{mark}{}{mark}", edit.raw);
        }
    }
    module.case("loses_a_word", edits.iter().cloned(), |edit| loses_a_word(&edit.raw, &edit.wrote));
    module.case("with_quotes_of", edits.iter().cloned(), |edit| with_quotes_of(&edit.raw, &edit.wrote));
    module.case("changes_who", edits.iter().cloned(), |edit| changes_who(&edit.raw, &edit.wrote));
    module.case("with_contractions_of", edits, |edit| with_contractions_of(&edit.raw, &edit.wrote));
}
