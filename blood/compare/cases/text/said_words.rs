use crate::table::Module;
use crate::text_letter;
use crate::texts::{self, Random};

use open_text::said_words::quote_said_words;

const PIECES: &[&str] = &[
    "say", "say,", "Just say,", "you can say,", "reply and say,", "or say,", "and say,", "He said,", "he said", "She asked,", "Tell them,", "told her", "ask him,", "I must say,", "that is to say,",
    "let's say", "Hey,", "hey,", "Hi,", "hello,", "Hello Rosa,", "Please", "please,", "Yes,", "no,", "Sorry", "Thanks,", "We are closed", "The door is open", "Marcus is late", "Friday works",
    "I moved the box", "the gate is stuck", "can you open it", "it came on Friday", "could you send a new one", "and then sit down", "like,", "um", "", ".", "?", ".", "?", "Can you check it?",
    "Could you wait?", "They know me.", "\n", "\"", "or", "and", "so", "2. Say,", "Best, Robin.", "’", "write,", "says", "It's fine,",
];

/// Words that recognizers write with a capital anywhere, and some that they do not.
const CAPITAL: &[&str] = &[
    "I", "I'd", "I'll", "I'm", "I've", "Friday", "Monday", "Saturday", "Sunday", "Thursday", "Tuesday", "Wednesday", "April", "August", "December", "February",
    "January", "July", "June", "March", "May", "November", "October", "September", "Morning", "It", "Summer", "Someone",
];

pub fn said(n: usize, random: &mut Random) -> Vec<String> {
    (0..n)
        .map(|_| {
            let words: Vec<&str> = (0..2 + random.below(10)).map(|_| *random.pick(PIECES)).collect();
            words.join(" ").replace(" .", ".").replace(" ?", "?")
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut found = module.literals().to_vec();
    found.extend(text_letter::tests());
    found.extend(texts::fixtures());
    found.extend(said(5_000, &mut random));
    let mut all = texts::with_changed_copies(found, 30_000, &mut random);
    all.extend(said(50_000, &mut random));
    let words = text_letter::listed(module);
    let sentences = said(4_000, &mut random);
    all.extend(text_letter::with_words(&sentences, &words, 30_000, &mut random));
    for word in CAPITAL {
        for before in ["Just say,", "He said,", "You can say,", "Reply and say,", "I must say,", "They asked,", "Say,"] {
            all.extend([" works for us.", ", it works.", "?"].map(|after| format!("{before} {word}{after}")));
        }
    }
    module.case("quote_said_words", all, |text| quote_said_words(text));
}
