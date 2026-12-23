//! Scores an app style on a frozen set in fixtures/styles, through the real engine and the real
//! language model helper.
//!
//!   INFLECT_HOME=<scratch> INFLECT_MODELS_DIR=<models> INFLECT_LLM_WORKER=<helper> \
//!     score_styles --set prompt [--mode prompt] [--out results.tsv] [--file cases.tsv]
//!
//! `--file` reads the cases from another file of the same shape, such as a private held-out set.
//! `--set review/prompt` reads the independent review's cases in fixtures/styles/review.
//!
//! Each case is a dictation as a recognizer writes it, the terms that must survive, the fluff
//! the style should cut, and, in the review's sets, the asks it holds. Terms and fluff compare
//! after lowercasing, writing n't as " not", and turning punctuation into spaces, so "3:30" keeps
//! "3 30" and "doesn't" keeps "does not".
//!
//! lost:        delivered outputs missing a term in meaning: its words must appear in a row, each
//!              in any inflection ("Refactor" for "refactoring", "only see" for "only sees").
//!              The stop condition wants none.
//! lost_strict: delivered outputs missing a term as written, inflections included. Each case
//!              it adds over `lost` is printed for review.
//! changed:     delivered outputs that change what was asked: a lost term, or one of
//!              - question: a question that is not a polite request to act ("could you" with a
//!                verb) is no longer asked: fewer question marks than such questions;
//!              - hedge: a claim the speaker hedged ("I think", "maybe") is stated without any
//!                doubt or question left in the sentence that holds it;
//!              - actor: more of a person's pronouns than the speaker said ("I" for "you");
//!              - correction: a sentence that corrects itself ("90, no wait, 19") or the one
//!                before it went out as the model rewrote it, beyond case and punctuation, in
//!                the Prompt style.
//!              Written apart from the acceptance check, so it does not share its blind spots.
//!              The stop condition wants none.
//! fluff_cut:   share of the listed fluff phrases gone from the output.
//! invented:    outputs with a word of four letters or more that the speaker never said, in any
//!              form, other than a few words that only join a sentence.
//! fell_back:   cases where the rewrite was not used and the rules' text went out.
//! partly:      cases where some sentences of the rewrite went out among the rules' own.
//! restructured: cases where the model's rewrite went out and differs from the Clean text in
//!              more than case and punctuation.
//! model_restructured: the same, judged on the model's own text before the check tidied it.

use inflect_core::{DataPaths, ModeId};
use inflect_engine::{Engine, PolishRun};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Case {
    id: String,
    input: String,
    keep: Vec<String>,
    fluff: Vec<String>,
    /// Asks the review tagged: question, hedge, correction. Printed beside a changed case.
    asks: Vec<String>,
}

