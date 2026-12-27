use crate::table::Module;
use crate::texts::Random;

use open_text::false_starts::{accept_clean_false_start_output, has_false_start_candidate};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Edit {
    rules: String,
    wrote: String,
}

const CUES: &[&str] = &[
    "wait never mind",
    "wait, no,",
    "no wait",
    "oh wait,",
    "scratch that,",
    "never mind,",
    "no, actually",
    "no sorry",
    "sorry no",
    "I meant",
    "or rather",
    "I mean",
    "sorry,",
    "actually,",
    "like, scratch that,",
];

/// A text with a false start of any kind in it, most of them good English.
fn with_a_false_start(texts: &[String], words: &[String], random: &mut Random) -> String {
    let text = random.pick(texts);
    let mut parts: Vec<String> = text.split(' ').map(str::to_owned).collect();
    let at = random.below(parts.len());
    match random.below(4) {
        // A stretch said again, the last word another one.
        0 | 1 => {
            let end = (at + 1 + random.below(3)).min(parts.len());
            let mut again = parts[at..end].to_vec();
            if random.one_in(2) {
                *again.last_mut().unwrap() = random.pick(words).clone();
            }
            if random.one_in(2) {
                let last = again.last_mut().unwrap();
                *last = format!("{},", last.trim_end_matches(','));
            }
            parts.splice(at..at, again);
        }
        2 => {
            if at > 0 && !random.one_in(5) {
                parts[at - 1].push(',');
            }
            parts.insert(at, (*random.pick(CUES)).to_owned());
        }
        _ => {
            let word = random.pick(words).clone();
            parts.insert(at, format!("{word}, {word}"));
        }
    }
    parts.join(" ")
}

/// `rules` without a few words in a row, which is what the model is asked for.
fn shorter(rules: &str, random: &mut Random) -> String {
    let mut words: Vec<&str> = rules.split(' ').collect();
    let from = random.below(words.len());
    let to = (from + 1 + random.below(5)).min(words.len());
    words.drain(from..to);
    let text = words.join(" ");
    if random.one_in(6) {
        text.to_lowercase()
    } else {
        text
    }
}

pub fn cases(module: &mut Module) {
    let literals = module.literals().to_vec();
    let words: Vec<String> = literals
        .iter()
        .filter(|w| !w.contains(' '))
        .cloned()
        .collect();
    let mut texts = module.texts();
    let mut random = module.random();
    let sentences: Vec<String> = texts
        .iter()
        .filter(|text| (20..400).contains(&text.len()))
        .cloned()
        .collect();
    let started: Vec<String> = (0..40_000)
        .map(|_| with_a_false_start(&sentences, &words, &mut random))
        .collect();
    let mut edits = Vec::new();
    for rules in started.iter().chain(sentences.iter().take(5_000)) {
        // A few cuts each. Those of the tests get every cut below.
        for _ in 0..4 {
            let wrote = shorter(rules, &mut random);
            edits.push(Edit {
                rules: rules.clone(),
                wrote,
            });
        }
    }
    for pair in literals.windows(2) {
        edits.push(Edit {
            rules: pair[0].clone(),
            wrote: pair[1].clone(),
        });
    }
    for rules in literals.iter().filter(|text| text.contains(' ')) {
        let words: Vec<&str> = rules.split(' ').collect();
        for from in 0..words.len() {
            for to in from + 1..=words.len() {
                let wrote = [&words[..from], &words[to..]].concat().join(" ");
                edits.push(Edit {
                    rules: rules.clone(),
                    wrote,
                });
            }
        }
    }
    texts.extend(started);
    module.case("has_false_start_candidate", texts, |text| {
        has_false_start_candidate(text)
    });
    module.case("accept", edits, |edit| {
        accept_clean_false_start_output(&edit.rules, &edit.wrote)
    });
}
