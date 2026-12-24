use inflect_core::{Mode, ModeId, ModeKind, PolishBackend, VocabEntry, VocabId, VocabSource};
use inflect_text::{
    Formatting, VocabMatcher, polish_with_matcher, polish_with_rules, prepare_for_model,
};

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

fn sample_vocab() -> Vec<VocabEntry> {
    vec![
        vocab_entry("v1", "NoteSector", &["note secret"]),
        vocab_entry("v2", "Claude", &["cloud"]),
        vocab_entry("v3", "Kubernetes", &[]),
        vocab_entry("v4", "Rust", &[]),
    ]
}

#[test]
fn polish_with_rules_handles_raw_clean_professional_and_custom_modes() {
    let vocab = sample_vocab();
    let input = "um so like open note secret and check note secret's crawl errors, you know";

    assert_eq!(
        polish_with_rules(input, &Mode::raw(), &vocab, Formatting::Smart).unwrap(),
        "um so like open NoteSector and check NoteSector's crawl errors, you know"
    );

    assert_eq!(
        polish_with_rules(input, &Mode::clean(), &vocab, Formatting::Smart).unwrap(),
        "So open NoteSector and check NoteSector's crawl errors"
    );

    assert_eq!(
        polish_with_rules(input, &Mode::professional(), &vocab, Formatting::Smart).unwrap(),
        "So open NoteSector and check NoteSector's crawl errors."
    );

    let custom = Mode {
        id: ModeId::new("custom"),
        name: "Custom".to_owned(),
        kind: ModeKind::Custom {
            instructions: "Be concise.".to_owned(),
        },
        polish: PolishBackend::Rules,
    };
    assert_eq!(
        polish_with_rules(input, &custom, &vocab, Formatting::Smart).unwrap(),
        "So open NoteSector and check NoteSector's crawl errors."
    );
}

#[test]
fn polish_with_rules_handles_fast_speech_run_together_transcript() {
    let vocab = sample_vocab();
    let fast_speech = "um we we should refa- refactor notesector and check note sektor's crawl report period new paragraph i dont think notes sector finished on kuberneties yet comma but keep the note secret until cloud storage is ready";

    let polished = polish_with_rules(
        fast_speech,
        &Mode::professional(),
        &vocab,
        Formatting::Smart,
    )
    .unwrap();
    assert_eq!(
        polished,
        "We should refactor NoteSector and check NoteSector's crawl report.\n\nI don't think NoteSector finished on Kubernetes yet, but keep the note secret until cloud storage is ready."
    );

    let second =
        polish_with_rules(&polished, &Mode::professional(), &vocab, Formatting::Smart).unwrap();
    assert_eq!(second, polished);
}

#[test]
fn polish_with_matcher_matches_polish_with_rules_on_fixture_style_sentences() {
    let vocab = sample_vocab();
    let matcher = VocabMatcher::compile(&vocab);
    let filler_fixture = "Um, I think we should, like, refactor the audio ring buffer first, you know, before adding streaming.";

    let via_rules =
        polish_with_rules(filler_fixture, &Mode::clean(), &vocab, Formatting::Smart).unwrap();
    let via_matcher =
        polish_with_matcher(filler_fixture, &Mode::clean(), &matcher, Formatting::Smart).unwrap();
    assert_eq!(via_rules, via_matcher);
    assert_eq!(
        via_rules,
        "I think we should refactor the audio ring buffer first before adding streaming."
    );
}

#[test]
fn polish_with_rules_prompt_example_sentence() {
    let out = polish_with_rules(
        "um so like I think we should, you know, ship it",
        &Mode::clean(),
        &[],
        Formatting::Smart,
    )
    .unwrap();
    assert_eq!(out, "So I think we should ship it");
}

#[test]
fn raw_mode_applies_vocabulary_while_preserving_fillers_and_wording() {
    let vocab = sample_vocab();
    let matcher = VocabMatcher::compile(&vocab);
    let input = "um so like open note secret and check the the errors";

    let expected = "um so like open NoteSector and check the the errors";
    assert_eq!(
        polish_with_rules(input, &Mode::raw(), &vocab, Formatting::Smart).unwrap(),
        expected
    );
    assert_eq!(
        polish_with_matcher(input, &Mode::raw(), &matcher, Formatting::Smart).unwrap(),
        expected
    );
    assert_eq!(
        polish_with_rules("   ", &Mode::raw(), &vocab, Formatting::Smart).unwrap(),
        "   "
    );
}

#[test]
fn a_word_the_speaker_spelled_out_wins_over_the_vocabulary() {
    let vocab = [vocab_entry("john", "John", &["jon"])];
    let clean = |text: &str| polish_with_rules(text, &Mode::clean(), &vocab, Formatting::Smart);

    assert_eq!(
        clean("Contact Jon J O N today.").unwrap(),
        "Contact Jon today."
    );
    assert_eq!(
        clean("Contact Jon J O N today. Jon will call.").unwrap(),
        "Contact Jon today. Jon will call."
    );
    // Without a spelling the vocabulary applies as before, and with the setting off the letters
    // stay.
    assert_eq!(clean("Contact Jon today.").unwrap(), "Contact John today.");
    assert_eq!(
        polish_with_rules(
            "Contact Jon J O N today.",
            &Mode::clean(),
            &vocab,
            Formatting::Plain
        )
        .unwrap(),
        "Contact John J O N today."
    );
}

