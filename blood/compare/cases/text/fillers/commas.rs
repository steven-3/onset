use crate::table::Module;

use open_text::fillers::commas::{clash, is_auxiliary};

pub fn cases(module: &mut Module) {
    let words = crate::text_fillers::words(module);
    module.case("is_auxiliary", words, |word| is_auxiliary(word));
    // The few words the rule reads, each beside each other one.
    let mut inputs = crate::text_fillers::beside(module, 400_000);
    let first = [
        "when", "if", "is", "was", "it's", "i'm", "they're", "that's", "i'll", "to", "the", "being",
        "without", "be", "have", "wants", "you", "we", "we've", "go",
    ];
    let next = [
        "with", "that's", "do", "is", "can", "how", "who", "it", "you", "i", "we", "maybe", "also",
        "really", "truly", "only", "in", "and", "go",
    ];
    let after = ["i", "it", "that", "there", "been", "is", "the", "you", ""];
    for word in first {
        for next in next {
            inputs.extend(after.map(|after| crate::text_fillers::Beside {
                word: word.to_owned(),
                next: next.to_owned(),
                after: after.to_owned(),
            }));
        }
    }
    module.case("clash", inputs, |i| clash(&i.word, &i.next, &i.after));
}
