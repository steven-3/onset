//! Scores code said out loud.
//!
//!   cargo run -p inflect-text --example spoken_code -- FILE.tsv [--show]
//!
//! Reads rows of place, words as said and the finished text; "=" says that no word may become a
//! sign (`fixtures/spoken-code`). `--show` prints the rows that come out wrong. With `--lines
//! PLACE`, reads one text per line instead and prints each that changes.

use inflect_core::{CodePlace, Mode};
use inflect_text::{
    Formatting, VocabMatcher, is_command_line, polish_for_place, smart_rules_fired,
};

fn mode(place: CodePlace) -> Mode {
    if place == CodePlace::Prose {
        Mode::clean()
    } else {
        Mode::prompt()
    }
}

fn write(said: &str, place: CodePlace) -> String {
    polish_for_place(
        said,
        &mode(place),
        &VocabMatcher::default(),
        Formatting::Smart,
        place,
    )
    .expect("polish")
    .text
}

fn place(name: &str) -> CodePlace {
    match name {
        "term" => CodePlace::Terminal,
        "code" => CodePlace::Code,
        _ => CodePlace::Prose,
    }
}

/// The words that may stand for a sign, and the signs.
fn signs(text: &str) -> (usize, usize) {
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| {
            [
                "dot",
                "dash",
                "slash",
                "at",
                "underscore",
                "camel",
                "snake",
                "kebab",
                "host",
            ]
            .iter()
            .any(|sign| word.eq_ignore_ascii_case(sign))
        })
        .count();
    let marks = text.matches(['/', '_', '@']).count() + text.matches("--").count();
    (words, marks)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = std::fs::read_to_string(&args[0]).expect("a file");
    if args.get(1).is_some_and(|arg| arg == "--lines") {
        let place = place(args.get(2).map_or("prose", String::as_str));
        let mode = mode(place);
        for line in text.lines() {
            let fired = smart_rules_fired(line, &mode, &VocabMatcher::default()).expect("polish");
            let command = is_command_line(line, &mode, Formatting::Smart, place);
            if command
                || fired
                    .iter()
                    .any(|rule| ["code", "command", "halves"].contains(rule))
            {
                println!("- {line}\n+ {}", write(line, place));
            }
        }
        return;
    }
    let show = args.iter().any(|arg| arg == "--show");
    let (mut right, mut wanted, mut quiet, mut traps) = (0, 0, 0, 0);
    for line in text.lines().filter(|line| !line.starts_with('#')).skip(1) {
        let [at, said, want] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("three columns: {line}");
        };
        let got = write(said, place(at));
        let trap = want == "=";
        let good = if trap {
            signs(&got) == signs(said)
        } else {
            got == want
        };
        if trap {
            traps += 1;
            quiet += usize::from(good);
        } else {
            wanted += 1;
            right += usize::from(good);
        }
        if show && !good {
            println!("{at}\t{said}\n\t{got}\n\t{want}");
        }
    }
    println!("written right {right} of {wanted}, traps left alone {quiet} of {traps}");
}