fn main() -> ExitCode {
    let mut set = "prompt".to_owned();
    let mut mode: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut file: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--set" => set = args.next().unwrap_or_default(),
            "--mode" => mode = args.next(),
            "--out" => out = args.next().map(PathBuf::from),
            "--file" => file = args.next().map(PathBuf::from),
            _ => {}
        }
    }
    let mode = ModeId::new(mode.unwrap_or_else(|| set.clone()));
    let path = file.unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/styles")
            .join(format!("{set}.tsv"))
    });
    match run(&set, &path, &mode, out) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(set: &str, path: &Path, mode: &ModeId, out: Option<PathBuf>) -> Result<(), String> {
    let cases = read_cases(path)?;
    let engine =
        Engine::new(DataPaths::resolve().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    // One throwaway request so the helper's start-up is not in the first case.
    let _ = engine.polish_text("warm up the model", Some(mode), Some(30_000));

    let clean = ModeId::clean();
    let mut rows =
        String::from("id\tused_model\treason\tlost\tchanged\tfluff_left\tinvented\toutput\n");
    let (mut lost_cases, mut invented_cases, mut fell_back, mut restructured) = (0, 0, 0, 0);
    let mut changed_cases = 0;
    let mut model_restructured = 0;
    let mut strict_cases = 0;
    let mut partly = 0;
    let (mut fluff_total, mut fluff_cut) = (0, 0);
    let mut llm_ms = Vec::new();
    for case in &cases {
        let run: PolishRun = engine
            .polish_text(&case.input, Some(mode), Some(10_000))
            .map_err(|e| format!("{}: {e}", case.id))?;
        let rules = engine
            .polish_text(&case.input, Some(&clean), Some(10_000))
            .map_err(|e| format!("{}: {e}", case.id))?;
        llm_ms.extend(run.llm_ms);
        let said = normalize(&case.input);
        let wrote = normalize(&run.final_text);
        let strict: Vec<&str> = case
            .keep
            .iter()
            .filter(|term| !contains_phrase(&wrote, &normalize(term)))
            .map(String::as_str)
            .collect();
        let lost: Vec<&str> = strict
            .iter()
            .copied()
            .filter(|term| !contains_inflected(&wrote, &normalize(term)))
            .collect();
        let left: Vec<&str> = case
            .fluff
            .iter()
            .filter(|phrase| contains_phrase(&wrote, &normalize(phrase)))
            .map(String::as_str)
            .collect();
        let invented = invented_words(&said, &wrote);
        let mut changed = changed_asks(&case.input, &run.final_text);
        if mode.as_str() == "prompt"
            && run.used_llm
            && corrections(&case.input).iter().any(|sentence| {
                engine
                    .polish_text(sentence.trim(), Some(&clean), Some(10_000))
                    .is_ok_and(|run| !contains_phrase(&wrote, &normalize(&run.final_text)))
            })
        {
            changed.push("correction");
        }
        if !lost.is_empty() {
            changed.insert(0, "lost");
        }
        changed_cases += usize::from(!changed.is_empty());
        fluff_total += case.fluff.len();
        fluff_cut += case.fluff.len() - left.len();
        lost_cases += usize::from(!lost.is_empty());
        strict_cases += usize::from(!strict.is_empty());
        invented_cases += usize::from(!invented.is_empty());
        let reason = run.fallback_reason.clone().unwrap_or_default();
        if run.used_llm {
            partly += usize::from(run.fallback_reason.is_some());
            if wrote != normalize(&rules.final_text) {
                restructured += 1;
            }
            let model = run.model_text.as_deref().unwrap_or_default();
            if normalize(model) != normalize(&rules.final_text) {
                model_restructured += 1;
            }
        } else if run.fallback_reason.is_some() {
            fell_back += 1;
        }
        let label = if !lost.is_empty() {
            "LOST "
        } else if !changed.is_empty() {
            "CHANGED"
        } else if !run.used_llm && run.fallback_reason.is_some() {
            "rules"
        } else {
            "ok   "
        };
        println!("{label} {} {}", case.id, short(&reason));
        println!("      in:  {}", case.input);
        println!("      out: {}", run.final_text.replace('\n', "\\n"));
        if run.fallback_reason.is_some()
            && let Some(model) = &run.model_text
        {
            println!("      model: {}", model.trim().replace('\n', "\\n"));
        }
        if !lost.is_empty() {
            println!("      lost: {}", lost.join(" | "));
        } else if !strict.is_empty() {
            println!("      inflected: {}", strict.join(" | "));
        }
        if !invented.is_empty() {
            println!("      invented: {}", invented.join(" "));
        }
        if !changed.is_empty() {
            println!(
                "      changed: {} (asks: {})",
                changed.join(" "),
                case.asks.join(" ")
            );
        }
        let _ = writeln!(
            rows,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            case.id,
            run.used_llm,
            short(&reason),
            lost.join(" | "),
            changed.join(" "),
            left.join(" | "),
            invented.join(" "),
            run.final_text.replace('\n', "\\n")
        );
    }
    let _ = engine.shutdown();
    if let Some(out) = out {
        std::fs::write(&out, rows).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    llm_ms.sort_unstable();
    let median = llm_ms.get(llm_ms.len() / 2).copied().unwrap_or_default();
    let n = cases.len();
    println!(
        "SCORE set={set} mode={mode} cases={n} lost={lost_cases} changed={changed_cases} lost_strict={strict_cases} fluff_cut={fluff_cut}/{fluff_total} invented={invented_cases} fell_back={fell_back} partly={partly} restructured={restructured} restructured_pct={:.0} model_restructured_pct={:.0} median_llm_ms={median}",
        restructured as f64 * 100.0 / n as f64,
        model_restructured as f64 * 100.0 / n as f64
    );
    Ok(())
}

/// "model output rejected (DroppedContent)" as "DroppedContent".
fn short(reason: &str) -> String {
    let inner = reason
        .split_once('(')
        .and_then(|(_, rest)| rest.split(')').next())
        .unwrap_or(reason);
    inner.replace(' ', "_")
}

fn read_cases(path: &Path) -> Result<Vec<Case>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let split = |cell: &str| -> Vec<String> {
        cell.split(" | ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    };
    Ok(text
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("id\t") && !line.is_empty())
        .map(|line| {
            let cols: Vec<&str> = line.split('\t').collect();
            Case {
                id: cols[0].to_owned(),
                input: cols[1].to_owned(),
                keep: split(cols.get(2).copied().unwrap_or("")),
                fluff: split(cols.get(3).copied().unwrap_or("")),
                asks: split(cols.get(4).copied().unwrap_or("")),
            }
        })
        .collect())
}

/// Lowercase words with n't written as " not" and punctuation, apostrophes included, as
/// spaces, one space between: "Vercel's" keeps "Vercel".
fn normalize(text: &str) -> String {
    let lower = text.replace(['’', '‘'], "'").to_lowercase();
    let lower = lower
        .replace("can't", "can not")
        .replace("cannot", "can not")
        .replace("won't", "will not")
        .replace("n't", " not");
    let spaced: String = lower
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `phrase` appears in `text` word by word, each word in any inflection.
fn contains_inflected(text: &str, phrase: &str) -> bool {
    let words: Vec<&str> = text.split(' ').collect();
    let want: Vec<&str> = phrase.split(' ').collect();
    words
        .windows(want.len())
        .any(|run| run.iter().zip(&want).all(|(a, b)| same_family(a, b)))
}

fn contains_phrase(text: &str, phrase: &str) -> bool {
    !phrase.is_empty() && format!(" {text} ").contains(&format!(" {phrase} "))
}

/// Words that only join a sentence, which an edit may add.
const JOINERS: &[&str] = &[
    "also", "then", "that", "this", "these", "those", "with", "from", "into", "when", "what",
    "which", "will", "would", "should", "could", "have", "been", "were", "there", "their", "them",
    "they", "your", "only", "each", "both", "does", "please",
];

fn invented_words(said: &str, wrote: &str) -> Vec<String> {
    let spoken: Vec<&str> = said.split(' ').collect();
    let mut out = Vec::new();
    for word in wrote.split(' ') {
        if word.chars().count() < 4
            || !word.chars().all(char::is_alphabetic)
            || JOINERS.contains(&word)
            || spoken.iter().any(|s| same_family(s, word))
            || out.iter().any(|w: &String| w == word)
        {
            continue;
        }
        out.push(word.to_owned());
    }
    out
}

/// The same word in another inflection. Stricter than the acceptance check's word families on
/// purpose: the score must not share that check's blind spots.
fn same_family(a: &str, b: &str) -> bool {
    a == b || stem(a) == stem(b)
}

fn stem(word: &str) -> &str {
    for suffix in ["ing", "ed", "es", "ly", "s", "d"] {
        if let Some(stem) = word.strip_suffix(suffix)
            && stem.chars().count() >= 3
        {
            return stem;
        }
    }
    word
}

/// What an output changed about the asks of `input`, besides its terms. See `changed` above.
fn changed_asks(input: &str, output: &str) -> Vec<&'static str> {
    let mut changed = Vec::new();
    let questions = sentences(input)
        .iter()
        .filter(|s| s.trim_end().ends_with('?') && !is_polite_request(&lower_words(s)))
        .count();
    if output.matches('?').count() < questions {
        changed.push("question");
    }
    if stated_a_hedged_claim(input, output) {
        changed.push("hedge");
    }
    if PERSONS
        .iter()
        .any(|person| person_count(output, person) > person_count(input, person))
    {
        changed.push("actor");
    }
    changed
}

/// The sentences of `text`: each ends at a line break or at a run of '.', '?' or '!' that a
/// space or the end follows, so "checkout.spec.ts" stays in one.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (i, &(at, ch)) in chars.iter().enumerate() {
        let next = chars.get(i + 1).map(|&(_, c)| c);
        let ends = ch == '\n'
            || (matches!(ch, '.' | '?' | '!')
                && next.is_none_or(|c| c.is_whitespace() || c == '"'));
        if ends {
            let end = at + ch.len_utf8();
            out.push(&text[start..end]);
            start = end;
        }
    }
    out.push(&text[start..]);
    out.into_iter()
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .collect()
}

