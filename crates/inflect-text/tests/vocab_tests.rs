use inflect_core::{VocabEntry, VocabId, VocabSource};
use inflect_text::{FuzzyStrictness, VocabMatcher, apply_vocabulary, vocabulary_hints};

fn entry(id: &str, term: &str, heard_as: &[&str]) -> VocabEntry {
    VocabEntry {
        id: VocabId::new(id),
        term: term.to_owned(),
        heard_as: heard_as.iter().map(|s| (*s).to_owned()).collect(),
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }
}

fn notesector_vocab() -> Vec<VocabEntry> {
    vec![
        entry("v-notesector", "NoteSector", &["note secret"]),
        entry("v-claude", "Claude", &["cloud"]),
        entry("v-kubernetes", "Kubernetes", &[]),
        entry("v-postgres", "Postgres", &[]),
        entry("v-anthropic", "Anthropic", &[]),
        entry("v-fastapi", "FastAPI", &[]),
        entry("v-typescript", "TypeScript", &[]),
        entry("v-tailwind", "Tailwind", &[]),
        entry("v-inflect", "Inflect", &[]),
    ]
}

#[test]
fn layer1_exact_heard_as_longest_match_punctuation_possessives_and_plurals() {
    let vocab = vec![
        entry("v-short", "NoteSector", &["note secret"]),
        entry("v-long", "NoteSector Pro", &["note secret pro"]),
    ];
    let matcher = VocabMatcher::compile(&vocab);

    let cases: &[(&str, &str)] = &[
        (
            "Open note secret and check the crawl errors.",
            "Open NoteSector and check the crawl errors.",
        ),
        ("OPEN NOTE SECRET right now!", "OPEN NoteSector right now!"),
        (
            "Check note secret's crawl errors on staging.",
            "Check NoteSector's crawl errors on staging.",
        ),
        (
            "Check note secret’s crawl errors on staging.",
            "Check NoteSector’s crawl errors on staging.",
        ),
        (
            "We deployed two note secrets yesterday.",
            "We deployed two NoteSectors yesterday.",
        ),
        (
            "Upgrade to note secret pro today.",
            "Upgrade to NoteSector Pro today.",
        ),
        (
            "Use (note secret), not the old crawler.",
            "Use (NoteSector), not the old crawler.",
        ),
        ("\"note secret\" is ready.", "\"NoteSector\" is ready."),
        (
            "Run notesecret and notesecret's indexer.",
            "Run NoteSector and NoteSector's indexer.",
        ),
        (
            "Inspect the note. Secret logs are elsewhere.",
            "Inspect the note. Secret logs are elsewhere.",
        ),
        (
            "Check the note, secret files are missing.",
            "Check the note, secret files are missing.",
        ),
        (
            "Check the note\nsecret files are missing.",
            "Check the note\nsecret files are missing.",
        ),
        (
            "Do not alter my_note_secret or https://example.com/note/secret.",
            "Do not alter my_note_secret or https://example.com/note/secret.",
        ),
    ];

    for (input, expected) in cases {
        assert_eq!(matcher.apply(input), *expected, "input: {input}");
    }
}

#[test]
fn layer2_term_split_merged_hyphenated_and_case_variants() {
    let matcher = VocabMatcher::compile(&notesector_vocab());

    let cases: &[(&str, &str)] = &[
        ("Open note sector right now.", "Open NoteSector right now."),
        ("Open notesector right now.", "Open NoteSector right now."),
        ("Open Note Sector right now.", "Open NoteSector right now."),
        ("Open note-sector right now.", "Open NoteSector right now."),
        ("Open NoteSector right now.", "Open NoteSector right now."),
        (
            "Check note sector's dashboard.",
            "Check NoteSector's dashboard.",
        ),
        (
            "We run two note sectors in production.",
            "We run two NoteSectors in production.",
        ),
        (
            "We run two notesectors in production.",
            "We run two NoteSectors in production.",
        ),
        (
            "Write type script with tail wind and fast api.",
            "Write TypeScript with Tailwind and FastAPI.",
        ),
        (
            "Deploy kuber netes with fast a p i.",
            "Deploy Kubernetes with FastAPI.",
        ),
    ];

    for (input, expected) in cases {
        assert_eq!(matcher.apply(input), *expected, "input: {input}");
    }
}

