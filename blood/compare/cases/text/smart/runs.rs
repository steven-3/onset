use crate::table::Module;
use crate::text_smart_numbers::{asked, number_texts};

use open_text::smart::runs::join_runs;

/// Codes and phone numbers, sizes, and what is said round the clock.
fn codes(module: &Module) -> Vec<String> {
    const DIGITS: &[&str] = &[
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "oh", "o",
        "Five", "472", "7", "50", "12345", "five-five-five", "one-oh", "ten",
    ];
    const GROUPS: &[&str] = &[
        "eighty", "fifty four", "thirty two", "nineteen", "twelve", "two", "zero", "100", "first",
        "twenty", "ten", "a hundred",
    ];
    const BEFORE: &[&str] = &[
        "", "", "The code is", "Call me at", "Dial", "My number's", "port", "Room", "ticket", "error",
        "The pin. It is", "We have", "text him on", "flight", "PIN", "suite", "It was twenty",
    ];
    const AFTER: &[&str] = &[
        "", "", ".", ", please", "today", "minutes", "vision", "people", "by ten eighty", "seven",
        "seven.", "7", "star hotels", "by five", "-", "support seven days",
    ];
    let mut random = module.random();
    let asked = asked(module);
    let mut made: Vec<String> = Vec::new();
    for _ in 0..60_000 {
        let mut text = if random.one_in(3) {
            random.pick(&asked).clone()
        } else {
            (*random.pick(BEFORE)).to_owned()
        };
        let kind = random.below(4);
        let many = if kind == 0 { 2 + random.below(3) } else { 2 + random.below(9) };
        let mut counts = random.below(10);
        for at in 0..many {
            if at > 0 && random.one_in(8) {
                text.push_str(random.pick(&[",", " -", ".", "-"]));
            }
            text.push(' ');
            if random.one_in(12) {
                text.push_str(random.pick(&["double ", "triple ", "Double ", "double, "]));
            }
            text.push_str(match kind {
                0 => random.pick(GROUPS),
                1 => {
                    counts = (counts + if many % 2 == 0 { 1 } else { 9 }) % 10;
                    DIGITS[counts]
                }
                2 => random.pick(&["fifty", "50", "twenty", "twenty four", "24", "nineteen", "fifty-fifty", "Twenty"]),
                _ => random.pick(DIGITS),
            });
        }
        let after = random.pick(AFTER);
        if after.starts_with(char::is_alphanumeric) {
            text.push(' ');
        }
        text.push_str(after);
        made.push(text);
    }
    made
}

pub fn cases(module: &mut Module) {
    let mut texts = codes(module);
    texts.extend(number_texts(module, 60_000));
    module.case("join_runs", texts, |text| join_runs(text));
}
