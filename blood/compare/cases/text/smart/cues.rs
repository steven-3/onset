use crate::table::Module;

use open_text::smart::cues::{Cues, cues};

const ALL: [Cues; 11] = [
    Cues::SPELLING,
    Cues::YEARS,
    Cues::BREAKS,
    Cues::QUOTES,
    Cues::NUMBERS,
    Cues::LISTS,
    Cues::NAMES,
    Cues::UNITS,
    Cues::RUNS,
    Cues::CODE,
    Cues::DIGITS,
];

pub fn cases(module: &mut Module) {
    let mut texts = crate::text_smart_english::mixed(module);
    texts.extend(module.literals().iter().flat_map(|word| {
        [word.to_uppercase(), format!("x-{word}"), format!("({word}).")]
    }));
    module.case("cues", texts, |text| {
        let found = cues(text);
        let bits = ALL.iter().enumerate();
        bits.map(|(at, cue)| u32::from(found.has(*cue)) << at)
            .sum::<u32>()
    });
}
