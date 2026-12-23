//! Scores smart formatting on three measures.
//!
//!   cargo run --release -p inflect-text --example score_formatting -- \
//!       [--mode clean|professional] [--all] [--out DIR] [--cases FILE]... [--everyday FILE] \
//!       [--corpus FILE]
//!
//! `--cases` (default fixtures/formatting/cases.tsv, repeatable): a positive case passes when the
//! output with smart formatting equals its expected text; a negative case (expected "=") fails
//! when the output differs from the output with smart formatting off.
//!
//! `--everyday` (default fixtures/formatting/everyday.tsv): the reviewer's everyday dictations.
//! A row is wrong when the output is neither its expected text nor its `also` text.
//!
//! `--corpus` (made by scripts/formatting/mine_corpus.py): written English, which holds no
//! spoken formatting command. Counts the items each rule changed and writes every change to
//! DIR/corpus-changes.tsv.
//!
//! Every measure also checks that smart formatting dropped no word it did not turn into
//! something: a word of the output with the setting off that is missing with it on must be a
//! list marker, a command word, a number word, a spelled letter or a word the speaker respelled.
//!
//! Prints every miss and false change, then one SCORE line per measure.

use inflect_core::{Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{Formatting, VocabMatcher, polish_with_matcher, smart_rules_fired};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Case {
    id: String,
    kind: String,
    input: String,
    expected: Option<String>,
    also: Option<String>,
}

struct Scorer {
    mode: Mode,
    matcher: VocabMatcher,
    show_all: bool,
    errors: usize,
    /// Inputs that lost a word, and the words.
    lost: Vec<(String, Vec<String>)>,
}

impl Scorer {
    fn outputs(&mut self, input: &str) -> Option<(String, String)> {
        let plain = polish_with_matcher(input, &self.mode, &self.matcher, Formatting::Plain);
        let smart = polish_with_matcher(input, &self.mode, &self.matcher, Formatting::Smart);
        match (plain, smart) {
            (Ok(plain), Ok(smart)) => {
                let lost = lost_words(&plain, &smart);
                if !lost.is_empty() {
                    self.lost.push((input.to_owned(), lost));
                }
                Some((plain, smart))
            }
            _ => {
                self.errors += 1;
                None
            }
        }
    }

    fn report(&self, label: &str, case: &Case, got: &str, want: &str, passed: bool) {
        if passed && !self.show_all {
            return;
        }
        println!("{label} {:6} in:   {}", case.id, case.input);
        println!("             got:  {}", got.replace('\n', "\\n"));
        if !passed {
            println!("             want: {}", want.replace('\n', "\\n"));
        }
    }

    fn score_cases(&mut self, path: &Path) -> Result<(), String> {
        let cases = read_tsv(path)?;
        // kind -> (cases, passed)
        let mut tally: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for case in &cases {
            let Some((plain, smart)) = self.outputs(&case.input) else {
                println!("ERROR {}", case.id);
                continue;
            };
            let (passed, want) = match &case.expected {
                Some(expected) => (&smart == expected, expected.as_str()),
                None => (smart == plain, plain.as_str()),
            };
            let entry = tally.entry(case.kind.clone()).or_default();
            entry.0 += 1;
            entry.1 += usize::from(passed);
            let label = match (&case.expected, passed) {
                (_, true) => "ok   ",
                (Some(_), false) => "MISS ",
                (None, false) => "FALSE",
            };
            self.report(label, case, &smart, want, passed);
        }
        println!();
        println!("{:10} {:>5} {:>6}", "kind", "cases", "passed");
        for (kind, (total, passed)) in &tally {
            println!("{kind:10} {total:>5} {passed:>6}");
        }
        let (pos_total, pos_passed) = tally
            .iter()
            .filter(|(kind, _)| kind.as_str() != "negative")
            .fold((0, 0), |acc, (_, (t, p))| (acc.0 + t, acc.1 + p));
        let (neg_total, neg_passed) = tally.get("negative").copied().unwrap_or_default();
        println!(
            "SCORE cases file={} mode={} positives_exact={pos_passed}/{pos_total} ({:.1}%) false_changes={}/{neg_total} cases_run={}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            self.mode.name,
            100.0 * pos_passed as f64 / pos_total.max(1) as f64,
            neg_total - neg_passed,
            cases.len(),
        );
        Ok(())
    }

    fn score_everyday(&mut self, path: &Path) -> Result<(), String> {
        let rows = read_tsv(path)?;
        // judgment -> (rows, wrong)
        let mut tally: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for row in &rows {
            let Some((plain, smart)) = self.outputs(&row.input) else {
                println!("ERROR {}", row.id);
                continue;
            };
            let want = row.expected.clone().unwrap_or_else(|| plain.clone());
            let also = row.also.as_ref().map(|a| if a == "=" { &plain } else { a });
            let passed = smart == want || also.is_some_and(|a| *a == smart);
            let entry = tally.entry(row.kind.clone()).or_default();
            entry.0 += 1;
            entry.1 += usize::from(!passed);
            self.report(
                if passed { "ok   " } else { "WRONG" },
                row,
                &smart,
                &want,
                passed,
            );
        }
        let total: usize = tally.values().map(|t| t.0).sum();
        let wrong: usize = tally.values().map(|t| t.1).sum();
        let detail = tally
            .iter()
            .map(|(kind, (n, w))| format!("{kind}={w}/{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        println!(
            "SCORE everyday mode={} wrong={wrong}/{total} ({detail})",
            self.mode.name
        );
        Ok(())
    }

    fn score_corpus(&mut self, path: &Path, out: Option<&Path>) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut changes = String::from("id\tvariant\trules\tinput\toff\tsmart\n");
        // (variant, rule) -> items changed
        let mut by_rule: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut per_variant: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        let mut sentences = 0;
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split('\t').collect();
            let [id, _source, variant, size, _triggers, input] = cols[..] else {
                return Err(format!("bad corpus line: {line}"));
            };
            let Some((plain, smart)) = self.outputs(input) else {
                continue;
            };
            let entry = per_variant.entry(variant.to_owned()).or_default();
            entry.0 += 1;
            if variant == "written" && size == "1" {
                sentences += 1;
            }
            if plain == smart {
                continue;
            }
            entry.1 += 1;
            let fired = smart_rules_fired(input, &self.mode, &self.matcher)
                .map_err(|e| format!("{id}: {e}"))?;
            for rule in &fired {
                *by_rule
                    .entry((variant.to_owned(), (*rule).to_owned()))
                    .or_default() += 1;
            }
            let _ = writeln!(
                changes,
                "{id}\t{variant}\t{}\t{input}\t{}\t{}",
                fired.join(","),
                plain.replace('\n', "\\n"),
                smart.replace('\n', "\\n")
            );
        }
        if let Some(dir) = out {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            let file = dir.join("corpus-changes.tsv");
            std::fs::write(&file, changes).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        let items: usize = per_variant.values().map(|v| v.0).sum();
        let changed: usize = per_variant.values().map(|v| v.1).sum();
        let mut rules: BTreeMap<&str, usize> = BTreeMap::new();
        for ((_, rule), n) in &by_rule {
            *rules.entry(rule.as_str()).or_default() += n;
        }
        let rule_text = rules
            .iter()
            .map(|(rule, n)| format!("{rule}={n}"))
            .collect::<Vec<_>>()
            .join(" ");
        let variant_text = per_variant
            .iter()
            .map(|(variant, (n, c))| format!("{variant}={c}/{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        println!(
            "SCORE corpus mode={} items={items} single_written_sentences={sentences} changed={changed} by_rule: {} by_variant: {variant_text}",
            self.mode.name,
            if rule_text.is_empty() {
                "none"
            } else {
                &rule_text
            },
        );
        Ok(())
    }
}

fn main() -> ExitCode {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/formatting");
    let mut mode = Mode::clean();
    let mut show_all = false;
    let mut cases: Vec<PathBuf> = Vec::new();
    let mut everyday = fixtures.join("everyday.tsv");
    let mut corpus = None;
    let mut out = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mode" => {
                mode = match args.next().as_deref() {
                    Some("professional") => Mode::professional(),
                    _ => Mode::clean(),
                }
            }
            "--all" => show_all = true,
            "--cases" => cases.extend(args.next().map(PathBuf::from)),
            "--everyday" => everyday = args.next().map(PathBuf::from).unwrap_or(everyday),
            "--corpus" => corpus = args.next().map(PathBuf::from),
            "--out" => out = args.next().map(PathBuf::from),
            other => cases.push(PathBuf::from(other)),
        }
    }
    if cases.is_empty() {
        cases.push(fixtures.join("cases.tsv"));
    }

    let mut scorer = Scorer {
        mode,
        matcher: VocabMatcher::compile(&[VocabEntry {
            id: VocabId::new("notesector"),
            term: "NoteSector".to_owned(),
            heard_as: vec!["note sector".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        }]),
        show_all,
        errors: 0,
        lost: Vec::new(),
    };
    let mut result = cases
        .iter()
        .try_for_each(|path| scorer.score_cases(path))
        .and_then(|()| scorer.score_everyday(&everyday));
    if let Some(corpus) = &corpus {
        result = result.and_then(|()| scorer.score_corpus(corpus, out.as_deref()));
    }
    if let Err(err) = result {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    for (input, words) in scorer.lost.iter().take(30) {
        println!("LOST  {words:?} in: {input}");
    }
    println!(
        "SCORE errors={} lost_word_items={}",
        scorer.errors,
        scorer.lost.len()
    );
    if scorer.errors == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Words the rules may turn into something else: list markers, command words, number words
/// and units, spelling cues.
const CONSUMED: &[&str] = &[
    "a",
    "am",
    "and",
    "begin",
    "billion",
    "cent",
    "cents",
    "close",
    "dollar",
    "dollars",
    "eight",
    "eighteen",
    "eighth",
    "eighty",
    "eleven",
    "end",
    "fifteen",
    "fifth",
    "fifty",
    "finally",
    "first",
    "firstly",
    "five",
    "forty",
    "four",
    "fourteen",
    "fourth",
    "hundred",
    "in",
    "is",
    "it's",
    "lastly",
    "line",
    "marks",
    "million",
    "new",
    "next",
    "nine",
    "nineteen",
    "ninety",
    "ninth",
    "number",
    "of",
    "oh",
    "one",
    "open",
    "paragraph",
    "paren",
    "parentheses",
    "parenthesis",
    "percent",
    "pm",
    "point",
    "quotation",
    "quotations",
    "quote",
    "quotes",
    "second",
    "secondly",
    "seven",
    "seventeen",
    "seventh",
    "seventy",
    "six",
    "sixteen",
    "sixth",
    "sixty",
    "spelled",
    "spelling",
    "spelt",
    "start",
    "ten",
    "tenth",
    "that",
    "that's",
    "then",
    "third",
    "thirdly",
    "thirteen",
    "thirty",
    "thousand",
    "three",
    "twelve",
    "twenty",
    "two",
    "uh",
    "um",
    "unquote",
    "zero",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
    "thirtieth",
];

/// The words of `plain` missing from `smart` that no rule could have consumed. A word the
/// speaker respelled counts as turned into the spelled word that replaced it.
fn lost_words(plain: &str, smart: &str) -> Vec<String> {
    let tokens = |text: &str| -> Vec<String> {
        text.split_whitespace()
            .map(|w| {
                let core = w.trim_matches(|c: char| !c.is_alphanumeric());
                let core = if core.is_empty() { w } else { core };
                core.to_lowercase()
            })
            .collect()
    };
    let (plain, mut smart) = (tokens(plain), tokens(smart));
    let mut missing = Vec::new();
    for word in plain {
        if let Some(at) = smart.iter().position(|w| *w == word) {
            smart.swap_remove(at);
        } else {
            missing.push(word);
        }
    }
    let number_like = |w: &str| w.chars().all(|c| c.is_ascii_digit() || ",.:$%".contains(c));
    // "twenty-four", "C-O-M-A" and "3.30pm" are words a rule rewrites as a whole.
    let consumed = |w: &str| {
        w.split('-')
            .all(|part| CONSUMED.contains(&part) || part.chars().count() == 1)
            || w.chars().any(|c| c.is_ascii_digit())
    };
    missing
        .into_iter()
        .filter(|w| {
            !consumed(w)
                && w.chars().count() > 1
                && !number_like(w)
                // A respelled word: an added word starts like it or shares most letters.
                && !smart.iter().any(|added| {
                    !number_like(added)
                        && (added.chars().next() == w.chars().next() || added.len() + 2 >= w.len())
                })
        })
        .collect()
}

/// Reads a fixture: comment lines start with '#', then a header row naming the columns, then
/// one row per case. Columns: id, kind (or judgment), input, expected and, optionally, also.
fn read_tsv(path: &Path) -> Result<Vec<Case>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lines = text.lines().filter(|l| !l.starts_with('#'));
    let header: Vec<&str> = lines.next().unwrap_or_default().split('\t').collect();
    let column = |names: &[&str]| header.iter().position(|h| names.contains(h));
    let (Some(id), Some(kind), Some(input), Some(expected)) = (
        column(&["id"]),
        column(&["kind", "judgment"]),
        column(&["input"]),
        column(&["expected"]),
    ) else {
        return Err(format!("{}: bad header", path.display()));
    };
    let also = column(&["also"]);
    let unescape = |s: &str| s.replace("\\n", "\n");
    let mut cases = Vec::new();
    for line in lines {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != header.len() {
            return Err(format!("{}: bad line: {line}", path.display()));
        }
        cases.push(Case {
            id: cols[id].to_owned(),
            kind: cols[kind].to_owned(),
            input: cols[input].to_owned(),
            expected: (cols[expected] != "=").then(|| unescape(cols[expected])),
            also: also
                .map(|a| cols[a])
                .filter(|a| !a.is_empty())
                .map(unescape),
        });
    }
    Ok(cases)
}