#[test]
fn layer3_near_miss_positive_and_negative_threshold_table() {
    let vocab = notesector_vocab();
    let balanced = VocabMatcher::compile_with_strictness(&vocab, FuzzyStrictness::Balanced);
    let strict = VocabMatcher::compile_with_strictness(&vocab, FuzzyStrictness::Strict);
    let off = VocabMatcher::compile_with_strictness(&vocab, FuzzyStrictness::Off);

    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "Open note sektor now.",
            "Open NoteSector now.",
            "Open NoteSector now.",
            "Open note sektor now.",
        ),
        (
            "Open notes sector now.",
            "Open NoteSector now.",
            "Open NoteSector now.",
            "Open notes sector now.",
        ),
        (
            "Open note secter now.",
            "Open NoteSector now.",
            "Open NoteSector now.",
            "Open note secter now.",
        ),
        (
            "Open knote sector now.",
            "Open NoteSector now.",
            "Open NoteSector now.",
            "Open knote sector now.",
        ),
        (
            "Open noet sector now.",
            "Open NoteSector now.",
            "Open NoteSector now.",
            "Open noet sector now.",
        ),
        (
            "Open node sector now.",
            "Open NoteSector now.",
            "Open node sector now.",
            "Open node sector now.",
        ),
        (
            "Open notesektor now.",
            "Open NoteSector now.",
            "Open NoteSector now.",
            "Open notesektor now.",
        ),
        (
            "Check note sektor's crawl report.",
            "Check NoteSector's crawl report.",
            "Check NoteSector's crawl report.",
            "Check note sektor's crawl report.",
        ),
        (
            "Deploy to kuberneties today.",
            "Deploy to Kubernetes today.",
            "Deploy to Kubernetes today.",
            "Deploy to kuberneties today.",
        ),
        (
            "Deploy to coobernetes today.",
            "Deploy to Kubernetes today.",
            "Deploy to coobernetes today.",
            "Deploy to coobernetes today.",
        ),
        (
            "Call antropic API.",
            "Call Anthropic API.",
            "Call Anthropic API.",
            "Call antropic API.",
        ),
        (
            "Query postgress directly.",
            "Query Postgres directly.",
            "Query Postgres directly.",
            "Query postgress directly.",
        ),
        (
            "The note speaker gave a keynote.",
            "The note speaker gave a keynote.",
            "The note speaker gave a keynote.",
            "The note speaker gave a keynote.",
        ),
        (
            "Build a note map for indexing.",
            "Build a note map for indexing.",
            "Build a note map for indexing.",
            "Build a note map for indexing.",
        ),
        (
            "Restart the note server immediately.",
            "Restart the note server immediately.",
            "Restart the note server immediately.",
            "Restart the note server immediately.",
        ),
        (
            "A boat sector appeared on radar.",
            "A boat sector appeared on radar.",
            "A boat sector appeared on radar.",
            "A boat sector appeared on radar.",
        ),
        (
            "Do not infect or inflict harm on the system.",
            "Do not infect or inflict harm on the system.",
            "Do not infect or inflict harm on the system.",
            "Do not infect or inflict harm on the system.",
        ),
        (
            "Let us reflect on the tail end of the sprint.",
            "Let us reflect on the tail end of the sprint.",
            "Let us reflect on the tail end of the sprint.",
            "Let us reflect on the tail end of the sprint.",
        ),
        (
            "Build a fast app with real clout.",
            "Build a fast app with real clout.",
            "Build a fast app with real clout.",
            "Build a fast app with real clout.",
        ),
    ];

    for (input, exp_bal, exp_str, exp_off) in cases {
        assert_eq!(
            balanced.apply(input),
            *exp_bal,
            "balanced mismatch for: {input}"
        );
        assert_eq!(
            strict.apply(input),
            *exp_str,
            "strict mismatch for: {input}"
        );
        assert_eq!(off.apply(input), *exp_off, "off mismatch for: {input}");
    }
}

#[test]
fn hard_negative_keep_the_note_secret_and_cloud_storage_both_sides() {
    let matcher = VocabMatcher::compile(&notesector_vocab());

    let cases: &[(&str, &str)] = &[
        (
            "Please keep the note secret until launch.",
            "Please keep the note secret until launch.",
        ),
        (
            "We kept our note secret from competitors.",
            "We kept our note secret from competitors.",
        ),
        (
            "Make the note secret for now.",
            "Make the note secret for now.",
        ),
        (
            "Rotate the note secret key immediately.",
            "Rotate the note secret key immediately.",
        ),
        (
            "Do not leak the note secrets.",
            "Do not leak the note secrets.",
        ),
        (
            "Cloud storage is nearly full.",
            "Cloud storage is nearly full.",
        ),
        (
            "Deploy to Google Cloud Platform.",
            "Deploy to Google Cloud Platform.",
        ),
        ("Back it up in the cloud.", "Back it up in the cloud."),
        (
            "A dark rain cloud rolled in.",
            "A dark rain cloud rolled in.",
        ),
        (
            "AWS cloud infrastructure costs rose.",
            "AWS cloud infrastructure costs rose.",
        ),
        (
            "Open note secret and check crawl errors.",
            "Open NoteSector and check crawl errors.",
        ),
        (
            "Keep using note secret for crawls.",
            "Keep using NoteSector for crawls.",
        ),
        (
            "Check the note secret dashboard.",
            "Check the NoteSector dashboard.",
        ),
        (
            "Note secret's staging report is ready.",
            "NoteSector's staging report is ready.",
        ),
        (
            "Check kubernetes' cluster health.",
            "Check Kubernetes' cluster health.",
        ),
        (
            "Ask cloud to refactor this function.",
            "Ask Claude to refactor this function.",
        ),
        (
            "Open cloud code in the terminal.",
            "Open Claude code in the terminal.",
        ),
    ];

    for (input, expected) in cases {
        assert_eq!(matcher.apply(input), *expected, "input: {input}");
    }
}

