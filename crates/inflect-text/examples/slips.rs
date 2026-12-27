//! Scores what a language model makes of the invented slips in fixtures/cleanup/slips.tsv, with
//! the instructions and the check that Onset uses.
//!
//!   cargo run -p inflect-text --example slips -- ask > prompt.txt
//!   cargo run -p inflect-text --example slips -- score answers.txt
//!
//! `ask` puts all sentences in one request, and an answer has a line for each: the id, a tab, the text.

use inflect_text::{build_correction_prompt, meant_by_model};
use std::collections::HashMap;

const CASES: &str = include_str!("../../../fixtures/cleanup/slips.tsv");

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('’', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rows = CASES
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("id\t"))
        .map(|line| {
            let [id, _, heard, want] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("a row has four cells: {line}");
            };
            (id, heard, if want == "=" { heard } else { want })
        });
    if args.first().is_some_and(|arg| arg == "ask") {
        println!(
            "{}\nHere are several transcripts at once, one on each line: an id, a tab, the transcript. \
             Treat each entirely on its own. Do not run any command. Reply with ONLY one line for \
             each, in the same form: the id, a tab, its text.\n",
            build_correction_prompt("").system
        );
        for (id, heard, _) in rows {
            println!("{id}\t{heard}");
        }
        return;
    }
    let answers = std::fs::read_to_string(&args[1]).expect("a file with the answers");
    let answers: HashMap<&str, &str> = answers
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect();
    let (mut right, mut wrong, mut refused, mut lost) = (0, 0, 0, 0);
    for (id, heard, want) in rows {
        let wrote = answers.get(id).copied().unwrap_or_default();
        let is_right = words(wrote) == words(want);
        match meant_by_model(heard, wrote) {
            Ok(_) if is_right => right += 1,
            Ok(_) => {
                wrong += 1;
                println!("WRONG {id}\n  heard {heard}\n  want  {want}\n  wrote {wrote}");
            }
            Err(reason) => {
                refused += 1;
                lost += usize::from(is_right);
                println!(
                    "REFUSED {id} {reason:?}, right {is_right}\n  heard {heard}\n  wrote {wrote}"
                );
            }
        }
    }
    println!("right {right}, wrong {wrong}, refused {refused} ({lost} of them were right)");
}
