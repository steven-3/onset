use inflect_core::{Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{Formatting, FuzzyStrictness, VocabMatcher, polish_with_matcher};
use std::env;
use std::io::{self, Read};
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mut mode_name = String::from("clean");
    let mut strictness = FuzzyStrictness::Balanced;
    let mut vocab = Vec::new();
    let mut text_parts = Vec::new();
    let mut formatting = Formatting::Smart;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mode" | "-m" => {
                mode_name = args.next().ok_or_else(|| {
                    "missing value for --mode (raw|clean|professional)".to_owned()
                })?;
            }
            "--strictness" => {
                let value = args.next().ok_or_else(|| {
                    "missing value for --strictness (off|strict|balanced)".to_owned()
                })?;
                strictness = match value.to_ascii_lowercase().as_str() {
                    "off" => FuzzyStrictness::Off,
                    "strict" => FuzzyStrictness::Strict,
                    "balanced" => FuzzyStrictness::Balanced,
                    _ => return Err(format!("unknown strictness '{value}'")),
                };
            }
            "--vocab" | "-v" => {
                let spec = args.next().ok_or_else(|| {
                    "missing value for --vocab (term or term=alias1,alias2)".to_owned()
                })?;
                vocab.push(parse_vocab_spec(&spec, vocab.len()));
            }
            "--plain" => formatting = Formatting::Plain,
            "--help" | "-h" => {
                eprintln!(
                    "usage: polish [--mode raw|clean|professional] [--plain] [--strictness off|strict|balanced] [--vocab term=alias1,alias2]... [TEXT]"
                );
                return Ok(());
            }
            _ => text_parts.push(arg),
        }
    }

    let mode = match mode_name.to_ascii_lowercase().as_str() {
        "raw" => Mode::raw(),
        "clean" => Mode::clean(),
        "professional" | "pro" => Mode::professional(),
        other => {
            return Err(format!(
                "unknown mode '{other}' (expected raw, clean, or professional)"
            ));
        }
    };

    let input = if text_parts.is_empty() {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| format!("failed to read stdin: {e}"))?;
        buf
    } else {
        text_parts.join(" ")
    };

    let matcher = VocabMatcher::compile_with_strictness(&vocab, strictness);
    let polished =
        polish_with_matcher(&input, &mode, &matcher, formatting).map_err(|e| e.to_string())?;
    println!("{polished}");
    Ok(())
}

fn parse_vocab_spec(spec: &str, idx: usize) -> VocabEntry {
    let (term, heard_as) = match spec.split_once('=') {
        Some((t, aliases)) => (
            t.trim().to_owned(),
            aliases
                .split(',')
                .map(|a| a.trim().to_owned())
                .filter(|a| !a.is_empty())
                .collect(),
        ),
        None => (spec.trim().to_owned(), Vec::new()),
    };

    VocabEntry {
        id: VocabId::new(format!("cli-{idx}")),
        term,
        heard_as,
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }
}
