use crate::table::Module;

use open_text::fillers::commas::{clash, is_auxiliary, joins_with_a_comma};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Cut {
    left: String,
    right: String,
    before: bool,
    after: bool,
}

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
    // Every dictation of the tests, with a stretch of up to three words cut at every place.
    let mut cuts = Vec::new();
    let mut random = module.random();
    for text in crate::text_fillers::dictations(module, 4_000) {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.len() > 60 {
            continue;
        }
        for _ in 0..words.len().min(6) {
            let at = random.below(words.len() + 1);
            let to = (at + random.below(4)).min(words.len());
            cuts.push(Cut {
                left: words[..at].join(" "),
                right: words[to..].join(" "),
                before: random.one_in(2),
                after: random.one_in(2),
            });
        }
    }
    module.case("joins_with_a_comma", cuts, |i| {
        joins_with_a_comma(&i.left, &i.right, i.before, i.after)
    });
}