#[test]
fn unlisted_note_secret_is_not_fuzzily_replaced_by_layer3() {
    let vocab = vec![entry("v-notesector", "NoteSector", &[])];
    let matcher = VocabMatcher::compile(&vocab);
    assert_eq!(
        matcher.apply("Please keep the note secret."),
        "Please keep the note secret."
    );
    assert_eq!(
        matcher.apply("Open note secret now."),
        "Open note secret now."
    );
}

#[test]
fn disabled_entries_are_ignored_and_hits_are_reported() {
    let mut disabled = entry("v-off", "NoteSector", &["note secret"]);
    disabled.enabled = false;
    let enabled = entry("v-on", "Claude", &["cloud"]);
    let matcher = VocabMatcher::compile(&[disabled, enabled]);

    let result = matcher.apply_with_hits("Open note secret and ask cloud.");
    assert_eq!(result.text, "Open note secret and ask Claude.");
    assert_eq!(result.matched_ids, vec![VocabId::new("v-on")]);
}

#[test]
fn vocabulary_hints_filters_deduplicates_and_orders_by_hits() {
    let mut e1 = entry("1", "NoteSector", &["note secret"]);
    e1.hits = 2;
    let mut e2 = entry("2", "  Claude  ", &["cloud"]);
    e2.hits = 10;
    let mut e3 = entry("3", "notesector", &[]);
    e3.hits = 1;
    let mut e4 = entry("4", "DisabledTerm", &[]);
    e4.enabled = false;
    let e5 = entry("5", "   ", &[]);

    let entries = vec![e1, e2, e3, e4, e5];
    let hints = vocabulary_hints(&entries);
    assert_eq!(hints, vec!["Claude".to_owned(), "NoteSector".to_owned()]);

    let matcher = VocabMatcher::compile(&entries);
    assert_eq!(matcher.hints(), &["Claude", "NoteSector"]);
    assert!(!matcher.is_empty());
}

#[test]
fn apply_vocabulary_convenience_function_matches_compiled_matcher() {
    let vocab = notesector_vocab();
    let out = apply_vocabulary("Open note secret and check note sektor.", &vocab).unwrap();
    assert_eq!(out, "Open NoteSector and check NoteSector.");
}

/// The recommended speech model takes no hints and writes what it knows. Invented names, and what
/// it made of them when a system voice said them.
#[test]
fn a_name_is_found_by_its_sound_in_the_words_written_for_it() {
    let vocab: Vec<VocabEntry> = [
        "Tobiah Lindqvist",
        "Vexera",
        "Quorbit",
        "NoteHarbor",
        "T3 Code",
        "Kasimir Dolan",
    ]
    .iter()
    .map(|term| entry(term, term, &[]))
    .collect();
    let matcher = VocabMatcher::compile(&vocab);
    for (heard, written) in [
        (
            "I asked Tobia Lindquist twice.",
            "I asked Tobiah Lindqvist twice.",
        ),
        ("Open Vexara now.", "Open Vexera now."),
        ("Is vexera's page up?", "Is Vexera's page up?"),
        (
            "We moved to Corbit last week.",
            "We moved to Quorbit last week.",
        ),
        (
            "Put it in note harber today.",
            "Put it in NoteHarbor today.",
        ),
        ("Start tea three code again.", "Start T3 Code again."),
        ("Start T three code again.", "Start T3 Code again."),
        ("Casimir Dolan has it.", "Kasimir Dolan has it."),
    ] {
        assert_eq!(matcher.apply(heard), written);
    }
    for text in [
        "It isn't a note for the harbor.",
        "Take three codes with you.",
        "The orbit is stable, and the core bit is new.",
        "I met Travis and Alexis at the harbor.",
        "He was vexed by the error.",
        "The castle is on the hill.",
    ] {
        assert_eq!(matcher.apply(text), text);
    }
}

/// Raw keeps what the recognizer wrote, except for the ways a word is known to be heard.
#[test]
fn raw_writes_no_name_that_only_sounds_alike() {
    let raw = inflect_core::Settings::default()
        .modes
        .into_iter()
        .find(|m| m.kind == inflect_core::ModeKind::Raw)
        .unwrap_or_else(|| {
            let mut mode = inflect_core::Settings::default().modes.remove(0);
            mode.kind = inflect_core::ModeKind::Raw;
            mode
        });
    let vocab = [entry("v", "Vexera", &["vex era"])];
    let polish = |text: &str| {
        inflect_text::polish_with_rules(text, &raw, &vocab, inflect_text::Formatting::Smart)
            .unwrap()
    };
    assert_eq!(polish("open vexara and vex era"), "open vexara and Vexera");
}
