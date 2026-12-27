use crate::table::Module;
use crate::text_letter;
use crate::texts::{self, Random};

use open_text::run_ons::{breaks, end_run_ons};

/// Parts of a sentence between two commas.
const PARTS: &[&str] = &[
    "the lamp is broken", "it came on Friday", "could you send a new one", "if it rains", "we can go inside", "and if it rains", "every time I open the app", "we stay",
    "having read it", "looking at the plan", "parking is free", "something came up", "should you need anything", "should I send it", "were it my house", "so it doesn't tip over",
    "so that everyone knows", "not only was it late", "no sooner had we left", "no matter what you decide", "all things are fine", "just to say it", "now that it is dry", "just to be clear", "all things considered", "I want to", "the lid should be",
    "sorry for the late reply", "quick update on the move", "just wanted to say thanks", "thank you for coming", "hi Jonas I wanted to ask", "okay so maybe add a lamp", "please let me know",
    "please the door", "let's go home", "the bus we took was late", "the bus we took", "the client wants it", "nice to have you here", "anyone interested in it", "the updated list",
    "that's with one L", "and she starts in June", "which is great", "who is on holiday", "I am afraid", "it turns out", "the gray one is too dark", "the one that is broken",
    "a third when they are in", "do it like that one", "don't wait", "we washed the car", "we dried the car", "and we went home", "and they went home", "that is fine", "those are mine",
    "one more thing", "let me know", "looking forward to it", "feel free to look", "as for the van", "also the roof leaks", "I think", "he said", "\"the door is open", "you can come in\"",
    "`a", "eggs", "milk", "The next time you come over", "The more you wait", "the more it costs", "a bell where if I ring it", "I know when it rains", "Dana", "best", "Robin", "2. Bread",
    "Yesterday we painted it", "it’s cold", "why did it stop", "what I want is when you open it", "would Tuesday work for you",
];

pub fn joined(n: usize, random: &mut Random) -> Vec<String> {
    (0..n)
        .map(|_| {
            let mut text = String::new();
            for _ in 0..1 + random.below(3) {
                for part in 0..1 + random.below(5) {
                    if part > 0 {
                        text.push_str(random.mostly(&[", "], &[",", " ", ",  ", ", \n"]));
                    }
                    let one = *random.pick(PARTS);
                    if part == 0 && !random.one_in(6) {
                        let mut chars = one.chars();
                        text.extend(chars.next().unwrap().to_uppercase());
                        text.push_str(chars.as_str());
                    } else {
                        text.push_str(one);
                    }
                }
                text.push_str(random.mostly(&[". ", ".", "? "], &["", "!\n", "... ", "…"]));
            }
            text
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut found = module.literals().to_vec();
    found.extend(text_letter::tests());
    found.extend(texts::fixtures());
    found.extend(joined(5_000, &mut random));
    let mut all = texts::with_changed_copies(found, 30_000, &mut random);
    all.extend(joined(30_000, &mut random));
    let words = text_letter::listed(module);
    let sentences = joined(4_000, &mut random);
    all.extend(text_letter::with_words(&sentences, &words, 40_000, &mut random));
    // Each word at the start of a part, at its end, and before a clause.
    for _ in 0..60_000 {
        let (word, other) = (random.pick(&words).clone(), random.pick(&words).clone());
        let (one, two) = (*random.pick(PARTS), *random.pick(PARTS));
        all.push(match random.below(5) {
            0 => format!("{word} {one}, {two}."),
            1 => format!("{one}, {word} {two}."),
            2 => format!("{one} {word}, {two}."),
            3 => format!("{word} {other} {one}, {two}, {one}."),
            _ => format!("the {word} {other} {one}, {word} {other} {two}."),
        });
    }
    all.extend(text_letter::mails(10_000, &mut random));
    module.case("breaks", all.iter().cloned(), |text| breaks(text));
    module.case("end_run_ons", all, |text| end_run_ons(text));
}
