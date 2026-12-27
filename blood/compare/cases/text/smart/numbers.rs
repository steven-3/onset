use crate::table::Module;
use crate::texts::Random;

use open_text::smart::counts::Figures;
use open_text::smart::numbers::{
    format_numbers, format_spoken_years, fraction_at, grouped, is_number, join_units,
    ordinal_suffix, parse_phrase, small_cardinal,
};
use open_text::smart::words::split;
use serde::Serialize;

const NUMBERS: &[&str] = &[
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve", "fifteen", "nineteen", "twenty", "thirty", "forty", "fifty", "ninety", "hundred",
    "thousand", "million", "billion", "first", "second", "third", "fifth", "ninth", "twentieth",
    "twenty-five", "fifty-five", "twenty-", "oh", "o", "a hundred", "a thousand", "and", "point",
    "and a half", "twenty twenty", "nineteen ninety",
];
const DIGITS: &[&str] = &[
    "0", "1", "2", "3", "5", "7", "9", "10", "12", "19", "20", "24", "30", "45", "50", "99", "100",
    "300", "1,000", "2000", "2026", "40000", "3.5", "1.8", "2.10", "3:30", "3.30pm", "9am",
    "04", "18446744073709551615", "99999999999999999999", "$14", "$1", "$1,000", "$3", "007",
];
/// Marks that follow a word, most often none.
const MARKS: &[&str] = &[
    "", "", "", "", "", "", "", "", "", "", ",", ",", ".", ".", "?", ":", "!", ";", ")", "\n", ",\n",
];

/// The words that the source of the module asks for.
pub fn asked(module: &Module) -> Vec<String> {
    let mut words = module.literals().to_vec();
    words.retain(|word| word.len() > 1 && word.len() < 14 && !word.contains(['{', '\n']));
    words
}

/// "Before one or two tests after": two numbers with a word between them, which words picked one by one
/// seldom make.
fn in_a_pattern(asked: &[String], random: &mut Random) -> String {
    const LINKS: &[&str] = &[
        "or", "to", "and", "by", "in", "out of", "through", "versus", "vs", "point", "oh", "x", "",
        "", "", "of", "dollars and", "until",
    ];
    const CALM: &[&str] = &["", "", "We saw", "at", "from", "between", "the", "a", "it is", "step"];
    let mut text = String::new();
    let mut add = |word: &str| {
        if !text.is_empty() && !word.is_empty() {
            text.push(' ');
        }
        text.push_str(word);
    };
    let number = |random: &mut Random| {
        let all = if random.one_in(5) { DIGITS } else { NUMBERS };
        *random.pick(all)
    };
    add(if random.one_in(2) { random.pick(CALM) } else { random.pick(asked) });
    for part in 0..1 + random.below(3) {
        if part > 0 {
            add(random.pick(LINKS));
        }
        add(number(random));
        if random.one_in(3) {
            add(random.pick(asked));
        }
    }
    if !random.one_in(4) {
        add(random.pick(asked));
        text.push_str(random.pick(MARKS).trim_end());
    }
    text
}

/// Numbers beside a word that decides how they are written. Each word the source asks for stands in turn
/// where `~` is.
const DECIDED: &[&str] = &[
    "We have ~ twenty five today", "We have twenty five ~ today", "It is five ~", "~ five", "~ 5 people came",
    "We saw ~ nineteen ninety", "in nineteen ninety ~ it was", "~ twenty twenty four ~", "at nine thirty ~ we left",
    "It costs fourteen dollars and fifty cents ~", "It costs $14 50 cents ~", "It costs $3 ~", "add 50 ~ to it",
    "one point five ~", "one ~ two ~ three", "between two ~ three people", "call five five five one two one two ~",
    "~ one two three four", "one two three four ~", "~ double seven", "two hundred ~ five", "3 ~ 4", "~ two fifty five",
    "two fifty five ~", "20 five ~", "3 hundred ~", "3 ~ hundred", "the first ~ second", "~ twentieth of March",
    "March ~ five", "one in three ~", "one ~ of them", "two ~ a half", "a ~ thousand", "9 ~ 30", "nine ~ thirty",
    "~ seven. ~ eight", "twenty five percent ~", "~ twenty five percent", "five dollars ~", "ten cents ~", "five ~ cents",
    "one hundred and ~", "it was 3 30 ~", "it was three ~ and", "version ~ two point one", "~ 1 2 3", "ten to twelve ~",
];

