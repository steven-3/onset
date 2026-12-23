//! The word rules on invented dictations: each fixture row is cut as written, or left alone.

use inflect_core::Mode;
use inflect_text::{Formatting, polish_with_rules};

const CASES: &str = include_str!("../../../fixtures/cleanup/word-rules.tsv");

#[test]
fn word_rules_cut_what_must_go_and_leave_what_must_stay() {
    let mode = Mode::clean();
    let mut wrong = Vec::new();
    let mut count = 0;
    for line in CASES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("id\t"))
    {
        let cells: Vec<&str> = line.split('\t').collect();
        let [id, _, input, expected] = cells[..] else {
            panic!("a row has four cells: {line}");
        };
        let want = if expected == "=" { input } else { expected };
        let got = polish_with_rules(input, &mode, &[], Formatting::Smart).unwrap();
        count += 1;
        if got != want {
            wrong.push(format!("{id}\n  in   {input}\n  want {want}\n  got  {got}"));
        }
        let again = polish_with_rules(&got, &mode, &[], Formatting::Smart).unwrap();
        if again != got {
            wrong.push(format!("{id} changes on a second pass\n  {got}\n  {again}"));
        }
    }
    assert!(count > 150);
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
