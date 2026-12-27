use crate::table::Module;
use crate::text_smart_numbers::{asked, number_texts};
use crate::texts::Random;

use open_text::smart::halves::join_halves;

/// Numbers in digits beside numbers in words.
fn halves(module: &Module) -> Vec<String> {
    const DIGITS: &[&str] = &[
        "1.8", "2.10", "$3", "$1", "3", "20", "40", "30", "90", "100", "200", "1,000", "$1,000", "2000",
        "1900", "19", "$100", "$40", "$20", "45", "04", "99", "2nd", "3rd", "1st", "4th", "12", "2.5",
        "$2.25", "1.2345", "1,234.5", "0", "18446744073709551615", "$18446744073709551000", "5", "05",
        "18446744073709551.5", "15", "2.5.3",
    ];
    const WORDS: &[&str] = &[
        "point one", "point five", "point two five", "a hundred", "a thousand", "two hundred", "three",
        "thirty", "twenty", "ninety nine", "nineteen", "twenty six", "first", "second", "third",
        "two hundred thousand", "two hundred fifty thousand", "fifty", "five", "four", "forty-five",
        "hundred", "ten", "twelve", "three thousand", "one thousand", "one million", "one hundred", "fifty 5", "A hundred", "five hundred",
    ];
    const LINKS: &[&str] = &["", "", "", "", "and", "and", ",", "and a half", "$", "point"];
    const BEFORE: &[&str] = &[
        "", "", "at", "until", "before", "March", "the", "add", "between", "from the", "It was", "May,",
        "ten",
    ];
    const AFTER: &[&str] = &[
        "", "", ".", "million", "million two hundred thousand", "billion", "thousand", "Million.", "PM",
        "o'clock", "p.m.", "tomorrow", "today", "minutes", "people", "cars", "times", "were broken",
        "percent", "percent of that", "minutes later", "minutes earlier", "minutes ago", "bills", "seconds", "century", "other things",
        "for lunch", "each", "six", "thousand people",
    ];
    let asked = asked(module);
    let mut random = module.random();
    (0..90_000)
        .map(|_| {
            let around = |some: &'static [&'static str], random: &mut Random| {
                if random.one_in(3) { random.pick(&asked).clone() } else { (*random.pick(some)).to_owned() }
            };
            let mut parts = vec![around(BEFORE, &mut random)];
            let digits_first = random.one_in(2);
            for at in 0..2 + usize::from(random.one_in(5)) {
                if at > 0 {
                    parts.push((*random.pick(LINKS)).to_owned());
                }
                let digits = (at % 2 == 0) == digits_first;
                parts.push((*random.pick(if digits { DIGITS } else { WORDS })).to_owned());
            }
            parts.push(around(AFTER, &mut random));
            parts.retain(|part| !part.is_empty());
            parts.join(" ").replace(" ,", ",").replace(" .", ".").replace("$ ", "$")
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut texts = halves(module);
    texts.extend(number_texts(module, 60_000));
    module.case("join_halves", texts, |text| join_halves(text));
}
