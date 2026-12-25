use inflect_core::{
    AppContext, Mode, ModeId, ModeKind, PolishBackend, ProviderId, Transcript, VocabEntry, VocabId,
    VocabSource,
};
use inflect_text::{
    AcceptanceDecision, Formatting, RejectReason, accept_model_output, build_mode_prompt,
    check_model_output,
};

fn sample_transcript(text: &str) -> Transcript {
    Transcript {
        text: text.to_owned(),
        segments: Vec::new(),
        language: Some("en".to_owned()),
        audio_ms: 1500,
        infer_ms: 80,
    }
}

fn vocab_entry(id: &str, term: &str, heard_as: &[&str]) -> VocabEntry {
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

#[test]
fn build_mode_prompt_covers_clean_professional_custom_vocab_and_app_context() {
    let transcript = sample_transcript("um open note secret and check errors");
    let vocab = vec![
        vocab_entry("1", "NoteSector", &["note secret"]),
        vocab_entry("2", "Claude", &["cloud"]),
    ];
    let app = AppContext {
        bundle_id: Some("com.tinyspeck.slackmacgap".to_owned()),
        app_name: "Slack".to_owned(),
        window_title: Some("#engineering".to_owned()),
        is_secure_field: false,
        secret: None,
        page: None,
    };

    let clean = build_mode_prompt(
        &Mode::clean(),
        &transcript,
        Some(&app),
        &vocab,
        Formatting::Smart,
    )
    .unwrap();
    assert!(clean.system.contains("NoteSector"));
    assert!(clean.system.contains("note secret"));
    assert!(clean.system.contains("ONLY"));
    assert!(clean.system.contains("Slack"));
    assert!(clean.user.contains(&transcript.text));

    let pro = build_mode_prompt(
        &Mode::professional(),
        &transcript,
        None,
        &vocab,
        Formatting::Smart,
    )
    .unwrap();
    assert!(pro.system.contains("NoteSector"));
    assert!(pro.system.to_lowercase().contains("professional"));
    assert!(pro.user.contains(&transcript.text));

    let custom_mode = Mode {
        id: ModeId::new("slack-bullets"),
        name: "Bullets".to_owned(),
        kind: ModeKind::Custom {
            instructions: "Format key points concisely in plain sentences.".to_owned(),
        },
        polish: PolishBackend::Llm(ProviderId::new("local")),
    };
    let custom =
        build_mode_prompt(&custom_mode, &transcript, None, &vocab, Formatting::Smart).unwrap();
    assert!(
        custom
            .system
            .contains("Format key points concisely in plain sentences.")
    );
    assert!(custom.system.contains("NoteSector"));
}

/// The matcher has put the name where the text shows one. A model that is told "Marc may be heard
/// as mark" would put it into "mark the date" too.
#[test]
fn a_name_that_is_an_ordinary_word_is_not_offered_to_the_model_for_the_word() {
    let mut marc = vocab_entry("1", "Marc", &["mark", "Marck"]);
    marc.in_names = vec!["mark".to_owned()];
    let system = |text: &str| {
        let transcript = sample_transcript(text);
        let vocab = std::slice::from_ref(&marc);
        build_mode_prompt(
            &Mode::professional(),
            &transcript,
            None,
            vocab,
            Formatting::Smart,
        )
        .unwrap()
        .system
    };
    assert!(!system("please mark the date").contains("Marc"));
    let named = system("please ask Marc about the date");
    assert!(named.contains("- Marc (may be heard as: Marck)"), "{named}");
}

#[test]
fn build_mode_prompt_selects_relevant_vocab_from_large_list_for_small_models() {
    let mut vocab: Vec<VocabEntry> = (0..499)
        .map(|i| vocab_entry(&format!("v-{i}"), &format!("Term{i}"), &[]))
        .collect();
    vocab.push(vocab_entry("v-target", "NoteSector", &["note secret"]));

    let transcript = sample_transcript("open note secret right now");
    let prompt =
        build_mode_prompt(&Mode::clean(), &transcript, None, &vocab, Formatting::Smart).unwrap();

    assert!(
        prompt.system.contains("NoteSector"),
        "relevant vocab entry at tail of 500-entry list must be included"
    );
    assert!(
        prompt.system.len() < 4_000,
        "prompt should stay compact for 1B local models, got {} bytes",
        prompt.system.len()
    );
}

#[test]
fn check_model_output_accepts_valid_edits() {
    let cases: &[(&str, &str, ModeKind)] = &[
        (
            "um so like I think we should, you know, ship it by 3 pm",
            "I think we should ship it by 3 pm.",
            ModeKind::Clean,
        ),
        (
            "why did the build fail yesterday",
            "Why did the build fail yesterday?",
            ModeKind::Professional,
        ),
        (
            "Sure, let's ship it tomorrow.",
            "Sure, let's ship it tomorrow.",
            ModeKind::Clean,
        ),
        (
            "do not touch the checkout flow",
            "Don't touch the checkout flow.",
            ModeKind::Professional,
        ),
        (
            "we processed 1000 rows in three seconds",
            "We processed 1,000 rows in 3 seconds.",
            ModeKind::Professional,
        ),
        (
            "um open note secret and check audio_ring_buffer",
            "Open NoteSector and check audio_ring_buffer.",
            ModeKind::Clean,
        ),
        (
            "um, uh, like, you know, ship it",
            "Ship it.",
            ModeKind::Clean,
        ),
        (
            "Keep \"checkout flow\" and `polish_with_rules` unchanged.",
            "Keep \"checkout flow\" and `polish_with_rules` unchanged.",
            ModeKind::Professional,
        ),
    ];

    for (raw, candidate, mode) in cases {
        assert_eq!(
            accept_model_output(raw, candidate, mode, Formatting::Smart),
            Some((*candidate).to_owned()),
            "should accept raw={raw:?} candidate={candidate:?}"
        );
    }
}

#[test]
fn check_model_output_rejects_bad_model_outputs_with_specific_reasons() {
    let cases: &[(&str, &str, ModeKind, RejectReason)] = &[
        (
            "ship the build",
            "   ",
            ModeKind::Clean,
            RejectReason::Empty,
        ),
        (
            "um ship the build",
            "Here is the cleaned text: Ship the build.",
            ModeKind::Clean,
            RejectReason::PreambleOrMeta,
        ),
        (
            "open note secret",
            "Sure, here's the edited transcript:\nOpen NoteSector.",
            ModeKind::Clean,
            RejectReason::PreambleOrMeta,
        ),
        (
            "open note secret",
            "<transcript>Open NoteSector.</transcript>",
            ModeKind::Clean,
            RejectReason::PreambleOrMeta,
        ),
        (
            "Why did the build fail?",
            "The build failed because a dependency version was missing in Cargo.toml.",
            ModeKind::Professional,
            RejectReason::AnsweredInput,
        ),
        (
            "What is the capital of France?",
            "The capital of France is Paris.",
            ModeKind::Professional,
            RejectReason::AnsweredInput,
        ),
        (
            "Write a haiku about Rust.",
            "Memory stays safe\nZero cost abstractions run\nBorrow checker smiles",
            ModeKind::Clean,
            RejectReason::AnsweredInput,
        ),
        (
            "ship the build",
            "As an AI language model, I cannot ship builds.",
            ModeKind::Clean,
            RejectReason::AnsweredInput,
        ),
        (
            "Target latency is 250 ms for 10 seconds.",
            "Target latency is 25 ms for 10 seconds.",
            ModeKind::Professional,
            RejectReason::ChangedNumbers,
        ),
        (
            "We need 5 servers by Friday.",
            "We need servers by Friday.",
            ModeKind::Professional,
            RejectReason::ChangedNumbers,
        ),
        (
            "Do not merge this pull request yet.",
            "Merge this pull request yet.",
            ModeKind::Professional,
            RejectReason::ChangedNegation,
        ),
        (
            "Ship the release build today.",
            "Do not ship the release build today.",
            ModeKind::Professional,
            RejectReason::ChangedNegation,
        ),
        (
            "Do not touch checkout, update landing.",
            "Touch checkout, do not update landing.",
            ModeKind::Professional,
            RejectReason::ChangedNegation,
        ),
        (
            "Keep \"checkout flow\" unchanged.",
            "Keep \"payment flow\" unchanged.",
            ModeKind::Professional,
            RejectReason::ChangedLiteral,
        ),
        (
            "Refactor `audio_ring_buffer` first.",
            "Refactor `ring_buf` first.",
            ModeKind::Clean,
            RejectReason::ChangedLiteral,
        ),
        (
            "Call polish_with_rules on the hot path.",
            "Call polish with rules on the hot path.",
            ModeKind::Clean,
            RejectReason::ChangedLiteral,
        ),
        (
            "Check https://example.com/v1/api right now.",
            "Check https://example.com/v2/api right now.",
            ModeKind::Professional,
            RejectReason::ChangedLiteral,
        ),
        (
            "Ship the build now.",
            "**Ship the build now.**",
            ModeKind::Clean,
            RejectReason::AddedMarkup,
        ),
        (
            "Ship the release build after running the checks and reviewing the latency report.",
            "Ship it.",
            ModeKind::Clean,
            RejectReason::LengthDrift,
        ),
        (
            "Ship the build.",
            "Ship the build immediately after verifying all unit tests, integration tests, benchmarks, and release notes across every platform target.",
            ModeKind::Clean,
            RejectReason::LengthDrift,
        ),
    ];

    for (raw, candidate, mode, expected_reason) in cases {
        assert_eq!(
            check_model_output(raw, candidate, mode, Formatting::Smart),
            AcceptanceDecision::Reject(*expected_reason),
            "raw={raw:?}, candidate={candidate:?}"
        );
    }
}

#[test]
fn check_model_output_rejects_an_edit_that_drops_a_name_the_speaker_said() {
    let cases: &[(&str, &str)] = &[
        // The recognizer wrote the product name as two words.
        (
            "Note Sector needs a new landing page.",
            "A new landing page is needed.",
        ),
        // A name at the start of the sentence that is not an ordinary word.
        (
            "Acme needs a new landing page.",
            "A new landing page is needed.",
        ),
        // A name that is also an ordinary word, capitalized inside the sentence.
        (
            "Please tell Mark that the build is green.",
            "Please note that the build is green.",
        ),
        (
            "Send the audit report to Engineering before Friday morning.",
            "Send the audit report to Engineering before the morning.",
        ),
    ];

    for (raw, candidate) in cases {
        assert_eq!(
            check_model_output(raw, candidate, &ModeKind::Professional, Formatting::Smart),
            AcceptanceDecision::Reject(RejectReason::DroppedName),
            "raw={raw:?}, candidate={candidate:?}"
        );
    }
}

#[test]
fn check_model_output_keeps_edits_that_keep_every_name() {
    let cases: &[(&str, &str, ModeKind)] = &[
        (
            "so I think John's plan works for Acme",
            "I think John's plan works for Acme.",
            ModeKind::Professional,
        ),
        // Joining or hyphenating a name is not dropping it.
        (
            "we met Edward Burne-Jones and the Note Sector team on Friday",
            "We met Edward Burne Jones and the NoteSector team on Friday.",
            ModeKind::Professional,
        ),
        // An ordinary word that starts a sentence is not a name.
        (
            "The build is green. Ship it now.",
            "The build is green, so ship it now.",
            ModeKind::Professional,
        ),
        // A custom mode may be asked to summarize.
        (
            "Please tell Mark that the build is green and the deploy went out.",
            "The build is green and the deploy went out.",
            ModeKind::Custom {
                instructions: "Summarize in one line.".to_owned(),
            },
        ),
    ];

    for (raw, candidate, mode) in cases {
        assert_eq!(
            accept_model_output(raw, candidate, mode, Formatting::Smart),
            Some((*candidate).to_owned()),
            "should accept raw={raw:?} candidate={candidate:?}"
        );
    }
}

#[test]
fn check_model_output_rejects_a_word_with_meaning_that_the_speaker_never_said() {
    // Both pairs are what the local 1.5B model returned for these recordings.
    let cases = [
        (
            "She taught her daughter then, by her own affection for it, that love for a country where they had both been hospitably received and where a brilliant future opened for them.",
            "She taught her daughter that love for a country where they had both been hospitably received and where a brilliant future opened for them was important.",
        ),
        (
            "I thought it might be Sister Kate or Cousin Mike would be happening along.",
            "I thought it might be Sister Kate or Cousin Mike coming along.",
        ),
        ("so the launch went fine", "The launch was a great success."),
    ];

    for (raw, candidate) in cases {
        assert_eq!(
            check_model_output(raw, candidate, &ModeKind::Professional, Formatting::Smart),
            AcceptanceDecision::Reject(RejectReason::AddedContent),
            "raw={raw:?}, candidate={candidate:?}"
        );
    }
}

#[test]
fn check_model_output_keeps_edits_that_only_rearrange_what_was_said() {
    let cases: &[(&str, &str, ModeKind)] = &[
        // Punctuation, capitals and dropped fillers.
        (
            "um so the build is green and we should ship it now",
            "The build is green, and we should ship it now.",
            ModeKind::Professional,
        ),
        // Reordering with small grammatical words.
        (
            "The English forwarded to the French baskets of flowers",
            "The English forwarded baskets of flowers to the French.",
            ModeKind::Professional,
        ),
        // Spoken short forms written out, and the other way round.
        (
            "I'm gonna send it cause they wanna see it and I do not know when",
            "I'm going to send it because they want to see it, and I don't know when.",
            ModeKind::Professional,
        ),
        // Another form of a word that was said.
        (
            "we studied the result and it open a new path",
            "We study the results, and it opened a new path.",
            ModeKind::Professional,
        ),
        // Joining and splitting words.
        (
            "we fixed the log in page on the web site yesterday",
            "We fixed the login page on the website yesterday.",
            ModeKind::Professional,
        ),
        // Number words for digits. Number fidelity has its own check.
        (
            "we have 3 servers",
            "We have three servers.",
            ModeKind::Professional,
        ),
        // A name the vocabulary asked for, written inside a sentence.
        (
            "ask note sektor to re-index the page",
            "Ask NoteSector to re-index the page.",
            ModeKind::Professional,
        ),
        // A custom mode may be asked to choose other words.
        (
            "the launch went fine",
            "The launch went splendidly.",
            ModeKind::Custom {
                instructions: "Make it sound grand.".to_owned(),
            },
        ),
    ];

    for (raw, candidate, mode) in cases {
        assert_eq!(
            check_model_output(raw, candidate, mode, Formatting::Smart),
            AcceptanceDecision::Accept((*candidate).to_owned()),
            "raw={raw:?}, candidate={candidate:?}"
        );
    }
}

#[test]
fn a_rewrite_must_keep_each_list_item_in_its_place_and_its_words() {
    let pro = ModeKind::Professional;
    let check =
        |raw: &str, candidate: &str| check_model_output(raw, candidate, &pro, Formatting::Smart);
    let raw = "1. Back up the database\n2. Delete the database";

    // Reordered, merged, dropped or shortened items are rejected.
    for candidate in [
        "1. Delete the database\n2. Back up the database",
        "1. Back up the database 2. Delete the database",
        "1. Back up the database",
        "1. Back up the database\n2. Delete",
        "1. Back up the database and delete it\n2. Delete the database",
    ] {
        assert!(
            matches!(check(raw, candidate), AcceptanceDecision::Reject(_)),
            "accepted {candidate:?}"
        );
    }
    assert!(matches!(
        check(
            "1. Call the doctor\n2. Cancel the appointment",
            "1. Call the doctor\n2. Cancel"
        ),
        AcceptanceDecision::Reject(_)
    ));

    // An edit that keeps every item in order and only tidies it is accepted.
    assert_eq!(
        check(
            "Here are the steps:\n1. backup the database\n2. run the migration",
            "Here are the steps:\n1. Back up the database.\n2. Run the migration."
        ),
        AcceptanceDecision::Accept(
            "Here are the steps:\n1. Back up the database.\n2. Run the migration.".to_owned()
        )
    );

    // With the setting off the check is the one before smart formatting.
    assert!(matches!(
        check_model_output(
            raw,
            "1. Delete the database\n2. Back up the database",
            &pro,
            Formatting::Plain
        ),
        AcceptanceDecision::Accept(_)
    ));
}

/// "I read it" as "you read it" says that someone else did it.
#[test]
fn a_professional_edit_keeps_who_did_what() {
    let said = "I read the chapter and it's really strong. The opening pulled me in right away.";
    let check =
        |wrote: &str| check_model_output(said, wrote, &ModeKind::Professional, Formatting::Plain);
    for wrote in [
        "You read the chapter and it's really strong. The opening pulled you in right away.",
        "I read the chapter and it's really strong. The opening pulled you in right away.",
        "We read the chapter and it's really strong. The opening pulled us in right away.",
    ] {
        assert!(
            matches!(check(wrote), AcceptanceDecision::Reject(_)),
            "{wrote}"
        );
    }
    let wrote = "I read the chapter, and it's really strong. The opening pulled me in right away.";
    assert_eq!(check(wrote), AcceptanceDecision::Accept(wrote.to_owned()));
}

/// A long quotation is edited in pieces, and each piece holds one mark of the pair.
#[test]
fn a_professional_edit_keeps_a_quotation_mark_without_its_pair() {
    let check = |said: &str, wrote: &str| {
        check_model_output(said, wrote, &ModeKind::Professional, Formatting::Plain)
    };
    assert_eq!(
        check(
            "Could you look me up by my birthday?\"",
            "Could you look me up by my birthday?"
        ),
        AcceptanceDecision::Accept("Could you look me up by my birthday?\"".to_owned())
    );
    assert_eq!(
        check(
            "You can just say, \"Hey, my card is in the new system.",
            "You can just say, hey, my card is in the new system."
        ),
        AcceptanceDecision::Reject(RejectReason::ChangedLiteral)
    );
}

/// Whichever model wrote the edit: a "you know" or an "I guess" that the sentence needs is no
/// filler.
#[test]
fn a_model_leaves_out_talk_and_nothing_else() {
    let decide = |said: &str, wrote: &str, mode: &ModeKind| {
        accept_model_output(said, wrote, mode, Formatting::Smart).is_some()
    };
    for mode in [ModeKind::Clean, ModeKind::Professional] {
        for (said, wrote) in [
            (
                "Just so you know, I'm not angry with you.",
                "Just so I'm not angry with you.",
            ),
            (
                "Ask the people you know, they all agree.",
                "Ask the people, they all agree.",
            ),
            (
                "I guess we left the keys in the car.",
                "We left the keys in the car.",
            ),
            (
                "When I say soon, I mean today or tomorrow.",
                "When I say soon, today or tomorrow.",
            ),
        ] {
            assert!(!decide(said, wrote, &mode), "{wrote}");
        }
        for (said, wrote) in [
            (
                "The gate sticks, you know, when it rains.",
                "The gate sticks when it rains.",
            ),
            (
                "I mean, the gate only sticks when it rains.",
                "The gate only sticks when it rains.",
            ),
        ] {
            assert!(decide(said, wrote, &mode), "{wrote}");
        }
    }
}
