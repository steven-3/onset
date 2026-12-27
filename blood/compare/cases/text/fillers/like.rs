use crate::table::Module;

use open_text::fillers::like::{is_plain_verb, names_what_it_takes};

pub fn cases(module: &mut Module) {
    let mut words = crate::text_fillers::words(module);
    words.extend(crate::text_learn_ordinary::words(module));
    module.case("is_plain_verb", words.iter().cloned(), |word| {
        is_plain_verb(word)
    });
    module.case("names_what_it_takes", words, |word| {
        names_what_it_takes(word)
    });
}