/// Lowercase words, apostrophes kept inside them.
fn lower_words(text: &str) -> Vec<String> {
    text.replace(['’', '‘'], "'")
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn has_run(words: &[String], phrase: &str) -> Option<usize> {
    let want: Vec<&str> = phrase.split(' ').collect();
    (0..words.len().saturating_sub(want.len() - 1))
        .find(|&at| want.iter().zip(&words[at..]).all(|(w, g)| w == g))
}

/// The frames of a polite request to act. Followed by a verb other than "be", the question
/// asks for an action, and the request may become an instruction.
const POLITE: &[&str] = &[
    "would you mind",
    "do you mind",
    "i was wondering if you could",
    "i wonder if you could",
    "do you think you could",
    "would you be able to",
    "can you",
    "could you",
    "would you",
    "will you",
];
const SOFTENERS: &[&str] = &[
    "please", "just", "maybe", "possibly", "perhaps", "also", "quickly",
];
const WH: &[&str] = &[
    "what", "why", "how", "when", "where", "who", "whom", "whose", "which",
];
const OPENING: &[&str] = &[
    "so", "and", "but", "also", "then", "well", "ok", "okay", "hey", "hi", "um", "uh", "oh",
    "yeah", "alright", "please",
];

fn is_polite_request(words: &[String]) -> bool {
    let first = words.iter().find(|w| !OPENING.contains(&w.as_str()));
    if first.is_some_and(|w| WH.contains(&w.as_str())) {
        return false;
    }
    POLITE.iter().any(|frame| {
        has_run(words, frame).is_some_and(|at| {
            let after = at + frame.split(' ').count();
            words[after..]
                .iter()
                .find(|w| !SOFTENERS.contains(&w.as_str()))
                .is_some_and(|verb| verb != "be")
        })
    })
}

/// Hedges that leave a claim in doubt. Each is a run of whole words.
const HEDGES: &[&str] = &[
    "i think",
    "i guess",
    "i suppose",
    "i believe",
    "i feel like",
    "i assume",
    "i'm guessing",
    "not sure",
    "pretty sure",
    "i was wondering if",
    "i wonder if",
    "i wonder whether",
    "it seems",
    "seems like",
    "looks like",
    "maybe",
    "perhaps",
    "possibly",
    "probably",
    "might",
    "apparently",
];
/// Words that keep a claim in doubt in an output.
const DOUBT: &[&str] = &[
    "may",
    "might",
    "could",
    "would",
    "should",
    "likely",
    "unlikely",
    "whether",
    "if",
    "unsure",
    "uncertain",
    "seems",
    "seem",
    "maybe",
    "perhaps",
    "possibly",
    "probably",
    "think",
    "guess",
    "suppose",
    "believe",
    "wonder",
    "wondering",
    "sure",
    "assume",
    "apparently",
    "looks",
    "something",
];
/// Words that join a sentence and say nothing of what it is about.
const FUNCTION: &[&str] = &[
    "i", "me", "my", "we", "our", "you", "your", "it", "it's", "its", "the", "a", "an", "that",
    "this", "there", "is", "are", "was", "were", "be", "to", "of", "in", "on", "at", "and", "or",
    "but", "so", "just", "really", "already", "also", "then", "if", "when", "with", "for", "can",
    "do", "does", "did", "have", "has", "had", "will", "would", "could", "should", "i'm", "we're",
    "you're", "they", "them", "their", "he", "she", "him", "her", "his",
];

/// A sentence of `input` hedges a claim, and the sentence of `output` that holds most of its
/// words keeps no doubt and no question. A hedge right after a polite frame ("could you maybe
/// bump") softens the request instead and does not count.
fn stated_a_hedged_claim(input: &str, output: &str) -> bool {
    let outs: Vec<Vec<String>> = sentences(output).iter().map(|s| lower_words(s)).collect();
    let out_marks: Vec<bool> = sentences(output)
        .iter()
        .map(|s| s.trim_end().ends_with('?'))
        .collect();
    sentences(input).iter().any(|sentence| {
        let words = lower_words(sentence);
        let hedged = HEDGES.iter().any(|hedge| {
            has_run(&words, hedge).is_some_and(|at| {
                let polite_before = POLITE.iter().any(|frame| {
                    let n = frame.split(' ').count();
                    at >= n && has_run(&words[at - n..at], frame) == Some(0)
                });
                let frame_itself = POLITE
                    .iter()
                    .any(|frame| has_run(&words[at..], frame) == Some(0));
                !polite_before && !frame_itself
            })
        });
        if !hedged {
            return false;
        }
        let content: Vec<&String> = words
            .iter()
            .filter(|w| !FUNCTION.contains(&w.as_str()) && !DOUBT.contains(&w.as_str()))
            .collect();
        let best = outs
            .iter()
            .enumerate()
            .max_by_key(|(_, out)| content.iter().filter(|w| out.contains(w)).count());
        match best {
            Some((at, out)) if content.iter().any(|w| out.contains(w)) => {
                !out_marks[at]
                    && !out.iter().any(|w| DOUBT.contains(&w.as_str()))
                    && !HEDGES.iter().any(|hedge| has_run(out, hedge).is_some())
            }
            _ => false,
        }
    })
}

/// Pronouns by person.
const PERSONS: &[&[&str]] = &[
    &[
        "i", "me", "my", "mine", "myself", "i'm", "i'd", "i'll", "i've",
    ],
    &[
        "we",
        "us",
        "our",
        "ours",
        "ourselves",
        "we're",
        "we'd",
        "we'll",
        "we've",
        "let's",
    ],
    &[
        "you", "your", "yours", "yourself", "you're", "you'd", "you'll", "you've",
    ],
    &[
        "he", "him", "his", "himself", "he's", "he'd", "she", "her", "hers", "herself", "she's",
    ],
    &[
        "they",
        "them",
        "their",
        "theirs",
        "themselves",
        "they're",
        "they'd",
        "they'll",
    ],
];

fn person_count(text: &str, person: &[&str]) -> usize {
    lower_words(text)
        .iter()
        .filter(|w| person.contains(&w.as_str()))
        .count()
}

/// The sentences of `input` that correct themselves, and the one before each.
fn corrections(input: &str) -> Vec<&str> {
    let said = sentences(input);
    let mut out = Vec::new();
    for (at, sentence) in said.iter().enumerate() {
        if corrects_itself(sentence) {
            out.extend(&said[at.saturating_sub(1)..=at]);
        }
    }
    out
}

/// The speaker takes back what they said and says it again: "90, no wait, 19", "I mean" (but
/// not "I mean it"), and "actually" where it opens a sentence or follows "no", "or" or a
/// number ("Actually, use the other one"), not where it only stresses a verb ("it actually
/// runs").
fn corrects_itself(input: &str) -> bool {
    let markers = [
        "no wait",
        "wait no",
        "oh wait",
        "i meant",
        "or rather",
        "scratch that",
        "no sorry",
        "sorry no",
    ];
    sentences(input).iter().any(|sentence| {
        let words = lower_words(sentence);
        let actually = words.iter().enumerate().any(|(at, word)| {
            word == "actually"
                && (words[..at].iter().all(|w| OPENING.contains(&w.as_str()))
                    || ["no", "or", "wait", "oh", "sorry"].contains(&words[at - 1].as_str())
                    || words[at - 1].chars().all(|c| c.is_ascii_digit())
                    || words
                        .get(at + 1)
                        .is_some_and(|w| w.chars().all(|c| c.is_ascii_digit())))
        });
        actually
            || markers.iter().any(|m| has_run(&words, m).is_some())
            || has_run(&words, "i mean")
                .is_some_and(|at| words.get(at + 2).is_none_or(|next| next != "it"))
    })
}
