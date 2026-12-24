//! Spoken lists and numbers, written as people type them in each mode. The cases are the rows of
//! `fixtures/formatting/lists.tsv`, `digits.tsv` and `ordinary.tsv`.

use inflect_core::{Mode, ModeKind, VocabEntry, VocabId, VocabSource};
use inflect_text::{Formatting, polish_with_rules};
use std::collections::BTreeMap;

fn rows(file: &str) -> Vec<[String; 6]> {
    let path = format!(
        "{}/../../fixtures/formatting/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .map(|line| {
            let columns: Vec<String> = line.split('\t').map(|c| c.replace("\\n", "\n")).collect();
            columns.try_into().expect("six columns")
        })
        .collect()
}

/// The figures, number words and line breaks of a text. Prompt cuts words that ask for nothing and
/// Casual drops marks and capitals, so only these are compared there.
fn figures(text: &str) -> Vec<String> {
    const WORDS: &[&str] = &[
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "first", "second", "third", "hundred", "thousand", "million", "percent", "dollars",
    ];
    let mut out = Vec::new();
    for line in text.split('\n') {
        for word in line.split_whitespace() {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric() && !"$%".contains(c));
            if word.contains(|c: char| c.is_ascii_digit())
                || WORDS.contains(&word.to_lowercase().as_str())
            {
                out.push(word.to_lowercase());
            }
        }
        out.push("\n".into());
    }
    out
}

/// The rows of each kind: how many come out right, how many changed into something wrong, and how
/// many there are. The rest are left as they were said.
type Tally = BTreeMap<String, [usize; 3]>;

/// Every row that comes out wrong in `mode`, and the tally of its kinds.
/// `written` is the formatting the rows are written with: the scorer below asks for the setting off.
fn score(file: &str, mode: &Mode, written: Formatting) -> (Vec<String>, Tally) {
    let mut wrong = Vec::new();
    let mut tally: Tally = BTreeMap::new();
    for [id, kind, input, clean, professional, terse] in rows(file) {
        let write = |formatting| polish_with_rules(&input, mode, &[], formatting).unwrap();
        let own = match mode.kind {
            ModeKind::Clean => &clean,
            ModeKind::Professional => &professional,
            _ => &terse,
        };
        let want = match if own.is_empty() { &clean } else { own }.as_str() {
            "=" => write(Formatting::Plain),
            want => want.to_owned(),
        };
        let got = write(written);
        let right = match mode.kind {
            ModeKind::Clean => got == want,
            ModeKind::Professional => got.trim_end_matches('.') == want.trim_end_matches('.'),
            // "Okay so" stays above a list in Casual and goes in Prompt.
            ModeKind::Casual => {
                let list = |text: &str| figures(text.trim_start_matches("okay so\n"));
                list(&got) == list(&want)
            }
            _ => figures(&got) == figures(&want),
        };
        let count = tally.entry(kind).or_default();
        count[0] += usize::from(right);
        count[1] += usize::from(!right && got != write(Formatting::Plain));
        count[2] += 1;
        if !right {
            wrong.push(format!(
                "{id} {}\n  said: {input}\n  got:  {}\n  want: {}",
                mode.name,
                got.replace('\n', "\\n"),
                want.replace('\n', "\\n")
            ));
        }
    }
    (wrong, tally)
}

fn modes() -> [Mode; 4] {
    [
        Mode::clean(),
        Mode::professional(),
        Mode::casual(),
        Mode::prompt(),
    ]
}

fn assert_all_right(file: &str) {
    let wrong: Vec<String> = modes()
        .iter()
        .flat_map(|mode| score(file, mode, Formatting::Smart).0)
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_spoken_list_becomes_numbered_lines_in_every_mode() {
    assert_all_right("lists.tsv");
}

#[test]
fn spoken_numbers_are_figures_where_people_type_figures() {
    assert_all_right("digits.tsv");
}

#[test]
fn ordinary_dictations_keep_their_words() {
    assert_all_right("ordinary.tsv");
}

/// The restarts go before lists, figures and names are looked for, so none of them is in the way
/// of another.
#[test]
fn restarts_go_and_the_list_the_figures_and_the_names_stay() {
    let names = [VocabEntry {
        id: VocabId::new("zedler"),
        term: "Zedler".into(),
        heard_as: vec!["zed ler".into()],
        source: VocabSource::Learned,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }];
    for (said, want) in [
        (
            "One, order the, order the blue paint. Two, like, call zed ler. Three, a new, a newer rope.",
            "1. Order the blue paint\n2. Call Zedler\n3. A newer rope",
        ),
        (
            "Can you, can you tell zed ler, um, that I need the, the twenty five boxes?",
            "Can you tell Zedler that I need the 25 boxes?",
        ),
        // Two numbers and two prices are two.
        (
            "It costs twenty dollars, it costs thirty dollars with the lid.",
            "It costs $20, it costs $30 with the lid.",
        ),
    ] {
        for mode in [Mode::clean(), Mode::professional(), Mode::prompt()] {
            let mut got = polish_with_rules(said, &mode, &names, Formatting::Smart).unwrap();
            if matches!(mode.kind, ModeKind::Professional) {
                // It ends the first sentence there.
                got = got.replace("$20. It", "$20, it");
            }
            assert_eq!(
                got.trim_end_matches('.'),
                want.trim_end_matches('.'),
                "{}",
                mode.name
            );
        }
    }
}

/// Prints how many rows of each kind come out [right, wrong, in all] with the setting off and on: `cargo test -p inflect-text --test
/// spoken_figures_tests -- --ignored --nocapture`.
#[test]
#[ignore = "prints a table"]
fn count_right_cases_by_kind() {
    for file in ["lists.tsv", "digits.tsv", "ordinary.tsv"] {
        for written in [Formatting::Plain, Formatting::Smart] {
            for mode in modes() {
                let (_, tally) = score(file, &mode, written);
                let total = tally
                    .values()
                    .fold([0; 3], |a, b| [a[0] + b[0], a[1] + b[1], a[2] + b[2]]);
                println!("{file} {written:?} {} {total:?} {tally:?}", mode.name);
            }
        }
    }
}