#[test]
fn smart_formatting_reads_a_dictation_as_english_only_on_english_evidence() {
    let clean =
        |text: &str, formatting| polish_with_rules(text, &Mode::clean(), &[], formatting).unwrap();
    // Spanish with no function word the rules know: the command words are not English here.
    let spanish = "Compra veinte cosas, new line, gracias.";
    assert_eq!(
        clean(spanish, Formatting::Smart),
        clean(spanish, Formatting::Plain)
    );
    let italian = "Metti tutto in ordine, new line, e premi continua.";
    assert_eq!(
        clean(italian, Formatting::Smart),
        clean(italian, Formatting::Plain)
    );
    // One name in another script does not switch an English dictation off.
    assert_eq!(
        clean(
            "Please ask 李 about the twenty five dollars.",
            Formatting::Smart
        ),
        "Please ask 李 about the $25."
    );
    assert_eq!(
        clean("First, call José. Second, email 李.", Formatting::Smart),
        "1. Call José\n2. Email 李"
    );
    // A whole dictation in another script stays as it is.
    let chinese = "我们有三个选项。一，开会。二，写代码。";
    assert_eq!(
        clean(chinese, Formatting::Smart),
        clean(chinese, Formatting::Plain)
    );
}

#[test]
fn a_dictated_list_reaches_a_professional_rewrite_with_every_item_ended() {
    // A Professional rewrite ends each item with a full stop. Given items without one, the
    // model adds each stop itself, and every added stop breaks the draft the local model reads
    // ahead from the transcript. The rules' own output keeps its items as they were.
    let matcher = VocabMatcher::compile(&[]);
    let spoken = "First, check the release checklist. Second, run the benchmark. Finally, paste \
                  the table into the note";
    let for_model = prepare_for_model(spoken, &Mode::professional(), &matcher, Formatting::Smart);
    assert_eq!(
        for_model.text,
        "1. Check the release checklist.\n2. Run the benchmark.\n3. Paste the table into the note."
    );
    assert_eq!(
        polish_with_matcher(spoken, &Mode::clean(), &matcher, Formatting::Smart).unwrap(),
        "1. Check the release checklist\n2. Run the benchmark\n3. Paste the table into the note"
    );
    // Clean asks the model for basic punctuation only, and given ended items the local model
    // dropped the numbers and wrote one paragraph, so a Clean rewrite gets the items as the
    // rules wrote them.
    assert_eq!(
        prepare_for_model(spoken, &Mode::clean(), &matcher, Formatting::Smart).text,
        "1. Check the release checklist\n2. Run the benchmark\n3. Paste the table into the note"
    );
    // A question keeps its mark, and with the setting off nothing is a list.
    let asked = "First, who owns the release? Second, when do we ship";
    assert_eq!(
        prepare_for_model(asked, &Mode::professional(), &matcher, Formatting::Smart).text,
        "1. Who owns the release?\n2. When do we ship."
    );
    assert_eq!(
        prepare_for_model(spoken, &Mode::professional(), &matcher, Formatting::Plain).text,
        spoken
    );
}

#[test]
fn letters_written_as_initials_do_not_end_the_sentence() {
    // The recognizer writes a spelling as initials, "J. O. N.", and the last letter's stop is
    // the letter's own unless a new sentence follows.
    let clean =
        |text: &str| polish_with_rules(text, &Mode::clean(), &[], Formatting::Smart).unwrap();
    assert_eq!(
        clean("Tell John J. O. N. to call me."),
        "Tell Jon to call me."
    );
    assert_eq!(
        clean("Call John J. O. N. He will call back."),
        "Call Jon. He will call back."
    );
}

/// Raw is what the recognizer heard. Every other mode writes the names of tools right, also for
/// the language model, and Casual leaves them their capital.
#[test]
fn names_of_tools_are_written_right_in_every_mode_but_raw() {
    let said = "quen is slow today so open T three code and ask clawed code to check it";
    let matcher = VocabMatcher::default();
    let write = |mode: Mode| polish_with_matcher(said, &mode, &matcher, Formatting::Smart).unwrap();
    assert_eq!(write(Mode::raw()), said);
    let named = "Qwen is slow today so open T3 Code and ask Claude Code to check it";
    assert_eq!(write(Mode::clean()), named);
    assert_eq!(write(Mode::casual()), named);
    assert_eq!(write(Mode::professional()), format!("{named}."));
    assert_eq!(
        prepare_for_model(said, &Mode::professional(), &matcher, Formatting::Smart).text,
        named
    );
}

#[test]
fn a_short_sentence_full_of_names_is_no_other_language() {
    let matcher = VocabMatcher::default();
    assert_eq!(
        polish_with_matcher(
            "ES Lint complains about unused variables",
            &Mode::clean(),
            &matcher,
            Formatting::Plain
        )
        .unwrap(),
        "ESLint complains about unused variables"
    );
}

#[test]
fn a_dictation_in_another_language_keeps_its_words() {
    let matcher = VocabMatcher::default();
    for said in [
        "Ich trage das in die api ein.",
        "El cursor no se mueve en linear.",
    ] {
        assert_eq!(
            polish_with_matcher(said, &Mode::clean(), &matcher, Formatting::Foreign).unwrap(),
            said
        );
    }
}
