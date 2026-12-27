use crate::table::Module;
use open_text::learn::sound::{names_sound_alike, plain_letters, said_as};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Pair {
    pub a: String,
    pub b: String,
}

/// Words beside themselves with a change or two that keep the sound, beside a neighbour in the
/// alphabet, and beside any other.
pub fn pairs(module: &Module, words: &[String]) -> Vec<Pair> {
    const SAME: &[(&str, &str)] = &[
        ("c", "k"), ("k", "ck"), ("ph", "f"), ("i", "y"), ("y", "ie"), ("ai", "ay"),
        ("ee", "ea"), ("n", "nn"), ("ie", "y"), ("s", "z"), ("e", ""), ("au", "aw"),
        ("o", "ow"), ("er", "re"), ("ch", "sch"), ("g", "j"), ("t", "th"), ("a", "e"),
        ("on", "en"), ("h", ""), ("is", "ise"), ("ou", "oo"), ("d", "t"), ("igh", "eigh"),
    ];
    let mut random = module.random();
    let mut pairs = Vec::new();
    for (at, word) in words.iter().enumerate() {
        let mut other = word.clone();
        for _ in 0..1 + random.below(2) {
            let (from, to) = random.pick(SAME);
            let (from, to) = if random.one_in(2) { (from, to) } else { (to, from) };
            other = if from.is_empty() { format!("{other}{to}") } else { other.replacen(from, to, 1) };
        }
        let near = words[(at + 1) % words.len()].clone();
        let any = words[random.below(words.len())].clone();
        for b in [other, near, any] {
            pairs.push(Pair { a: word.clone(), b });
        }
    }
    pairs
}

pub fn cases(module: &mut Module) {
    let words = crate::text_learn_ordinary::words(module);
    let accented = ('\u{80}'..='\u{2ff}').map(|c| format!("a{c}B"));
    module.case(
        "plain_letters",
        words.iter().cloned().chain(accented).chain(module.texts()),
        |word| plain_letters(word),
    );
    module.case("said_as", words.iter().cloned(), |word| said_as(word));
    let pairs = pairs(module, &words);
    module.case("names_sound_alike", pairs, |pair| {
        names_sound_alike(&pair.a, &pair.b)
    });
}
