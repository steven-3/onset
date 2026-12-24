//! The Prompt mode with a real model, over the invented requests in fixtures/styles. Needs a
//! model, so it runs only when asked:
//!
//!   PROMPT_MODEL=apple INFLECT_APPLE_WORKER=<helper> \
//!     cargo test -p inflect-engine --test prompt_models -- --ignored --nocapture
//!   PROMPT_MODEL=<file.gguf> INFLECT_LLM_WORKER=<helper> ...
//!
//! `PROMPT_SET` names another file of the same shape, and `PROMPT_ANSWERS` a file that takes the
//! model's own answers.

use inflect_core::{CodePlace, LlmProvider, LlmRequest, Mode, ProviderId};
use inflect_llm::LocalLlamaProvider;
use inflect_text::{Formatting, VocabMatcher, prompt_draft_for_place, prompt_instructions};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[test]
#[ignore = "needs a language model"]
fn a_prompt_keeps_most_terms_whatever_the_model_writes() {
    let model = std::env::var("PROMPT_MODEL").expect("PROMPT_MODEL");
    let leads = model == "apple";
    let provider = if leads {
        LocalLlamaProvider::apple().expect("INFLECT_APPLE_WORKER")
    } else {
        LocalLlamaProvider::new(ProviderId::local(), PathBuf::from(model))
    };
    let system = prompt_instructions(leads).to_owned();
    let ask = |user: &str, max_tokens: u32| -> (String, Duration) {
        let asked = Instant::now();
        let request = LlmRequest {
            system_prompt: system.clone(),
            user_prompt: user.to_owned(),
            max_tokens,
            temperature: 0.0,
            deadline: asked + Duration::from_secs(60),
        };
        let answer = provider.complete(&request, &mut |_| {}).expect("an answer");
        (answer.text, asked.elapsed())
    };
    ask("", 1);

    let set = std::env::var("PROMPT_SET").unwrap_or_else(|_| {
        format!(
            "{}/../../fixtures/styles/requests.tsv",
            env!("CARGO_MANIFEST_DIR")
        )
    });
    let set = std::fs::read_to_string(set).expect("the requests");
    let matcher = VocabMatcher::compile(&[]);
    let (mut lost, mut answers, mut took) = (Vec::new(), String::new(), Vec::new());
    let mut terms = 0;
    for line in set
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("id\t"))
    {
        let mut cells = line.split('\t');
        let (id, said) = (cells.next().unwrap(), cells.next().unwrap());
        let keep = cells.next().unwrap_or_default();
        let (draft, _) = prompt_draft_for_place(
            said,
            &Mode::prompt(),
            &matcher,
            Formatting::Smart,
            CodePlace::Code,
        )
        .unwrap();
        let mut wrote = HashMap::new();
        let mut after_release = Duration::ZERO;
        let asks = draft.asks(leads, false);
        for (at, source) in asks.iter().enumerate() {
            let (text, time) = ask(source, 400);
            // The lines before the last ones are written while the key is held.
            if at + 2 >= asks.len() {
                after_release += time;
            }
            let _ = writeln!(
                answers,
                "{}\t{}",
                source.replace('\n', "\\n"),
                text.replace('\n', "\\n")
            );
            wrote.insert(source.clone(), text);
        }
        if !asks.is_empty() {
            took.push(after_release);
        }
        let prompt =
            draft.with_answers(leads, false, |source| wrote.get(source).map(String::as_str));
        println!(
            "== {id} {} ms, {:?}\n{}",
            after_release.as_millis(),
            prompt.refused,
            prompt.text
        );
        for term in keep.split(" | ").filter(|term| !term.is_empty()) {
            terms += 1;
            if !holds(&prompt.text, term) {
                lost.push(format!("{id}: {term}"));
            }
        }
    }
    took.sort_unstable();
    println!(
        "after release: median {} ms, longest {} ms",
        took[took.len() / 2].as_millis(),
        took[took.len() - 1].as_millis()
    );
    if let Ok(path) = std::env::var("PROMPT_ANSWERS") {
        std::fs::write(path, answers).unwrap();
    }
    println!(
        "{} of {terms} terms not found as written:\n{}",
        lost.len(),
        lost.join("\n")
    );
    // Some are said another way: "don't add a library" for "not adding libraries".
    assert!(lost.len() * 20 <= terms);
}

/// The words of `term` stand in a row in `text`, whatever is between them.
fn holds(text: &str, term: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.replace('’', "'")
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|word| !word.is_empty())
            .map(|word| {
                word.trim_end_matches("ing")
                    .trim_end_matches('s')
                    .to_owned()
            })
            .collect()
    };
    let (text, term) = (words(text), words(term));
    text.windows(term.len()).any(|run| run == term.as_slice())
}
