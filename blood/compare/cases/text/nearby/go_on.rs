use crate::table::Module;
use crate::texts::Random;

use open_text::nearby::go_on;

const BEFORE: &[&str] = &[
    "",
    "I think we should ",
    "I think we should",
    "The keys, ",
    "Please bring ",
    "That is all. ",
    "That is all.\n",
    "One line without an end\n",
    "~/work/fish % ",
    "- ",
    "Note: ",
    "Kaitlyn ",
    "Hi,",
    "It said (",
    "We don’t",
    "Two\u{2028}lines and",
    "one – ",
    "1 2 3 ",
    "a b\u{a0}",
];
const AFTER: &[&str] = &[
    "",
    " and the lamp",
    "and the lamp",
    ".",
    ",",
    " Then we go.",
    "\nand the next line",
    "  !",
    "é",
    "\u{2029}x",
    "5",
    "?)",
    "漢字",
];
const TEXTS: &[&str] = &[
    "Move it to Friday.",
    "The keys.",
    "And the lamp.",
    "I was wrong.",
    "Will Smith was there.",
    "GitHub is down.",
    "How...",
    "Monday works.",
    "It’s fine",
    "We'll see etc.",
    "At 5 p.m.",
    "Éclair is fine.",
    "The Hague is far.",
    "The I'm sorry.",
    " Leading space.",
    "Ends in space. ",
    "",
    "X.",
    "May I come?",
    "“Quoted.”",
    "Can't.",
    "Is I",
];

pub fn cases(module: &mut Module) {
    let mut random: Random = module.random();
    let mut texts: Vec<String> = TEXTS.iter().map(|&text| text.to_owned()).collect();
    texts.extend(module.some_texts(6_000));
    let mut inputs: Vec<[String; 3]> = Vec::new();
    for text in TEXTS {
        for before in BEFORE {
            for after in AFTER {
                inputs.push([text, before, after].map(|part| (*part).to_owned()));
            }
        }
    }
    for text in &texts {
        for _ in 0..4 {
            let before = if random.one_in(3) {
                random.pick(&texts).clone()
            } else {
                (*random.pick(BEFORE)).to_owned()
            };
            let after = if random.one_in(3) {
                random.pick(&texts).clone()
            } else {
                (*random.pick(AFTER)).to_owned()
            };
            inputs.push([text.clone(), before, after]);
        }
    }
    module.case("go_on", inputs, |[text, before, after]| {
        go_on(text, before, after).into_owned()
    });
}
