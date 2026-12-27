use crate::table::Module;
use crate::text_smart_numbers::asked;
use crate::texts::Random;

use open_text::smart::lists::{drop_corrected, end_items, format_lists, keep_marker_pauses};

const COUNTED: [[&str; 10]; 3] = [
    ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"],
    [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
    ],
    [
        "firstly", "secondly", "thirdly", "fourthly", "fifthly", "sixthly", "seventhly", "eighthly",
        "ninthly", "tenthly",
    ],
];

/// The marker of item `at` in one of the ways people count.
fn marker(family: usize, at: usize, random: &mut Random) -> String {
    let word = |table: usize| COUNTED[table][at % 10];
    match family {
        0 => word(0).to_owned(),
        1 => word(1).to_owned(),
        2 => word(2).to_owned(),
        3 => (at + 1).to_string(),
        4 => format!("number {}", word(0)),
        5 => format!("{} {}", random.pick(&["step", "point", "item", "task"]), word(0)),
        6 => format!(
            "{}{} thing{}",
            random.pick(&["", "the "]),
            word(1),
            random.pick(&["", " is", " is to"])
        ),
        7 => char::from(b'A' + (at % 12) as u8).to_string(),
        8 => (*random.pick(&["bullet", "next bullet", "bullet point", "new bullet point"])).to_owned(),
        _ => (*random.pick(&["next", "finally", "lastly", "last thing", "final thing"])).to_owned(),
    }
}

fn dictations(module: &Module) -> Vec<String> {
    const BEFORE: &[&str] = &[
        "", "", "Here's three things you should do.", "Two bugs", "Here are the steps:", "The plan is",
        "I need you to", "We met. It went well. Three things.", "Okay, so", "Four people came.",
        "There are two options!", "Do these.", "My agenda. Today we talk about it. Then,", "Add 2",
        "Five minutes left,", "What do I need?", "It costs",
    ];
    const ITEMS: &[&str] = &[
        "book the room", "send the invite", "we ship it", "the menu flickers", "milk", "is red",
        "update the page to fix the price", "fix the page", "it is slow. It takes forever", "I'm tired",
        "remove the footer for good", "check it. This is urgent", "of them", "write the docs for print it",
        "more thing", "call Ann, then Bob", "to open the app", "is to open the app", "iPhone case",
        "\u{201c}quoted\u{201d} text", "a", "", "add three tests", "eggs. Because we eat",
    ];
    const PAUSES: &[&str] = &[
        "", "", ",", ",", ",", ".", ".", ":", ";", ")", ", um,", ", uh", ",\n", "!", "?",
    ];
    const BACK: &[&str] = &[
        ". No,", ", no wait,", ". Sorry,", ", i mean", ". Wait, no,", ". Scratch that,", ", actually,",
        ". Make that", ", oh sorry", " no", ". No, actually",
    ];
    const LINKS: &[&str] = &["", "", "", "", "and ", "then ", "or ", "And ", "(", "the ", "by ", "to "];
    const AFTER: &[&str] = &[
        "", ".", ".", ". Let me know if that works.", " let me know", " thanks", ". That's all.",
        ". It works.", ".\nThank you", " please let me know", "!", ". We talk tomorrow",
    ];
    let asked = asked(module);
    let mut random = module.random();
    (0..110_000)
        .map(|_| {
            let mut text = if random.one_in(5) {
                format!("{} {}", random.pick(&asked), random.pick(&asked))
            } else {
                (*random.pick(BEFORE)).to_owned()
            };
            let family = random.below(9);
            // Most lists have one kind of pause before each marker and one after.
            let (before, after) = (*random.pick(PAUSES), *random.pick(PAUSES));
            let mut at = usize::from(random.one_in(9));
            for item in 0..2 + random.below(4) {
                let odd = random.one_in(7);
                if item > 0 {
                    text.push_str(if odd { random.pick(PAUSES) } else { before });
                }
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push(' ');
                }
                if random.one_in(4) {
                    text.push_str(random.pick(LINKS));
                }
                let mut said = marker(if random.one_in(9) { random.below(10) } else { family }, at, &mut random);
                if before != "," && !random.one_in(3) {
                    said[..1].make_ascii_uppercase();
                }
                text.push_str(&said);
                text.push_str(if odd { random.pick(PAUSES) } else { after });
                text.push(' ');
                if random.one_in(6) {
                    text.push_str(random.pick(&asked));
                    text.push(' ');
                }
                text.push_str(random.pick(ITEMS));
                match random.below(12) {
                    0 => text.push_str(random.pick(BACK)),
                    1 => at += 2,
                    2 => {}
                    _ => at += 1,
                }
            }
            text.push_str(random.pick(AFTER));
            text
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut texts = dictations(module);
    texts.extend(module.texts());
    module.case("format_lists", texts.iter().cloned(), |text| {
        format_lists(text)
    });
    module.case("drop_corrected", texts.iter().cloned(), |text| {
        drop_corrected(text)
    });
    module.case("keep_marker_pauses", texts.iter().cloned(), |text| {
        keep_marker_pauses(text)
    });
    let lines = texts.iter().map(|text| {
        let list = format_lists(text);
        list.unwrap_or_else(|| text.clone())
    });
    module.case("end_items", lines, |text| end_items(text));
}
