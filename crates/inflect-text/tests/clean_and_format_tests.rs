use inflect_core::ModeKind;
use inflect_text::{apply_formatting, remove_fillers};

#[test]
fn remove_fillers_cleans_hesitations_phrases_stutters_and_false_starts() {
    let cases: &[(&str, &str)] = &[
        (
            "Um, I think we should ship it.",
            "I think we should ship it.",
        ),
        (
            "Uh, er, hmm, let's check the logs.",
            "Let's check the logs.",
        ),
        (
            "We need to, um, deploy this today.",
            "We need to deploy this today.",
        ),
        ("You know, we should ship it.", "We should ship it."),
        ("We should, you know, ship it.", "We should ship it."),
        ("I mean, it works fine.", "It works fine."),
        (
            "We, sort of, need to refactor this.",
            "We need to refactor this.",
        ),
        (
            "I kind of want to rewrite the parser.",
            "I want to rewrite the parser.",
        ),
        (
            "Um, I think we should, like, refactor the audio ring buffer first, you know, before adding streaming.",
            "I think we should refactor the audio ring buffer first before adding streaming.",
        ),
        (
            "Like, we need to fix the build.",
            "We need to fix the build.",
        ),
        (
            "um so like I think we should, you know, ship it",
            "So I think we should ship it",
        ),
        (
            "It was like really slow yesterday.",
            "It was really slow yesterday.",
        ),
        ("Check the the ring buffer.", "Check the ring buffer."),
        ("I I think we can ship it.", "I think we can ship it."),
        (
            "I think I think we should ship it.",
            "I think we should ship it.",
        ),
        (
            "We should refa- refactor the code.",
            "We should refactor the code.",
        ),
        ("Th- the tests are passing.", "The tests are passing."),
        ("We should, uh, we need to ship it.", "We need to ship it."),
        (
            "I want to, um, I need to check the logs.",
            "I need to check the logs.",
        ),
        ("I was, uh, I am ready now.", "I am ready now."),
        ("um, uh, hmm", ""),
    ];

    for (input, expected) in cases {
        assert_eq!(remove_fillers(input).unwrap(), *expected, "input: {input}");
    }
}

#[test]
fn remove_fillers_preserves_meaningful_words_quotes_and_legitimate_doubles() {
    let cases: &[&str] = &[
        "I like Rust.",
        "I would like to deploy today.",
        "It looks like rain.",
        "Sounds like a solid plan.",
        "Tools like ripgrep are fast.",
        "What is it like?",
        "It was like a rocket.",
        "Something like 50 milliseconds.",
        "Do you know where the config lives?",
        "If you know the password, type it.",
        "I mean to finish this today.",
        "I mean it.",
        "What kind of database is this?",
        "This sort of bug is tricky.",
        "A kind of cache.",
        "Not really, kind of.",
        "He went to the ER last night.",
        "The margin is 5 mm wide.",
        "Uh-huh, that makes sense.",
        "I know that that works.",
        "She had had enough.",
        "It is very very fast.",
        "I know I can fix it.",
        "I think I found the bug.",
        "He said he would join.",
        "He said \"um, like, you know\" during the demo.",
        "Run `um_test` before shipping.",
    ];

    for input in cases {
        assert_eq!(
            remove_fillers(input).unwrap(),
            *input,
            "should preserve: {input}"
        );
    }
}

