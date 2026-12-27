//! What a speaker says and takes back, on invented sentences: only the right version stays, and
//! nothing goes where the same words mean something else.

use inflect_core::{Mode, ModeKind};
use inflect_text::{
    AcceptanceDecision, Formatting, ModelRewrite, RejectReason, VocabMatcher, check_model_output,
    cuts_from_model, polish_with_rules, prepare_for_model, without_what_was_taken_back,
};

const CASES: &str = include_str!("../../../fixtures/cleanup/taken-back.tsv");

fn written(text: &str, mode: &Mode) -> String {
    polish_with_rules(text, mode, &[], Formatting::Plain).unwrap()
}

/// Group, input and the text wanted.
fn cases() -> Vec<(&'static str, &'static str, &'static str)> {
    CASES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("id\t"))
        .map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            let [_, _, group, _, input, want] = cells[..] else {
                panic!("a row has six cells: {line}");
            };
            (group, input, if want == "=" { input } else { want })
        })
        .collect()
}

#[test]
fn the_right_version_stays_and_what_was_meant_does_too() {
    let (mut lost, mut missed, mut corrected) = (Vec::new(), Vec::new(), 0);
    for (group, input, want) in cases() {
        let got = written(input, &Mode::clean());
        corrected += usize::from(group == "fix");
        if got != want {
            let line = format!("in   {input}\nwant {want}\ngot  {got}");
            // A correction that stays as it was said is a pity. Anything else is a lost word.
            if group == "fix" && got == written_as_said(input) {
                missed.push(line);
            } else {
                lost.push(line);
            }
        }
    }
    assert!(corrected >= 140);
    assert!(lost.is_empty(), "{} lost:\n{}", lost.len(), lost.join("\n"));
    assert!(
        missed.is_empty(),
        "{} missed:\n{}",
        missed.len(),
        missed.join("\n")
    );
}

/// Clean's text for a correction that was not applied: the first letter is all that changes.
fn written_as_said(input: &str) -> String {
    let mut chars = input.chars();
    let first = chars.next().unwrap().to_uppercase();
    first.chain(chars).collect()
}

#[test]
fn every_mode_but_raw_corrects() {
    let said = "We meet on Monday, no wait, on Tuesday at the harbor.";
    for mode in [Mode::clean(), Mode::prompt(), Mode::professional()] {
        assert_eq!(
            written(said, &mode),
            "We meet on Tuesday at the harbor.",
            "{}",
            mode.name
        );
    }
    assert_eq!(
        written(said, &Mode::casual()),
        "we meet on Tuesday at the harbor"
    );
    assert_eq!(written(said, &Mode::raw()), said);
}

#[test]
fn a_second_pass_changes_nothing() {
    for (_, input, _) in cases() {
        let once = without_what_was_taken_back(input).into_owned();
        assert_eq!(without_what_was_taken_back(&once), once, "{input}");
    }
}

/// Words that answer, excuse, stop someone or stress what they stand by.
#[test]
fn ordinary_words_take_nothing_back() {
    for said in [
        "It makes no difference to me.",
        "He has a coat but no shoes.",
        "Oh no, Kelda, what happened?",
        "Hold on to the rope with both hands.",
        "Let me look in my bag. Hang on a second.",
        "I'm nervous about the exam. I mean, it's a big day.",
        "I don't mean the red one, I mean the blue one.",
        "There is an old lamp in the cellar. Delete that file when you see it.",
        "The queue is full. Delete that. Then restart it.",
        "Thanks, Maria. No, Tom, that one is mine.",
        "Today no, tomorrow yes.",
        "Buy milk, eggs, bread, scratch that.",
        "Scratch that.",
        "I have one brother, no, two.",
        "Nobody said \"on Monday, no, Tuesday\" to me.",
        "On Monday\nNo, Tuesday",
        "If he doesn't eat, wait. If he doesn't eat for two days, call the doctor.",
        "And when the light is red, hold on. When the light is green, press the button.",
        "You're editing the wrong file. I meant the one in the web folder.",
        "She read the old report. I meant the new one, and I told her so.",
    ] {
        assert_eq!(without_what_was_taken_back(said), said);
    }
}

#[test]
fn a_day_is_still_corrected_across_a_full_stop() {
    assert_eq!(
        without_what_was_taken_back("We meet on Tuesday. I meant Wednesday."),
        "We meet on Wednesday."
    );
}

#[test]
fn the_model_reads_the_right_version_only() {
    let matcher = VocabMatcher::compile(&[]);
    let said = "Set the limit to ninety, no wait, nineteen seconds.";
    for mode in [Mode::prompt(), Mode::professional(), Mode::clean()] {
        assert_eq!(
            prepare_for_model(said, &mode, &matcher, Formatting::Plain).text,
            "Set the limit to nineteen seconds."
        );
    }
    assert_eq!(
        prepare_for_model(said, &Mode::raw(), &matcher, Formatting::Plain).text,
        said
    );
}

/// The check knows what the words announce. The rest it guards as before.
#[test]
fn an_edit_may_leave_out_what_was_taken_back_and_nothing_else() {
    let said = "Move the call to Friday, no, Thursday, and tell Nadine about it.";
    for kind in [ModeKind::Professional, ModeKind::Prompt, ModeKind::Clean] {
        let check = |wrote: &str| check_model_output(said, wrote, &kind, Formatting::Smart);
        assert_eq!(
            check("Move the call to Thursday and tell Nadine about it."),
            AcceptanceDecision::Accept(
                "Move the call to Thursday and tell Nadine about it.".to_owned()
            )
        );
        assert_eq!(
            check("Move the call to Thursday."),
            AcceptanceDecision::Reject(RejectReason::DroppedName),
        );
        assert_eq!(
            check("Move the call to Friday and tell Nadine about it."),
            AcceptanceDecision::Reject(RejectReason::DroppedName),
        );
    }
}

/// Where the rules were in doubt a model may settle it, in every mode that asks one.
#[test]
fn a_model_may_settle_what_the_rules_left() {
    let said = "Open the staging, sorry, production dashboard.";
    let wrote = "Open the production dashboard.";
    assert_eq!(written(said, &Mode::clean()), said);
    for kind in [ModeKind::Clean, ModeKind::Prompt] {
        let (ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. }) =
            cuts_from_model(said, wrote, &kind)
        else {
            panic!("refused in {kind:?}");
        };
        assert_eq!(text, wrote);
        // Not the verb with it.
        assert!(matches!(
            cuts_from_model(said, "Production dashboard.", &kind),
            ModelRewrite::Refused(_)
        ));
    }
}

/// The recording may end where another name was to come.
#[test]
fn a_correction_that_breaks_off_after_and_is_no_crash() {
    assert_eq!(
        without_what_was_taken_back("She lives in lisbon i mean porto and"),
        "She lives in porto and",
    );
}
