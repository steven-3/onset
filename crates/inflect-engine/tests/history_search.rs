//! Counts what a search allocates, so it has a program of its own.

use inflect_core::{HistoryEntry, HistoryPolicy};
use inflect_engine::{HistoryQuery, HistoryStore};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn a_search_copies_no_line_that_cannot_match() {
    const ENTRIES: usize = 2_000;
    let dir = std::env::temp_dir().join(format!("onset-history-search-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("history.jsonl");
    let lines: Vec<String> = (0..ENTRIES)
        .map(|i| {
            let words = ["Send the notes", "Отправь заметки", "请把笔记发过来"][i % 3];
            let entry: HistoryEntry = serde_json::from_value(json!({
                "id": format!("e{i}"), "created_at": i, "raw_text": words, "final_text": words,
                "mode": "clean", "model": "m", "app": null, "audio_ms": 1,
                "timings": {"key_down_to_first_sample_ms": 1, "stt_ms": 1, "polish_ms": 1,
                    "deliver_ms": 1, "release_to_insert_ms": 1},
            }))
            .unwrap();
            serde_json::to_string(&entry).unwrap() + "\n"
        })
        .collect();
    std::fs::write(&path, lines.concat()).unwrap();
    let store = HistoryStore::new(&path);
    let policy = HistoryPolicy {
        enabled: true,
        max_entries: None,
        retention_days: None,
    };

    for (word, hits) in [
        ("notes", ENTRIES.div_ceil(3)),
        ("kiwi", 0),
        ("teethes", 0),
        ("q", 0),
        ("über", 0),
        ("ёлка", 0),
        ("会议", 0),
    ] {
        let query = HistoryQuery {
            search: Some(word.to_owned()),
            ..HistoryQuery::default()
        };
        let before = ALLOCATIONS.get();
        let found = store.query(&query, &policy).unwrap().len();
        let allocations = ALLOCATIONS.get() - before;
        assert_eq!(found, hits, "{word}");
        // A line that may match is read whole. The others cost nothing of their own.
        assert!(
            hits > 0 || allocations < ENTRIES / 10,
            "{word}: {allocations} allocations"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
