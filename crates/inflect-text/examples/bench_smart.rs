//! What smart formatting adds to the Clean rules, per dictation length.
//!
//!   cargo run --release -p inflect-text --example bench_smart
//!
//! Times the whole Clean pipeline with smart formatting on and off on the same text and reports
//! the difference, at 100, 800 and 1,600 words. Four workloads: a dictation where every kind of
//! rule fires, plain speech where none does, and two without punctuation that are dense with
//! cues: "one apple two pears ... ten bananas" (the review's) and a narrated plan ("here are
//! the steps one we ship it two we test it ..."). Each repeats a passage, so the added cost per
//! word should not grow with the length.

use inflect_core::{Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{Formatting, VocabMatcher, polish_with_matcher};
use std::hint::black_box;
use std::time::Instant;

const TRIALS: usize = 9;

/// 100 words, written the way the recognizer delivers them: a list, times, an amount, a
/// spoken quote, a paragraph command and a spelled name.
const BUSY: &str = "Okay, here's three things you should do. One, book the room for 3.30pm on \
Friday. Two, send the invite to Caitlin, K-A-I-T-L-Y-N, and the rest of the team. Three, order \
lunch for twelve people, it should be about $25 each. New paragraph. Tell them, quote, we are \
not ready yet, unquote, and that the review moves to 9am on March 21, 2026. Then we grew 50 \
percent this year, so the budget is fine and I think the launch can still happen in the spring \
if nothing else breaks before then. Thanks again for jumping on this so quickly.";

/// 100 words of ordinary speech that no rule should touch.
const PLAIN: &str = "I think we should probably wait until the numbers come in before we decide \
anything about the launch, because the last time we rushed it the support team had a really hard \
week and nobody wants to repeat that. Can you send me the notes from yesterday's meeting when you \
get a chance, and maybe add the questions that Sam raised about the onboarding flow? I'd also \
like to keep the checkout page exactly as it is for now, since it is working well and the \
designers are busy with the new landing page anyway, so let's revisit it next month.";

/// The review's workload: number words before nouns, no punctuation.
const DENSE: &str = "one apple two pears three plums four figs five limes six kiwis seven \
dates eight grapes nine melons ten bananas";

/// A narrated plan without punctuation: every marker starts a clause.
const NARRATED: &str = "here are the steps one we ship it two we test it three we write the \
notes four we tell the team";

/// `passage` repeated until it holds `words` words, cut there.
fn of_length(passage: &str, words: usize) -> String {
    passage
        .split_whitespace()
        .cycle()
        .take(words)
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() {
    let matcher = VocabMatcher::compile(&[VocabEntry {
        id: VocabId::new("notesector"),
        term: "NoteSector".to_owned(),
        heard_as: vec!["note sector".to_owned()],
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }]);
    let mode = Mode::clean();
    println!("load {}", load_average());
    println!(
        "{:8} {:>6} {:>12} {:>12} {:>12} {:>14}",
        "text", "words", "plain_us", "smart_us", "added_us", "added_ns/word"
    );
    for (name, passage) in [
        ("busy", BUSY),
        ("plain", PLAIN),
        ("dense", DENSE),
        ("narrated", NARRATED),
    ] {
        let smart_once = polish_with_matcher(passage, &mode, &matcher, Formatting::Smart).unwrap();
        let plain_once = polish_with_matcher(passage, &mode, &matcher, Formatting::Plain).unwrap();
        println!(
            "# {name}: smart output {} the plain output",
            if smart_once == plain_once {
                "equals"
            } else {
                "differs from"
            }
        );
        for words in [100usize, 800, 1_600] {
            let text = of_length(passage, words);
            let iters = (200_000 / words).max(50);
            let plain = median_us(iters, || {
                polish_with_matcher(black_box(&text), &mode, &matcher, Formatting::Plain).unwrap()
            });
            let smart = median_us(iters, || {
                polish_with_matcher(black_box(&text), &mode, &matcher, Formatting::Smart).unwrap()
            });
            let added = smart - plain;
            println!(
                "{name:8} {words:>6} {plain:>12.1} {smart:>12.1} {added:>12.1} {:>14.0}",
                added * 1_000.0 / words as f64
            );
        }
    }
}

/// Median over trials of the mean time per call, in microseconds.
fn median_us(iters: usize, mut f: impl FnMut() -> String) -> f64 {
    for _ in 0..iters / 4 {
        black_box(f());
    }
    let mut trials: Vec<f64> = (0..TRIALS)
        .map(|_| {
            let started = Instant::now();
            for _ in 0..iters {
                black_box(f());
            }
            started.elapsed().as_secs_f64() * 1e6 / iters as f64
        })
        .collect();
    trials.sort_by(f64::total_cmp);
    trials[TRIALS / 2]
}

fn load_average() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|_| "unknown".to_owned())
}
