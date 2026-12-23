use inflect_core::{VocabEntry, VocabId, VocabSource};
use inflect_text::{CorrectionCandidate, MergeOutcome, extract_correction, merge_correction};

#[test]
fn extract_correction_positive_cases() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "Open note secret and check the crawl errors.",
            "Open NoteSector and check the crawl errors.",
            "note secret",
            "NoteSector",
        ),
        (
            "Check note secret's crawl errors.",
            "Check NoteSector's crawl errors.",
            "note secret",
            "NoteSector",
        ),
        (
            "Open notesector and check logs.",
            "Open NoteSector and check logs.",
            "notesector",
            "NoteSector",
        ),
        (
            "notesector is running slow.",
            "NoteSector is running slow.",
            "notesector",
            "NoteSector",
        ),
        (
            "Open note sector right now.",
            "Open NoteSector right now.",
            "note sector",
            "NoteSector",
        ),
        (
            "Ask cloud to refactor this.",
            "Ask Claude to refactor this.",
            "cloud",
            "Claude",
        ),
        (
            "Deploy on cube netties today.",
            "Deploy on Kubernetes today.",
            "cube netties",
            "Kubernetes",
        ),
        (
            "Use rip grip to search the repo.",
            "Use ripgrep to search the repo.",
            "rip grip",
            "ripgrep",
        ),
        (
            "Open Note secret today.",
            "Open Note Sector today.",
            "Note secret",
            "Note Sector",
        ),
        ("note secret", "NoteSector", "note secret", "NoteSector"),
    ];

    for (inserted, edited, expected_heard, expected_replacement) in cases {
        let candidate = extract_correction(inserted, edited).unwrap();
        assert_eq!(
            candidate,
            Some(CorrectionCandidate {
                heard: (*expected_heard).to_owned(),
                replacement: (*expected_replacement).to_owned(),
            }),
            "inserted={inserted:?}, edited={edited:?}"
        );
    }
}

#[test]
fn extract_correction_negative_cases_are_rejected() {
    let cases: &[(&str, &str)] = &[
        ("Open NoteSector now.", "Open NoteSector now."),
        ("Open NoteSector now", "Open NoteSector now."),
        ("I really like coffee.", "I like coffee."),
        ("Open note secret now.", "Open now."),
        ("Open the dashboard.", "Open the staging dashboard."),
        (
            "I went to the store yesterday.",
            "We drove to the park today.",
        ),
        ("The cat sat on the mat.", "A dog ran in the yard."),
        ("We should ship it today.", "We should send it today."),
        ("The cat is sleeping.", "The dog is sleeping."),
        ("That is a big house.", "That is a large house."),
        ("Put it over their desk.", "Put it over there desk."),
        ("It is better then before.", "It is better than before."),
        ("hello world today.", "Hello world today."),
        ("the build passed.", "The build passed."),
        ("We need 5 servers.", "We need 6 servers."),
        ("Ship the build.", "Ship the build.\nThanks!"),
    ];

    for (inserted, edited) in cases {
        let candidate = extract_correction(inserted, edited).unwrap();
        assert_eq!(
            candidate, None,
            "should reject inserted={inserted:?}, edited={edited:?}"
        );
    }
}

#[test]
fn merge_correction_adds_alias_creates_learned_entry_and_deduplicates() {
    let mut entries = vec![VocabEntry {
        id: VocabId::new("manual-1"),
        term: "NoteSector".to_owned(),
        heard_as: vec!["note secret".to_owned()],
        source: VocabSource::Manual,
        enabled: true,
        hits: 3,
        in_names: Vec::new(),
    }];

    let outcome = merge_correction(
        &mut entries,
        &CorrectionCandidate {
            heard: "knote secret".to_owned(),
            replacement: "NoteSector".to_owned(),
        },
    );
    assert_eq!(
        outcome,
        MergeOutcome::AddedAlias {
            entry_id: VocabId::new("manual-1")
        }
    );
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].heard_as, vec!["note secret", "knote secret"]);

    let outcome = merge_correction(
        &mut entries,
        &CorrectionCandidate {
            heard: "NOTE SECRET".to_owned(),
            replacement: "NoteSector".to_owned(),
        },
    );
    assert_eq!(
        outcome,
        MergeOutcome::AlreadyPresent {
            entry_id: VocabId::new("manual-1")
        }
    );
    assert_eq!(entries[0].heard_as.len(), 2);

    let outcome = merge_correction(
        &mut entries,
        &CorrectionCandidate {
            heard: "fast api".to_owned(),
            replacement: "FastAPI".to_owned(),
        },
    );
    match outcome {
        MergeOutcome::CreatedEntry { entry_id } => {
            assert!(!entry_id.as_str().is_empty());
            let created = entries.iter().find(|e| e.id == entry_id).unwrap();
            assert_eq!(created.term, "FastAPI");
            assert_eq!(created.heard_as, vec!["fast api"]);
            assert_eq!(created.source, VocabSource::Learned);
            assert!(created.enabled);
            assert_eq!(created.hits, 0);
        }
        other => panic!("expected CreatedEntry, got {other:?}"),
    }
}
