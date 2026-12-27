use crate::table::Module;
use crate::text_accept::{edited, test_texts};

use open_text::accept::prompt::lower_words;
use open_text::accept::tidy::{capitalized, cut, cut_spoken_fluff, has_a_subject, only_leads_in, split_sentences};
use open_text::Formatting;

/// What the cuts look for, at the start of a sentence, inside it and at its end.
const OPENS: &[&str] = &[
    "Hey,", "Hi there,", "Hey Claude,", "Hello,", "Hello world", "Quick question,", "Quick question.", "Heads up,", "Just a heads up,",
    "Thanks", "Thank you", "Yo,", "The thing is,", "Oh yeah,", "Oh yeah so", "Okay so", "Okay,", "Okay, but", "Alright", "Yeah,", "Yeah, so",
    "So yeah,", "So basically", "So", "So,", "Honestly,", "Basically,", "Basically", "Anyway,", "Hi", "Hey", "And yeah", "But okay",
];
const INSIDE: &[&str] = &[
    ", honestly,", ", basically,", "is you know", "to basically", "just basically add", "it's you know", "is", "should basically", "was you know the",
    "about", "the word", "filler", "\"", "“", "`x`",
];
const ENDS: &[&str] = &[
    " or whatever.", ", or whatever.", ", thanks.", ", thank you!", ", thanks in advance.", ", Thanks", ", right?", ", you know what I mean?", "?", ".",
    ", honestly.", " Hello.", " Thanks.", " Okay.",
];

/// Texts of the tests with greetings, softeners and thanks in them.
fn talked(module: &Module, n: usize) -> Vec<String> {
    let mut all = test_texts();
    let mut random = module.random();
    let long: Vec<String> = all.iter().filter(|text| text.contains(' ') && text.len() < 2_000).cloned().collect();
    for _ in 0..n {
        let mut sentences: Vec<String> = random.pick(&long).split_inclusive(". ").map(str::to_owned).collect();
        for sentence in &mut sentences {
            if random.one_in(2) {
                let lower = random.one_in(2);
                let open = random.pick(OPENS);
                *sentence = if lower { format!("{open} {}{}", sentence[..sentence.chars().next().map_or(0, char::len_utf8)].to_lowercase(), &sentence[sentence.chars().next().map_or(0, char::len_utf8)..]) } else { format!("{open} {sentence}") };
            }
            if random.one_in(3) {
                let mut words: Vec<&str> = sentence.split(' ').collect();
                words.insert(random.below(words.len()), random.pick(INSIDE));
                *sentence = words.join(" ");
            }
            if random.one_in(3) {
                *sentence = format!("{}{} ", sentence.trim_end_matches([' ', '.', '?']), random.pick(ENDS));
            }
        }
        let times = random.below(2);
        all.push(edited(sentences.concat().trim_end(), times, &mut random));
    }
    all.extend(module.some_texts(n / 6));
    all
}

pub fn cases(module: &mut Module) {
    let said = talked(module, 25_000);
    module.case("cut", said.iter().cloned(), |text| cut(text));
    module.case("cut_spoken_fluff", said.iter().cloned(), |text| cut_spoken_fluff(text, Formatting::Smart));
    module.case("cut_plainly", said.iter().step_by(3).cloned(), |text| cut_spoken_fluff(text, Formatting::Plain));
    module.case("only_leads_in", said.iter().cloned(), |text| only_leads_in(text));
    module.case("has_a_subject", said.iter().cloned(), |text| has_a_subject(&lower_words(text)));
    let mut texts = module.texts();
    let mut random = module.random();
    for at in 0..texts.len() {
        let lines: Vec<String> = texts[at]
            .split_inclusive(". ")
            .map(|part| format!("{}{part}", random.pick(&["", "", "\n", "\n- ", "\n3. ", "  "])))
            .collect();
        texts.push(lines.concat());
    }
    module.case("split_sentences", texts.iter().cloned(), |text| {
        let sentences = split_sentences(text);
        sentences
            .iter()
            .map(|s| [s.marker, s.text, s.gap].map(str::to_owned))
            .collect::<Vec<_>>()
    });
    let tails = texts.iter().flat_map(|text| {
        let from = text.match_indices(' ').take(12);
        from.map(|(at, _)| text[at + 1..].to_owned()).collect::<Vec<_>>()
    });
    module.case("capitalized", tails, |text| capitalized(text));
}
