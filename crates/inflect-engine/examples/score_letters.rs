//! Writes the dictated mails of fixtures/letters through the real engine and, when one is
//! installed, the real language model helper, and counts what came out.
//!
//!   INFLECT_HOME=<scratch> INFLECT_MODELS_DIR=<models> INFLECT_LLM_WORKER=<helper> \
//!     score_letters [--held-out | --all] [--rules] [--file cases.tsv]
//!
//! It reads the mails to work with (W) unless told otherwise. `--rules` gives the model no time.
//!
//! laid_out: the greeting and the sign-off stand on their lines as the case has them, every
//!           list line is there, and each paragraph of the body starts where it may.
//! lost:     words of the wanted mail that are not in the one written, "don't" as "do not".
//! added:    words in the mail that are neither said nor wanted.
//! left:     words said and written that the wanted mail does without.

use inflect_core::{AppContext, DataPaths, ModeId};
use inflect_engine::Engine;
use inflect_text::OwnName;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let file = args
        .iter()
        .position(|arg| arg == "--file")
        .and_then(|at| args.get(at + 1).cloned())
        .unwrap_or_else(|| {
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/letters/cases.tsv"
            )
            .to_owned()
        });
    let table = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
    let engine = DataPaths::resolve()
        .and_then(Engine::new)
        .map_err(|e| e.to_string())?;
    let mode = ModeId::professional();
    let wait_ms = if has("--rules") { 1 } else { 10_000 };
    // The helper's start is not in the first case.
    let _ = engine.polish_text("warm up the model", Some(&mode), Some(wait_ms.max(30_000)));

    let (mut count, mut laid_out, mut lost, mut added, mut left) = (0, 0, 0, 0, 0);
    let (mut whole, mut partly) = (0, 0);
    let mut times = Vec::new();
    for line in table.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        let [id, to, account, said, wanted] = cells[..] else {
            continue;
        };
        let held_out = id.starts_with('H');
        if line.starts_with('#') || id == "id" || (held_out != has("--held-out") && !has("--all")) {
            continue;
        }
        let named =
            OwnName::from_account(account).and_then(|name| name.put_right(said, to == "mail"));
        let run = engine
            .polish_text_for(
                named.as_deref().unwrap_or(said),
                Some(&mode),
                Some(wait_ms),
                (to == "mail").then(|| AppContext {
                    bundle_id: Some("com.apple.mail".to_owned()),
                    ..AppContext::default()
                }),
            )
            .map_err(|e| format!("{id}: {e}"))?;
        let wanted = wanted.replace("\\n", "\n");
        let wrote = &run.final_text;
        let fits = has_the_shape(&wanted, wrote);
        let missing = without(&words(&wanted), &words(wrote));
        let spare = without(&words(wrote), &words(&wanted));
        let new = without(&spare, &words(said));
        let kept = without(&spare, &new);
        count += 1;
        laid_out += usize::from(fits);
        lost += missing.len();
        added += new.len();
        left += kept.len();
        whole += usize::from(run.used_llm && run.fallback_reason.is_none());
        partly += usize::from(run.used_llm && run.fallback_reason.is_some());
        times.push(run.total_ms);
        println!(
            "== {id} {} lost={missing:?} added={new:?} left={kept:?} rules_ms={} total_ms={} {}\n{wrote}\n",
            if fits { "ok" } else { "SHAPE" },
            run.rules_ms,
            run.total_ms,
            run.fallback_reason.as_deref().unwrap_or("")
        );
        if run.fallback_reason.is_some()
            && let Some(model) = &run.model_text
        {
            println!("   model: {}\n", model.replace('\n', "\\n"));
        }
    }
    let _ = engine.shutdown();
    times.sort_unstable();
    println!(
        "SCORE mails={count} laid_out={laid_out} lost={lost} added={added} left={left} model_whole={whole} model_partly={partly} median_ms={} slowest_ms={}",
        times.get(times.len() / 2).copied().unwrap_or_default(),
        times.last().copied().unwrap_or_default()
    );
    Ok(())
}

fn has_the_shape(wanted: &str, wrote: &str) -> bool {
    let parts = |text: &str| -> Vec<String> { text.split("\n\n").map(str::to_owned).collect() };
    let least = parts(&wanted.replace('¦', " "));
    let most = parts(&wanted.replace('¦', "\n\n"));
    let got = parts(wrote);
    let list_lines = |text: &str| {
        text.lines()
            .filter(|line| line.starts_with(|c: char| c.is_ascii_digit()))
            .count()
    };
    // A mail that is only sentences has no line of its own to compare.
    let ends = least.len() == 1
        || (least[0].lines().count() > 1
            || !least[0].ends_with(',')
            || got.first() == least.first())
            && (!least[least.len() - 1].contains(",\n") || got.last() == least.last());
    let openings =
        |parts: &[String]| -> Vec<Vec<String>> { parts.iter().map(|p| opening(p)).collect() };
    let (least, most, got) = (openings(&least), openings(&most), openings(&got));
    let among = |parts: &[Vec<String>], one: &Vec<String>| {
        parts.iter().any(|part| {
            let shared = one.len() - without(one, part).len();
            shared >= one.len().min(2)
        })
    };
    ends && list_lines(wanted) == list_lines(wrote)
        && least.iter().all(|part| among(&got, part))
        && got.iter().all(|part| among(&most, part))
}

/// The first words of a paragraph. Two of them tell it, for a model may word the rest anew.
fn opening(part: &str) -> Vec<String> {
    let mut words = words(part);
    words.truncate(4);
    words
}

/// The words in lower case, "don't" as "do" and "not", and a quotation mark as a word.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('’', "'")
        .replace(['"', '“', '”'], " quotemark ")
        .replace("can't", "can not")
        .replace("won't", "will not")
        .replace("n't", " not")
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '$' | '%'))
        .map(|word| word.trim_matches('\'').to_owned())
        .filter(|word| !word.is_empty())
        .collect()
}

/// `all` without one of each word in `some`.
fn without(all: &[String], some: &[String]) -> Vec<String> {
    let mut some = some.to_vec();
    all.iter()
        .filter(|word| match some.iter().position(|other| other == *word) {
            Some(at) => {
                some.swap_remove(at);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}
