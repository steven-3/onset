//! Times the history store at several sizes: appending one dictation, reading the newest page
//! the History screen and the menu show, the page after it, reading everything, and a search.
//!
//! Each size starts from a `history.json` written the way builds up to settings schema 2 wrote
//! it, and the store moves it into `history.jsonl` before the timed work. Appends use a policy
//! without limits so every size keeps its entries.
//!
//! Usage: `history_bench [--sizes 1000,10000,50000] [--runs N] [--page N] [--dir <scratch>]`

use inflect_core::{HistoryEntry, HistoryPolicy};
use inflect_engine::{HistoryQuery, HistoryStore};
use serde_json::json;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const WORDS: [&str; 24] = [
    "send", "the", "notes", "before", "lunch", "and", "ask", "Priya", "about", "the", "launch",
    "review", "tomorrow", "morning", "we", "should", "move", "budget", "meeting", "to", "Friday",
    "please", "confirm", "thanks",
];

fn sentence(seed: usize, words: usize) -> String {
    (0..words)
        .map(|i| WORDS[(seed * 7 + i * 13) % WORDS.len()])
        .collect::<Vec<_>>()
        .join(" ")
}

fn entry(index: usize, created_at: u64) -> HistoryEntry {
    let raw = sentence(index, 28);
    let marker = if index.is_multiple_of(100) {
        " zephyr"
    } else {
        ""
    };
    serde_json::from_value(json!({
        "id": format!("bench-{created_at}-{index}"),
        "created_at": created_at,
        "raw_text": format!("um {raw}{marker}"),
        "final_text": format!("{raw}{marker}."),
        "mode": "clean",
        "model": "cohere-transcribe-2.0-nano",
        "app": {
            "bundle_id": "com.apple.Notes",
            "app_name": "Notes",
            "window_title": "Weekly plan",
            "is_secure_field": false
        },
        "audio_ms": 6_400,
        "timings": {
            "key_down_to_first_sample_ms": 18,
            "stt_ms": 40,
            "polish_ms": 1,
            "deliver_ms": 12,
            "release_to_insert_ms": 14
        }
    }))
    .expect("bench entry")
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

fn time_ms(mut work: impl FnMut()) -> f64 {
    let started = Instant::now();
    work();
    started.elapsed().as_secs_f64() * 1_000.0
}

fn main() {
    let mut sizes = vec![1_000usize, 10_000, 50_000];
    let mut runs = 7usize;
    let mut page = 200u32;
    let mut root = env::temp_dir().join(format!("inflect-history-bench-{}", std::process::id()));
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args.next().unwrap_or_else(|| panic!("{arg} needs a value"));
        match arg.as_str() {
            "--sizes" => sizes = value.split(',').map(|s| s.parse().expect("size")).collect(),
            "--runs" => runs = value.parse().expect("runs"),
            "--page" => page = value.parse().expect("page"),
            "--dir" => root = PathBuf::from(value),
            other => panic!("unknown argument {other}"),
        }
    }

    let unlimited = HistoryPolicy {
        enabled: true,
        max_entries: None,
        retention_days: None,
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);

    println!(
        "| entries | append ms | newest {page} ms | next {page} ms | all ms | search ms | search hits |"
    );
    println!("| ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    for size in sizes {
        let dir = root.join(format!("n{size}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("bench dir");
        let start = now - size as u64 * 60_000;
        let entries: Vec<HistoryEntry> = (0..size)
            .map(|i| entry(i, start + i as u64 * 60_000))
            .collect();
        let legacy = json!({ "schema_version": 1, "entries": entries });
        fs::write(
            dir.join("history.json"),
            serde_json::to_vec_pretty(&legacy).unwrap(),
        )
        .expect("write legacy history");

        let mut store =
            HistoryStore::new(dir.join("history.jsonl")).migrating_from(dir.join("history.json"));
        let warm = store
            .query(
                &HistoryQuery {
                    limit: Some(1),
                    ..HistoryQuery::default()
                },
                &unlimited,
            )
            .expect("first read");
        assert_eq!(warm.len(), 1, "the seeded history must load");

        let mut next = size;
        let append = median(
            (0..runs)
                .map(|_| {
                    next += 1;
                    let item = entry(next, now + next as u64);
                    time_ms(|| {
                        store.append(&item, &unlimited).expect("append");
                    })
                })
                .collect(),
        );

        let newest = median(
            (0..runs)
                .map(|_| {
                    time_ms(|| {
                        let got = store
                            .query(
                                &HistoryQuery {
                                    limit: Some(page),
                                    ..HistoryQuery::default()
                                },
                                &unlimited,
                            )
                            .expect("page");
                        assert_eq!(got.len(), page.min(next as u32) as usize);
                        assert_eq!(
                            got[0].id.as_str(),
                            format!("bench-{}-{next}", now + next as u64)
                        );
                    })
                })
                .collect(),
        );

        let last_shown = store
            .query(
                &HistoryQuery {
                    limit: Some(page),
                    ..HistoryQuery::default()
                },
                &unlimited,
            )
            .expect("page")
            .pop()
            .map(|entry| entry.id);
        let older = median(
            (0..runs)
                .map(|_| {
                    time_ms(|| {
                        let got = store
                            .query(
                                &HistoryQuery {
                                    limit: Some(page),
                                    before: last_shown.clone(),
                                    ..HistoryQuery::default()
                                },
                                &unlimited,
                            )
                            .expect("next page");
                        assert_eq!(got.len(), (page as usize).min(next - page as usize));
                    })
                })
                .collect(),
        );

        let all = median(
            (0..runs)
                .map(|_| {
                    time_ms(|| {
                        let got = store
                            .query(&HistoryQuery::default(), &unlimited)
                            .expect("all");
                        assert_eq!(got.len(), next);
                    })
                })
                .collect(),
        );

        let mut hits = 0;
        let search = median(
            (0..runs)
                .map(|_| {
                    time_ms(|| {
                        hits = store
                            .query(
                                &HistoryQuery {
                                    search: Some("ZEPHYR".to_owned()),
                                    ..HistoryQuery::default()
                                },
                                &unlimited,
                            )
                            .expect("search")
                            .len();
                    })
                })
                .collect(),
        );

        println!(
            "| {size} | {append:.2} | {newest:.2} | {older:.2} | {all:.1} | {search:.1} | {hits} |"
        );
        let _ = fs::remove_dir_all(&dir);
    }
    let _ = fs::remove_dir_all(&root);
}
