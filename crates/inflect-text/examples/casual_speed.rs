//! Times the rules of Casual, Clean and Professional on the Casual style set, the text messages
//! in fixtures/styles/casual.tsv, as the engine runs them after a dictation: fillers,
//! vocabulary, formatting.
//!
//!   cargo run --release -p inflect-text --example casual_speed -- [runs] [vocabulary size]
//!
//! A run writes every message once in one mode. The modes take turns, in an order that rotates
//! each round, after 20 rounds of warm-up. Prints, per mode, the median, fastest and slowest run
//! in microseconds, and the bytes written, which must not be zero.

use inflect_core::{Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{Formatting, VocabMatcher, polish_with_matcher};
use std::hint::black_box;
use std::time::Instant;

const SET: &str = include_str!("../../../fixtures/styles/casual.tsv");
const WARMUP: usize = 20;

fn main() {
    let mut args = std::env::args().skip(1);
    let runs: usize = args.next().map_or(31, |a| a.parse().expect("runs"));
    let terms: usize = args
        .next()
        .map_or(6, |a| a.parse().expect("vocabulary size"));
    let messages = messages();
    let matcher = VocabMatcher::compile(&vocabulary(terms));
    let modes = [Mode::casual(), Mode::clean(), Mode::professional()];
    let mut times: Vec<Vec<f64>> = vec![Vec::with_capacity(runs); modes.len()];
    let mut bytes = vec![0usize; modes.len()];

    for round in 0..WARMUP + runs {
        for turn in 0..modes.len() {
            let m = (turn + round) % modes.len();
            let start = Instant::now();
            let mut written = 0;
            for message in &messages {
                let out =
                    polish_with_matcher(black_box(message), &modes[m], &matcher, Formatting::Plain)
                        .expect("polish");
                written += black_box(out).len();
            }
            let micros = start.elapsed().as_secs_f64() * 1e6;
            if round >= WARMUP {
                times[m].push(micros);
                bytes[m] = written;
            }
        }
    }

    println!(
        "{} messages, {} vocabulary terms, {runs} runs per mode",
        messages.len(),
        terms
    );
    for (m, mode) in modes.iter().enumerate() {
        let t = &mut times[m];
        t.sort_by(f64::total_cmp);
        println!(
            "{:<13} median {:>8.1} us  min {:>8.1}  max {:>8.1}  per message {:>6.2} us  bytes {}",
            mode.name,
            t[t.len() / 2],
            t[0],
            t[t.len() - 1],
            t[t.len() / 2] / messages.len() as f64,
            bytes[m]
        );
    }
}

/// The input column of the set: each line after the header that does not start with `#`.
fn messages() -> Vec<String> {
    SET.lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("id\t"))
        .filter_map(|line| line.split('\t').nth(1).map(str::to_owned))
        .collect()
}

/// A few product names, then made-up terms up to `size`.
fn vocabulary(size: usize) -> Vec<VocabEntry> {
    let named = [
        ("NoteSector", "note sector"),
        ("Onset", "on set"),
        ("Hugging Face", "hugging phase"),
        ("SwiftUI", "swift you eye"),
        ("Ollama", "oh llama"),
        ("macOS", "mac oh ess"),
    ];
    (0..size)
        .map(|i| {
            let (term, heard) = named.get(i).map_or_else(
                || (format!("Term{i}x"), format!("term {i} ex")),
                |(t, h)| ((*t).to_owned(), (*h).to_owned()),
            );
            VocabEntry {
                id: VocabId::new(format!("v{i}")),
                term,
                heard_as: vec![heard],
                source: VocabSource::Manual,
                enabled: true,
                hits: 0,
                in_names: Vec::new(),
            }
        })
        .collect()
}
