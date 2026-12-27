use crate::table::Module;
use open_text::common_words::is_common_english_word;

pub fn cases(module: &mut Module) {
    let words = crate::text_learn_ordinary::words(module);
    module.case("is_common_english_word", words, |word| {
        is_common_english_word(word)
    });
}