/// Made-up sentences of number words, of what the source of `counts`, `numbers`, `runs` and `halves`
/// asks for, and of a few other words.
pub fn number_texts(module: &Module, n: usize) -> Vec<String> {
    let mut asked: Vec<String> = Vec::new();
    for name in ["counts", "numbers", "runs", "halves"] {
        for text in crate::texts::literals(&format!("text.smart.{name}")) {
            if text.len() > 1 && text.len() < 14 && !text.contains(['{', '\n']) {
                asked.push(text);
            }
        }
    }
    let often: Vec<String> = [
        "at", "from", "to", "or", "and", "the", "in", "of", "by", "for", "is", "a", "minutes",
        "people", "dollars", "cents", "percent", "PM", "p.m.", "a.m.", "March", "May", "on", "x", "K",
        "v", "Q", "M", "port", "step", "tests", "things", "tomorrow", "we", "point", "double", "seven",
        "by", "-", "1.", "O'Clock",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut random = module.random();
    let mut made: Vec<String> = (0..n)
        .map(|at| {
            if at % 3 == 0 {
                return in_a_pattern(&asked, &mut random);
            }
            let mut text = String::new();
            for _ in 0..2 + random.below(9) {
                let word = match random.below(10) {
                    0..=4 => (*random.pick(NUMBERS)).to_owned(),
                    5 => (*random.pick(DIGITS)).to_owned(),
                    6 | 7 => random.pick(&often).clone(),
                    _ => random.pick(&asked).clone(),
                };
                if random.one_in(12) {
                    let mut chars = word.chars();
                    if let Some(first) = chars.next() {
                        text.extend(first.to_uppercase());
                        text.push_str(chars.as_str());
                    }
                } else {
                    text.push_str(&word);
                }
                text.push_str(random.pick(MARKS));
                text.push(' ');
            }
            text.pop();
            text
        })
        .collect();
    asked.sort_unstable();
    asked.dedup();
    for pattern in DECIDED {
        made.extend(asked.iter().map(|word| pattern.replace('~', word)));
    }
    made.extend(module.texts());
    made
}

#[derive(Serialize)]
struct Said {
    value: u64,
    end: usize,
    ordinal: bool,
}

#[derive(Serialize)]
struct Fraction {
    text: String,
    end: usize,
}

/// What the parts of `numbers` that other modules call say about each word.
#[derive(Serialize)]
struct Read {
    said: Option<Said>,
    number: bool,
    small: Option<u64>,
    fraction: Option<Fraction>,
}

pub fn cases(module: &mut Module) {
    let texts = number_texts(module, 120_000);
    module.case("read", texts.iter().take(60_000).cloned(), |text| {
        let words = split(text);
        (0..words.len())
            .map(|i| Read {
                said: parse_phrase(&words, i).map(|p| Said {
                    value: p.value,
                    end: p.end,
                    ordinal: p.ordinal,
                }),
                number: is_number(&words[i]),
                small: small_cardinal(&words[i]),
                fraction: fraction_at(&words, i).map(|(text, end)| Fraction { text, end }),
            })
            .collect::<Vec<_>>()
    });
    module.case("formal", texts.iter().cloned(), |text| {
        format_numbers(text, Figures::Formal)
    });
    module.case("plain", texts.iter().cloned(), |text| {
        format_numbers(text, Figures::Plain)
    });
    module.case("terse", texts.iter().cloned(), |text| {
        format_numbers(text, Figures::Terse)
    });
    module.case("years", texts.iter().cloned(), |text| {
        format_spoken_years(text)
    });
    module.case("units", texts, |text| join_units(text));
    let mut random = module.random();
    let mut values: Vec<u64> = (0..2_000).collect();
    values.extend((0..5_000).map(|_| {
        let bits = random.below(64);
        random.next() >> bits
    }));
    module.case("grouped", values.iter().copied(), |value| grouped(*value));
    module.case("ordinal", values, |value| ordinal_suffix(*value));
}
