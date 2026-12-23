//! Scores the local rewrite against fixtures/formatting/cases.tsv, through the real engine and
//! the real language model helper, once with smart formatting on and once with it off.
//!
//!   INFLECT_HOME=<scratch> INFLECT_MODELS_DIR=<models> INFLECT_LLM_WORKER=<helper> \
//!     score_rewrite [--mode professional] [--cases fixtures/formatting/cases.tsv]
//!
//! A positive case is exact when the rewrite equals the expected Clean text, and close when it
//! does once a full stop that ends a line is ignored: the Professional mode ends sentences.
//! Its formatting is kept when the rewrite has the expected lines, numbered where expected,
//! as many quotation marks, and every word or number the formatting wrote that the transcript
//! did not hold ("Kaitlyn", "3:30", "$25").
//! A negative case counts as a false change when the rewrite with smart formatting on differs
//! from the rewrite with it off, and as added formatting when the difference adds a line,
//! a numbered line, a quotation mark or a number. The helper samples with a fixed seed, so the
//! same prompt gives the same answer, and a difference comes from the setting.

use inflect_core::{DataPaths, ModeId, VocabEntry, VocabId, VocabSource};
use inflect_engine::{Engine, PolishRun};
use std::path::PathBuf;
use std::process::ExitCode;

struct Case {
    id: String,
    kind: String,
    input: String,
    expected: Option<String>,
}

fn main() -> ExitCode {
    let mut mode = ModeId::new("professional");
    let mut path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/formatting/cases.tsv");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mode" => mode = ModeId::new(args.next().unwrap_or_default()),
            "--cases" => path = PathBuf::from(args.next().unwrap_or_default()),
            _ => {}
        }
    }
    match run(&mode, &path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(mode: &ModeId, path: &PathBuf) -> Result<(), String> {
    let cases = read_cases(path)?;
    let engine =
        Engine::new(DataPaths::resolve().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    engine
        .create_vocab(VocabEntry {
            id: VocabId::new("notesector"),
            term: "NoteSector".to_owned(),
            heard_as: vec!["note sector".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .map_err(|e| e.to_string())?;

    let polish_all = |smart: bool| -> Result<Vec<PolishRun>, String> {
        let mut settings = engine.settings();
        settings.smart_formatting = smart;
        engine
            .update_settings(settings)
            .map_err(|e| e.to_string())?;
        cases
            .iter()
            .map(|case| {
                engine
                    .polish_text(&case.input, Some(mode), Some(10_000))
                    .map_err(|e| format!("{}: {e}", case.id))
            })
            .collect()
    };
    // One throwaway request so the helper's start-up is not in the first case.
    let _ = engine.polish_text("warm up the model", Some(mode), Some(30_000));
    let on = polish_all(true)?;
    let off = polish_all(false)?;
    let _ = engine.shutdown();

    let (mut positives, mut exact, mut close, mut negatives, mut false_changes) = (0, 0, 0, 0, 0);
    let (mut kept, mut added) = (0, 0);
    let (mut used_llm, mut llm_ms) = (0, Vec::new());
    for ((case, on), off) in cases.iter().zip(&on).zip(&off) {
        used_llm += usize::from(on.used_llm);
        llm_ms.extend(on.llm_ms);
        let how = if on.used_llm {
            "model".to_owned()
        } else {
            format!(
                "rules ({})",
                on.fallback_reason.as_deref().unwrap_or("no model")
            )
        };
        let label = match &case.expected {
            Some(expected) => {
                positives += 1;
                let format_kept = formatting_kept(&case.input, expected, &on.final_text);
                kept += usize::from(format_kept);
                if !format_kept {
                    println!("  formatting not kept: {}", case.id);
                }
                if &on.final_text == expected {
                    exact += 1;
                    "exact"
                } else if without_line_stops(&on.final_text) == without_line_stops(expected) {
                    close += 1;
                    "close"
                } else {
                    "MISS "
                }
            }
            None => {
                negatives += 1;
                if on.final_text == off.final_text {
                    "same "
                } else {
                    false_changes += 1;
                    if adds_formatting(&off.final_text, &on.final_text) {
                        added += 1;
                        println!("  formatting added: {}", case.id);
                    }
                    "FALSE"
                }
            }
        };
        println!("{label} {:6} {:9} {how}", case.id, case.kind);
        println!("        in:   {}", case.input);
        println!("        on:   {}", on.final_text.replace('\n', "\\n"));
        if case.expected.is_none() || label != "exact" {
            println!("        off:  {}", off.final_text.replace('\n', "\\n"));
        }
        if let Some(expected) = &case.expected
            && label == "MISS "
        {
            println!("        want: {}", expected.replace('\n', "\\n"));
        }
    }
    llm_ms.sort_unstable();
    let median = llm_ms.get(llm_ms.len() / 2).copied().unwrap_or_default();
    println!(
        "SCORE mode={mode} positives_exact={exact}/{positives} close={close} formatting_kept={kept}/{positives} false_changes={false_changes}/{negatives} formatting_added={added}/{negatives} model_accepted={used_llm}/{} median_llm_ms={median} cases_run={}",
        cases.len(),
        cases.len()
    );
    Ok(())
}

fn layout(text: &str) -> Vec<char> {
    text.trim()
        .lines()
        .map(|line| {
            let line = line.trim();
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            if line.is_empty() {
                ' '
            } else if digits > 0 && line[digits..].starts_with(". ") {
                'n'
            } else {
                't'
            }
        })
        .collect()
}

fn tokens(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|t| {
            t.trim_matches(|c: char| !c.is_alphanumeric() && c != '$' && c != '%')
                .to_lowercase()
        })
        .filter(|t| !t.is_empty())
        .collect()
}

fn quote_marks(text: &str) -> usize {
    text.chars()
        .filter(|c| matches!(c, '"' | '\u{201c}' | '\u{201d}'))
        .count()
}

fn formatting_kept(input: &str, expected: &str, output: &str) -> bool {
    let said = tokens(input);
    let written = tokens(output);
    layout(expected) == layout(output)
        && quote_marks(output) >= quote_marks(expected)
        && tokens(expected)
            .iter()
            .filter(|t| !said.contains(t))
            .all(|t| written.contains(t))
}

fn adds_formatting(off: &str, on: &str) -> bool {
    let numbers = |text: &str| {
        tokens(text)
            .iter()
            .filter(|t| t.bytes().any(|b| b.is_ascii_digit()))
            .count()
    };
    let numbered = |text: &str| layout(text).iter().filter(|c| **c == 'n').count();
    on.matches('\n').count() > off.matches('\n').count()
        || numbered(on) > numbered(off)
        || quote_marks(on) > quote_marks(off)
        || numbers(on) > numbers(off)
}

fn without_line_stops(text: &str) -> String {
    text.lines()
        .map(|line| line.trim_end().trim_end_matches('.'))
        .collect::<Vec<_>>()
        .join("\n")
}

fn read_cases(path: &PathBuf) -> Result<Vec<Case>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut cases = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#')).skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        let [id, kind, _source, input, expected] = cols[..] else {
            return Err(format!("bad line: {line}"));
        };
        cases.push(Case {
            id: id.to_owned(),
            kind: kind.to_owned(),
            input: input.to_owned(),
            expected: (expected != "=").then(|| expected.replace("\\n", "\n")),
        });
    }
    Ok(cases)
}
