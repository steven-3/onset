use crate::table::Module;
use crate::text_vocab::strings;
use crate::texts::{self, Random};

use open_text::letter::{Letter, lay_out_letter, sign_off_start, signed_name};
use open_text::own_name::OwnName;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Mail {
    text: String,
    to_mail: bool,
    account: String,
    /// What a model made of the body.
    edited: String,
}

#[derive(Serialize)]
struct Written {
    body: String,
    same: String,
    edited: String,
}

pub const ACCOUNTS: &[&str] = &[
    "", "admin", "Robin Hale", "Sofia Marsh", "Sophia Marsh", "Dana Reid", "Tomas Lindqvist", "Jon A. Reid", "Will Shore", "Bea", "Sean O'Neill",
    "Zoë Müller", "Дмитрий Волков", "Marcus Lee-Hart", "June Hale", "Grace",
];

const GREETINGS: &[&str] = &[
    "Hi", "Hey", "Hello", "Dear", "Good morning", "good evening", "Greetings", "To whom it may concern", "hi", "Hi,", "Hello,", "Hi again,", "Dear Mr.",
    "Hi there", "Hey team", "Dear hiring manager", "Hi all", "Good afternoon everyone", "Dear Prof.",
];
const NAMES: &[&str] = &[
    "Dana", "Marcus", "Robin", "robin", "Sofia", "Sophia", "Will", "Grace", "Mrs. Alvarez", "Dr. Lee", "Dana and Marcus", "Dana & Marcus", "Dana, Marcus, and Lee",
    "zorina", "J. R. Miller", "Mary Anne O'Neill", "Robin Hale", "van der Berg", "Zoë", "the", "Great news", "Buy", "Shawn", "Robyn Hail", "June", "team", "",
];
const BODIES: &[&str] = &[
    "the van is back", "It has new tires", "You can take it on Friday", "I hope you're doing well", "Hope this finds you well", "Also, the invoice is due on Monday",
    "On another note, the keys are at the desk", "By the way, the lamp is broken", "Let me know if you have any questions", "Thanks for all your help", "Looking forward to it",
    "It says so on the box", "Oh and the roof leaks", "No. 5 is free", "Mr. Lund called", "He came at 3 p.m.", "are you coming", "can come on Friday", "is a leak in the hall",
    "I moved it from Best Buy", "She said thanks", "He bought it at the Best Western", "Finally, we should paint the fence this week", "On the design side, all is done",
    "My name is Sophia", "This is Robyn Hail", "I'm Catherine", "We need:\n1. Eggs\n2. Milk", "1. Eggs\n2. Milk", "First line\nSecond line", "- one\n- two", "I'm sure we will",
];
const ENDS: &[&str] = &[
    "Best", "Thanks", "thanks", "Thank you", "Best regards", "Kind regards", "Cheers", "Love", "Yours sincerely", "Have a good weekend", "Thanks again", "Many thanks",
    "Thanks in advance", "Take care", "See you then", "Thanks for all your help", "Thanks and best regards", "um, best", "all the best", "Talk soon", "",
];
const AFTER: &[&str] = &["P.S. Bring the keys.", "PS, the gate is open.", "Blue Harbor Bakery.", "Sent from my phone", "Best, Dana."];

/// Mails that greet and sign as people do, and nearly so.
pub fn mails(n: usize, random: &mut Random) -> Vec<String> {
    const MARKS: &[&str] = &[".", ",", ".", ",", "", "!", "?", "…", " —", ".\n", ",\n"];
    (0..n)
        .map(|_| {
            let mut text = String::new();
            let mut add = |part: &str, random: &mut Random| {
                text.push_str(part);
                text.push_str(random.pick(MARKS));
                text.push(' ');
            };
            if !random.one_in(4) {
                let greeting = *random.pick(GREETINGS);
                if random.one_in(4) {
                    add(greeting, random);
                } else {
                    let name = random.pick(NAMES);
                    add(&format!("{greeting} {name}"), random);
                }
            }
            for _ in 0..random.below(9) {
                let body = *random.pick(BODIES);
                if random.one_in(5) {
                    add(body, random);
                } else {
                    add(&format!("{body}."), random);
                }
            }
            if !random.one_in(4) {
                add(random.pick(ENDS), random);
            }
            if !random.one_in(4) {
                add(random.pick(NAMES), random);
            }
            if random.one_in(6) {
                add(random.pick(AFTER), random);
            }
            text.trim().to_owned()
        })
        .collect()
}