#[test]
fn apply_formatting_professional_rules_positive_and_negative() {
    let cases: &[(&str, &str)] = &[
        ("ship the release build", "Ship the release build."),
        (
            "can you review this pull request",
            "Can you review this pull request?",
        ),
        ("why did the build fail", "Why did the build fail?"),
        ("have a great weekend", "Have a great weekend."),
        ("do not merge yet", "Do not merge yet."),
        ("what we need is more tests", "What we need is more tests."),
        (
            "how to configure the server",
            "How to configure the server.",
        ),
        (
            "hi Sarah comma please review the PR period new paragraph thanks",
            "Hi Sarah, please review the PR.\n\nThanks.",
        ),
        (
            "first item new line second item",
            "First item\nSecond item.",
        ),
        ("are we ready question mark", "Are we ready?"),
        ("great work exclamation point", "Great work!"),
        (
            "there is a grace period of 30 days",
            "There is a grace period of 30 days.",
        ),
        ("add a trailing comma here", "Add a trailing comma here."),
        ("insert a new line of code", "Insert a new line of code."),
        (
            "start a new paragraph after the quote",
            "Start a new paragraph after the quote.",
        ),
        (
            "the billing period ends Friday",
            "The billing period ends Friday.",
        ),
        (
            "i dont think youre ready and we cant wait",
            "I don't think you're ready and we can't wait.",
        ),
        (
            "im sure thats why it didnt work",
            "I'm sure that's why it didn't work.",
        ),
        (
            "i feel ill when he lets us wait",
            "I feel ill when he lets us wait.",
        ),
        (
            "hello , world ! the cost is $ 50 or 25 % off at 10 : 30 .",
            "Hello, world! The cost is $50 or 25% off at 10:30.",
        ),
        (
            "pi is 3 . 14 and count is 1 , 000",
            "Pi is 3.14 and count is 1,000.",
        ),
        (
            "check ( staging ) and https://example.com/v1.2/status",
            "Check (staging) and https://example.com/v1.2/status.",
        ),
        (
            "iPhone and macOS run NoteSector fast",
            "iPhone and macOS run NoteSector fast.",
        ),
    ];

    for (input, expected) in cases {
        assert_eq!(
            apply_formatting(input, &ModeKind::Professional).unwrap(),
            *expected,
            "input: {input}"
        );
    }
}

#[test]
fn professional_puts_the_end_mark_in_place_of_a_last_comma() {
    let cases: &[(&str, &str)] = &[
        (
            "Can we move the meeting to two,",
            "Can we move the meeting to two?",
        ),
        ("The boxes are in the hall,", "The boxes are in the hall."),
        ("Bring the ladder; ", "Bring the ladder."),
    ];
    for (input, expected) in cases {
        assert_eq!(
            apply_formatting(input, &ModeKind::Professional).unwrap(),
            *expected,
            "input: {input}"
        );
    }
}

#[test]
fn apply_formatting_raw_and_clean_modes() {
    assert_eq!(
        apply_formatting("  um raw   text  ", &ModeKind::Raw).unwrap(),
        "  um raw   text  "
    );
    assert_eq!(
        apply_formatting("i think  we should ship it", &ModeKind::Clean).unwrap(),
        "I think we should ship it"
    );
    assert_eq!(
        apply_formatting("hello , world . next sentence", &ModeKind::Clean).unwrap(),
        "Hello, world. Next sentence"
    );
    assert_eq!(
        apply_formatting("   ", &ModeKind::Professional).unwrap(),
        ""
    );
}

#[test]
fn remove_fillers_drops_unpunctuated_fillers_the_recognizer_left_without_commas() {
    let cases: &[(&str, &str)] = &[
        (
            "NoteSector needs you know a new landing page",
            "NoteSector needs a new landing page",
        ),
        (
            "The conversion rate is like way too low",
            "The conversion rate is way too low",
        ),
        ("It was like too slow to use.", "It was too slow to use."),
        (
            "Open the you know settings page.",
            "Open the settings page.",
        ),
        (
            "We want to you know ship it today.",
            "We want to ship it today.",
        ),
    ];

    for (input, expected) in cases {
        assert_eq!(remove_fillers(input).unwrap(), *expected, "input: {input}");
    }
}

#[test]
fn remove_fillers_keeps_you_know_when_it_is_what_the_speaker_means() {
    let cases: &[&str] = &[
        "Do you know a good place to eat?",
        "I think you know the answer.",
        "I'll have you know the build is green.",
        "The problem is you know too much.",
        "Give it to you know who.",
        "This you know already.",
    ];

    for input in cases {
        assert_eq!(remove_fillers(input).unwrap(), *input, "input: {input}");
    }
}

#[test]
fn casual_and_clean_keep_the_same_words() {
    for input in [
        "um so we should, you know, ship it by 3 pm",
        "no, don't merge it yet",
        "I'll call Sam about the 2 o'clock",
    ] {
        let clean = apply_formatting(&remove_fillers(input).unwrap(), &ModeKind::Clean).unwrap();
        let casual = apply_formatting(&remove_fillers(input).unwrap(), &ModeKind::Casual).unwrap();
        let words = |text: &str| -> Vec<String> {
            text.split_whitespace()
                .map(|w| {
                    w.trim_matches(|c: char| !c.is_alphanumeric())
                        .to_lowercase()
                })
                .collect()
        };
        assert_eq!(words(&clean), words(&casual), "{input}");
    }
}
