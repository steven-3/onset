use crate::table::Module;
use crate::text_smart_numbers::asked;

use open_text::smart::commands::{format_breaks, format_quotes};

fn dictations(module: &Module) -> Vec<String> {
    const OPENS: &[&str] = &[
        "quote", "open quote", "open quotes", "begin quote", "start quote", "in quotes",
        "in quotations", "in quotation marks", "open paren", "open parenthesis", "open parentheses",
        "Quote", "In quotes", "new line", "new paragraph", "next line", "next paragraph", "New line",
        "NEW LINE", "New Line", "open, quote",
    ];
    const CLOSES: &[&str] = &[
        "unquote", "end quote", "end quotes", "close quote", "close quotes", "end of quote", "and quote",
        "close paren", "close parenthesis", "close parentheses", "end paren", "the close paren", "", "",
        "quote", "new line", "new paragraph", "Unquote", "and Quote",
    ];
    const BEFORE: &[&str] = &[
        "", "", "Dear Sam,", "Dear Sam and Ann and Bob,", "Hi,", "Best,", "He said", "They call it", "we",
        "the price is", "Tell them", "Tell, them", "Ship it.", "Please check the list;", "What?", "tab,",
        "a", "the", "her", "Go\n",
    ];
    const INSIDE: &[&str] = &[
        "", "ship it", "see you soon", "that it's optional", "ship it, and left", "the tax", "one two",
        "it is so very long that nobody would ever put marks around all of it since that would be odd for anyone who reads it",
        "a,", "(yes)", "New York,", "four words are here, and", "five words are in here, and", "x\ny",
        "Fix it.",
    ];
    const AFTER: &[&str] = &[
        "", "", ".", ",", ";", ", and left", " and move on", " the tax", ". Then go", ", or", " then",
        "\nnext", ", thanks", "; so", " but", "?",
    ];
    let asked = asked(module);
    let mut random = module.random();
    (0..90_000)
        .map(|_| {
            let mut text = String::new();
            for _ in 0..1 + random.below(3) {
                for part in [BEFORE, OPENS, INSIDE, CLOSES] {
                    let word = if random.one_in(8) {
                        random.pick(&asked).clone()
                    } else {
                        (*random.pick(part)).to_owned()
                    };
                    if !text.is_empty() && !word.is_empty() && !text.ends_with('\n') {
                        text.push(' ');
                    }
                    text.push_str(&word);
                    if random.one_in(5) {
                        text.push_str(random.pick(&[",", ".", ";", "!"]));
                    }
                }
                text.push_str(random.pick(AFTER));
            }
            text
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut texts = dictations(module);
    texts.extend(module.texts());
    module.case("format_breaks", texts.iter().cloned(), |text| {
        format_breaks(text)
    });
    module.case("format_quotes", texts, |text| format_quotes(text));
}