/// `texts` with one or two of `words` in place of one of theirs or between two, so that every word of a list stands where it counts.
pub fn with_words(texts: &[String], words: &[String], n: usize, random: &mut Random) -> Vec<String> {
    (0..n)
        .map(|_| {
            let mut parts: Vec<String> = random.pick(texts).split(' ').map(str::to_owned).collect();
            for _ in 0..1 + random.below(2) {
                // Most of what is read stands at the start or the end.
                let near = random.below(parts.len().min(5));
                let at = match random.below(3) {
                    0 => near,
                    1 => parts.len() - 1 - near,
                    _ => random.below(parts.len()),
                };
                let mut word = random.pick(words).clone();
                if random.one_in(3) {
                    word = word.chars().take(1).flat_map(char::to_uppercase).chain(word.chars().skip(1)).collect();
                }
                if random.one_in(5) {
                    word += random.pick(&[",", ".", "?"]);
                }
                if random.one_in(2) {
                    parts[at] = word;
                } else {
                    parts.insert(at, word);
                }
            }
            parts.join(" ")
        })
        .collect()
}

/// The words of the lists in this module.
pub fn listed(module: &Module) -> Vec<String> {
    module.literals().iter().filter(|text| text.len() > 1 && text.len() < 25 && text.starts_with(|c: char| c.is_ascii_lowercase())).cloned().collect()
}

/// A few words, one of the listed ones, and a sign-off, a greeting or another sentence right behind it.
fn around(words: &[String], n: usize, random: &mut Random) -> Vec<String> {
    (0..n)
        .map(|_| {
            let word = random.pick(words).clone();
            let (end, name) = (*random.pick(ENDS), *random.pick(NAMES));
            match random.below(4) {
                0 => format!("We {} {word} {end}, {name}", random.pick(&["were at", "went", "found it", "had"])),
                1 => format!("{} {name} {word} {}.", random.pick(GREETINGS), random.pick(&["Dana", "we are late", "you coming", "it is"])),
                2 => format!("We are late. {end} {word} {name}."),
                _ => {
                    let bodies: Vec<&str> = (0..6).map(|_| *random.pick(BODIES)).collect();
                    let at = random.below(6);
                    format!("Hi Dana. {}. {word} {}. {}.", bodies[..at].join(". "), bodies[at], bodies[at..].join(". "))
                }
            }
        })
        .collect()
}

/// The texts of the tests that lay out a mail.
pub fn tests() -> Vec<String> {
    strings(include_str!("../../../../crates/inflect-text/tests/letter_tests.rs"))
}

pub fn all(module: &Module, random: &mut Random) -> Vec<String> {
    let mut found = tests();
    found.extend(module.literals().iter().cloned());
    found.extend(texts::fixtures());
    found.extend(mails(4_000, random));
    let mut all = texts::with_changed_copies(found, 15_000, random);
    all.extend(mails(20_000, random));
    let words = listed(module);
    let sent = mails(4_000, random);
    all.extend(with_words(&sent, &words, 30_000, random));
    all.extend(around(&words, 60_000, random));
    all
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let all = all(module, &mut random);
    let mails: Vec<Mail> = all
        .iter()
        .map(|text| Mail {
            text: text.clone(),
            to_mail: !random.one_in(4),
            account: (*random.pick(ACCOUNTS)).to_owned(),
            edited: if random.one_in(8) { random.pick(&all[..5_000]).clone() } else { String::new() },
        })
        .collect();
    module.case("written", mails, |mail| {
        let own = OwnName::from_account(&mail.account);
        let letter = Letter::read(&mail.text, mail.to_mail, own.as_ref());
        Written {
            body: letter.body().to_owned(),
            same: lay_out_letter(&mail.text, mail.to_mail, own.as_ref()),
            edited: letter.write(&mail.edited),
        }
    });
    module.case("signed_name", all.iter().cloned(), |text| signed_name(text, false));
    module.case("signed_name_in_a_mail", all.iter().cloned(), |text| signed_name(text, true));
    module.case("sign_off_start", all, |text| sign_off_start(text));
}
