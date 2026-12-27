use crate::table::Module;
use crate::text_accept::{edited, test_texts};

use open_text::accept::lower_words;
use open_text::request::words::{
    exact, hard, is_a_finite_verb, is_empty_word, is_order, key, number_word, order_of, says, stem, wishes, words_of,
};
use serde::Serialize;

#[derive(Serialize)]
struct Seen {
    text: String,
    lower: String,
    start: usize,
    end: usize,
    opens: bool,
    number: bool,
    hard: bool,
}

/// What the rules of `request` look for, at the start of a text and between its words.
const SAID: &[&str] = &[
    "don't", "No", "no", "Only", "and then", "The search", "Search is broken", "npm install", "git push", "git is",
    "`cargo test`", "--force", ".env", "\"Save\"", "“Save”,", "5%", "$20", "iPhone", "NASA", "Tom", "two", "the second one",
    "the first one", "The last thing.", "Now the bad part.", "I need two things.", "It", "it's", "That", "this", "There are",
    "of those", "everything that", "keeps jumping", "because", "Because", "Otherwise", "if not", "if it hangs", "When you're done,",
    "What I want is", "I want", "we should", "make sure", "can you", "Can you", "Also,", "One more thing,", "Then", "then", "first",
    "First,", "at the end", "Actually,", "Actually no,", "No, wait,", "or no,", "not five, more like three", "scratch that", "Sorry,", "okay",
    "Okay so", "Yeah.", "right?", "like 3", "about, like,", "what was it,", "please", "for example", "maybe", "I think", "The calendar.",
    "Sorting.", "that's it", "Thanks.", "everywhere", "put it on the left", "leave it alone", "every minute is fine", "e.g.", "Dr.",
    "1.", "- ", "\n- ", "\n2. ", "instead of", "called", "and", "but", "So", "so", "all of them", "both", "a few", "again",
];

/// Texts as people say them: those of the tests, `n` changed copies of them with what the rules look
/// for, and some that are odd.
pub fn said(module: &Module, n: usize) -> Vec<String> {
    let mut all = test_texts();
    let mut random = module.random();
    let long: Vec<String> = all.iter().filter(|text| text.contains(' ')).cloned().collect();
    for _ in 0..n {
        let mut text = random.pick(&long).clone();
        if random.one_in(3) {
            text = format!("{text}{}{}", random.pick(&[" ", " ", ". ", ", ", "\n"]), random.pick(&long));
        }
        let times = random.below(3);
        text = edited(&text, times, &mut random);
        let mut words: Vec<&str> = text.split(' ').collect();
        for _ in 0..random.below(4) {
            let at = random.below(words.len() + 1);
            words.insert(at, *random.pick(SAID));
        }
        if random.one_in(4) {
            words.insert(0, *random.pick(SAID));
        }
        all.push(words.join(" "));
    }
    all.extend(module.some_texts(n / 6));
    // One that is very long is no dictation, and the rules take the square of its length.
    all.retain(|text| text.len() < 6_000);
    all
}

pub fn cases(module: &mut Module) {
    let texts = said(module, 20_000);
    module.case("words_of", texts.iter().cloned(), |text| {
        let words = words_of(text);
        words
            .iter()
            .map(|word| Seen {
                text: word.text.to_owned(),
                lower: word.lower.clone(),
                start: word.start,
                end: word.end,
                opens: word.opens,
                number: word.is_number(),
                hard: word.is_hard(),
            })
            .collect::<Vec<_>>()
    });
    module.case("says", texts.iter().cloned(), |text| says(text));
    module.case("hard", texts.iter().cloned(), |text| hard(text));
    module.case("exact", texts.iter().cloned(), |text| exact(text));
    module.case("is_order", texts.iter().cloned(), |text| is_order(text));
    // As `lines` asks about the words behind a lead-in.
    module.case("words_are_an_order", texts.iter().cloned(), |text| is_order(&lower_words(text).join(" ")));
    module.case("order_of", texts.iter().cloned(), |text| order_of(text).unwrap_or_default());
    module.case("wishes", texts, |text| wishes(text));
    let words = crate::text_learn_ordinary::words(module);
    let kinds = |word: &String| {
        (
            key(word),
            stem(word),
            number_word(word).unwrap_or_default().to_owned(),
            [is_empty_word(word), is_a_finite_verb(word)].map(|is| is.to_string()).concat(),
        )
    };
    module.case("kinds", words, |word| {
        let (a, b, c, d) = kinds(word);
        [a, b, c, d]
    });
}
