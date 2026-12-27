use crate::table::Module;

use open_text::fillers::{
    Depth, NUMBER_WORDS, is_function_stutter_word, is_hesitation_word, is_leading_discourse_opener,
    is_mention_word, is_plain_action, is_safe_comma_content_opener, is_subordinate_opener_word,
    opens_with_a_verb, starts_subordinate_clause, waits_for_a_clause,
};
use inflect_core::ModeKind;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Beside {
    pub word: String,
    pub next: String,
    pub after: String,
}

/// Three words in a row, mostly ones the rules of `fillers` know.
pub fn beside(module: &Module, many: usize) -> Vec<Beside> {
    let words = words(module);
    let mut random = module.random();
    let mut one = || random.pick(&words).clone();
    (0..many)
        .map(|_| Beside {
            word: one(),
            next: one(),
            after: one(),
        })
        .collect()
}

/// Every word in the source of `fillers`, in lower case, and "" for none.
pub fn words(module: &Module) -> Vec<String> {
    let mut words: Vec<String> = module
        .literals()
        .iter()
        .chain(&crate::texts::literals("text.fillers"))
        .flat_map(|text| text.split_whitespace().map(str::to_lowercase))
        .chain([String::new()])
        .collect();
    words.sort_unstable();
    words.dedup();
    words
}

pub fn cases(module: &mut Module) {
    let mut all = words(module);
    all.extend(crate::text_learn_ordinary::words(module));
    module.case("one", all, |word| {
        [
            is_hesitation_word(word),
            is_mention_word(word),
            is_plain_action(word),
            is_function_stutter_word(word),
            is_leading_discourse_opener(word),
            is_safe_comma_content_opener(word),
            is_subordinate_opener_word(word),
            waits_for_a_clause(word),
            NUMBER_WORDS.contains(&word.as_str()),
        ]
    });
    module.case("two", beside(module, 400_000), |i| {
        let after = Some(i.next.as_str()).filter(|word| !word.is_empty());
        [
            opens_with_a_verb(&i.word, after),
            starts_subordinate_clause(&i.word, after),
        ]
    });
    module.case("depth", [0], |_: &u8| {
        let custom = ModeKind::Custom {
            instructions: String::new(),
        };
        [
            ModeKind::Raw,
            ModeKind::Clean,
            ModeKind::Professional,
            custom,
            ModeKind::Casual,
            ModeKind::Prompt,
        ]
        .map(|kind| match Depth::of(&kind) {
            Depth::Tone => 0,
            Depth::Light => 1,
            Depth::Deep => 2,
        })
    });
}
