use crate::table::Module;

use open_text::smart::{spelled_words, spelling::respell};
use serde::Serialize;

#[derive(Serialize)]
struct Pair {
    heard: String,
    replacement: String,
}

#[derive(Serialize)]
struct Seen {
    pairs: Vec<Pair>,
    text: String,
    words: Vec<String>,
}

fn pairs(found: Vec<(String, String)>) -> Vec<Pair> {
    found
        .into_iter()
        .map(|(heard, replacement)| Pair { heard, replacement })
        .collect()
}

/// A word, words around it, and its letters in one of the ways people and recognizers write them.
fn spelled(module: &Module) -> Vec<String> {
    const LETTERS: [&str; 26] = [
        "ay", "bee", "see", "dee", "ee", "eff", "gee", "aitch", "eye", "jay", "kay", "ell", "em",
        "en", "oh", "pee", "cue", "ar", "ess", "tee", "you", "vee", "x", "ex", "why", "zed",
    ];
    const WORDS: &[&str] = &[
        "Caitlin", "Jon", "comma", "cash", "see", "seek", "Post Hog", "the", "Kate", "Steven", "a",
        "sean", "Mari Anne", "quay", "ab", "of Jean", "no one here",
    ];
    const BETWEEN: &[&str] = &[
        " ", " ", ", ", ". ", " spelled ", ", spelled ", " that's ", " that is ", ", that is, ",
        "? it's ", " um ", "; ", " (",
    ];
    const JOINS: &[&str] = &[" ", " ", "-", ", ", ". ", "; ", "."];
    const AFTER: &[&str] = &[
        "", ".", ",", ", I need him.", " I need him", " to call me", ". To call me", " you can", "?",
        " files", ") and", ", in the title",
    ];
    let mut random = module.random();
    (0..60_000)
        .map(|_| {
            let word = *random.pick(WORDS);
            let mut letters: Vec<u8> = word
                .bytes()
                .filter(u8::is_ascii_alphabetic)
                .map(|b| b.to_ascii_lowercase())
                .collect();
            for _ in 0..random.below(3) {
                let at = random.below(letters.len());
                match random.below(3) {
                    0 if letters.len() > 2 => {
                        letters.remove(at);
                    }
                    1 => letters.insert(at, letters[at]),
                    _ => letters[at] = b'a' + random.below(26) as u8,
                }
            }
            let named = random.one_in(4);
            let said: Vec<String> = letters
                .iter()
                .map(|&b| {
                    if named && !random.one_in(6) {
                        LETTERS[usize::from(b - b'a')].to_owned()
                    } else if random.one_in(5) {
                        char::from(b).to_string()
                    } else {
                        char::from(b.to_ascii_uppercase()).to_string()
                    }
                })
                .collect();
            let before = random.pick(&["", "Call ", "I met ", "The app. ", "Ask Sam S A M, "]);
            format!(
                "{before}{word}{}{}{}",
                random.pick(BETWEEN),
                said.join(random.pick(JOINS)),
                random.pick(AFTER)
            )
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let texts = [module.texts(), spelled(module)].concat();
    module.case("respell", texts.iter().cloned(), |text| {
        respell(text).map(|found| Seen {
            pairs: pairs(found.pairs),
            text: found.text,
            words: found.words,
        })
    });
    module.case("spelled_words", texts, |text| pairs(spelled_words(text)));
}
