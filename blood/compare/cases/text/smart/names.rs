use crate::table::Module;
use crate::text_smart_numbers::asked;
use crate::texts::Random;

use open_text::smart::names::fix_names;

const PAIRS: &[&str] = &[
    "chat gpt", "Claud code", "clawed code", "cloud code", "cloud code", "get hub", "get hub", "git hub",
    "java script", "post hog", "type script", "type script", "cloud. Code", "type (script", "get\nhub",
    "chat GPT.", "Cloud Code,", "cloud code",
];
const BESIDE: &[&str] = &[
    "to", "to", "and", "or", "push it to", "pushed this to", "convert it to", "from", "React and", "Slack or",
    "quinn and", "we said and", "open", "the", "move all of this from there to", "x y z w v u t to",
    "convert. Then to", "commit a b c d e to", "commit a b c d e f to", "commit a b c d e f g to",
];

/// A pair, a word before it and one after, and words that say what the text is about.
fn dictation(asked: &[String], random: &mut Random) -> String {
    let mut text = String::new();
    for part in 0..1 + random.below(3) {
        if part > 0 {
            text.push_str(random.pick(&[" ", ", ", ". ", "\n"]));
        }
        for word in 0..random.below(3) {
            text.push_str(random.pick(asked));
            text.push_str(if word > 0 && random.one_in(8) { ", " } else { " " });
        }
        if random.one_in(2) {
            text.push_str(random.pick(BESIDE));
            text.push_str(if random.one_in(12) { ", " } else { " " });
        }
        text.push_str(random.pick(PAIRS));
        text.push_str(if random.one_in(9) { ". " } else { " " });
        text.push_str(random.pick(asked));
    }
    text
}

pub fn cases(module: &mut Module) {
    let asked = asked(module);
    let mut random = module.random();
    let mut texts = module.texts();
    texts.extend((0..60_000).map(|_| dictation(&asked, &mut random)));
    module.case("fix_names", texts, |text| fix_names(text));
}
