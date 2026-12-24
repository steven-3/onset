//! What someone says and what they would write, on invented dictations: restarts, repeats, words
//! said to the listener, and marks where the speaker only took a breath.

use inflect_core::{CodePlace, Mode, ModeKind};
use inflect_text::{
    AcceptanceDecision, Formatting, ModelRewrite, VocabMatcher, check_model_output,
    cuts_from_model, polish_with_rules, prompt_draft_for_place,
};

const CASES: &str = include_str!("../../../fixtures/cleanup/spoken.tsv");

/// A dictation in Prompt before it is laid out in lines.
fn prompt_words(said: &str) -> String {
    let matcher = VocabMatcher::default();
    let (draft, _) = prompt_draft_for_place(
        said,
        &Mode::prompt(),
        &matcher,
        Formatting::Plain,
        CodePlace::Code,
    )
    .unwrap();
    draft.words().to_owned()
}

/// Plain, as digits and lists are another matter.
fn written(text: &str, mode: &Mode) -> String {
    polish_with_rules(text, mode, &[], Formatting::Plain).unwrap()
}

struct Case {
    id: &'static str,
    kind: &'static str,
    input: &'static str,
    clean: &'static str,
    deep: &'static str,
}

fn cases() -> Vec<Case> {
    CASES
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("id\t"))
        .map(|line| {
            let cells: Vec<&str> = line.split('\t').collect();
            let [id, _, kind, input, clean, deep] = cells[..] else {
                panic!("a row has six cells: {line}");
            };
            let clean = if clean == "=" { input } else { clean };
            let deep = if deep == "=" { clean } else { deep };
            Case {
                id,
                kind,
                input,
                clean,
                deep,
            }
        })
        .collect()
}

/// Sentences the speaker joined with a comma. Professional ends them, every other mode leaves the
/// comma.
const SENTENCES_ENDED: &[(&str, &str)] = &[
    ("s129", "We went in. The door was open."),
    ("s134", "We have to stop. We have no more paint."),
    ("s137", "The bus is full. Is that the last one?"),
    (
        "s163",
        "You can take the car. You can take the bike. I don't mind.",
    ),
];

/// The ideal texts were written before the rules, so not every one is reached. What was meant
/// stays in every mode, and most of what was not goes.
#[test]
fn speech_becomes_what_a_person_would_write() {
    let mut misses = Vec::new();
    let mut broken = Vec::new();
    let mut count = 0;
    for case in cases() {
        count += 1;
        for (mode, want) in [
            (Mode::clean(), case.clean),
            (Mode::prompt(), case.deep),
            (Mode::professional(), case.deep),
        ] {
            let ended = SENTENCES_ENDED.iter().find(|(id, _)| *id == case.id);
            let want = match (ended, &mode.kind) {
                (Some((_, ended)), ModeKind::Professional) => ended,
                _ => want,
            };
            // Prompt also cuts openers, "can you" and the "and" before a line, which
            // `prompt_format_tests` covers. What was meant stays in its lines too.
            let got = if matches!(mode.kind, ModeKind::Prompt) && case.kind != "keep" {
                prompt_words(case.input)
            } else {
                written(case.input, &mode)
            };
            if got == want {
                continue;
            }
            let line = format!("{} {}\n  want {want}\n  got  {got}", case.id, mode.name);
            let opener = case.input.starts_with("So ");
            if case.kind == "keep" && !(opener && got.len() + 3 == want.len()) {
                broken.push(line);
            } else {
                misses.push(line);
            }
        }
    }
    assert_eq!(count, 204);
    assert!(
        broken.is_empty(),
        "changed what was meant:\n{}",
        broken.join("\n")
    );
    assert!(
        misses.len() <= 60,
        "{} missed:\n{}",
        misses.len(),
        misses.join("\n")
    );
}

#[test]
fn a_second_pass_changes_nothing() {
    for case in cases() {
        for mode in [Mode::clean(), Mode::prompt(), Mode::professional()] {
            let once = written(case.input, &mode);
            assert_eq!(written(&once, &mode), once, "{} {}", case.id, mode.name);
        }
    }
}

/// Casual is a message to a friend: a restart goes, the way someone talks stays.
#[test]
fn casual_keeps_the_tone() {
    for (said, want) in [
        (
            "It was, honestly, the best soup I ever had, right? And we basically ate all of it.",
            "it was honestly the best soup I ever had right? and we basically ate all of it",
        ),
        (
            "It's kind of a mess, we ran into boxes, into smaller boxes with it.",
            "it's kind of a mess we ran into smaller boxes with it",
        ),
    ] {
        assert_eq!(written(said, &Mode::casual()), want);
    }
}

/// Shapes close to a restart that say two things, and marks that belong.
#[test]
fn what_is_said_twice_on_purpose_stays() {
    for said in [
        "I just said it again and it happened again.",
        "The bee stung him and he left.",
        "I wrote to her and to him.",
        "They looked for this and this and this.",
        "That does not do what you mean when you say it.",
        "There is no road by that name, a street with that name was closed.",
        "I know where the key is, it is gone.",
        "Is it Monday, is it Tuesday?",
        "The food they like, the food they eat every day.",
        "We need nails, we need wood and we need time.",
        "She plays in the A team and in the B team.",
        "He told me what it is, what it does and what it costs.",
        "I would never sell it, I would only lend it.",
        "If only I had known, if only you had told me.",
        "He turned it on, the radio played.",
        "It was a big, bright room.",
        "I think so. That is what she said.",
        "It was. We checked twice.",
        "I don't have to. Move it if you like.",
    ] {
        for mode in [Mode::clean(), Mode::prompt(), Mode::professional()] {
            let got = written(said, &mode);
            if matches!(mode.kind, ModeKind::Professional) {
                // It may end a sentence where the speaker went on.
                let words = |text: &str| text.replace(['.', ',', '?'], "").to_lowercase();
                assert_eq!(words(&got), words(said));
            } else {
                assert_eq!(got, said, "{}", mode.name);
            }
        }
    }
}

/// The recognizer may name the wrong language or none. English word order says nothing about these.
#[test]
fn another_language_keeps_its_words_and_marks() {
    for said in [
        "Ich war in dem Garten, in dem alten Garten.",
        "Die Lampe, die Lampe war an. So kann es bleiben.",
        "In de tuin, in de oude tuin was het stil.",
        "A mi me gusta la sopa, la sopa de mi madre.",
        "Il est dans la maison, dans la grande maison.",
    ] {
        for mode in [Mode::clean(), Mode::prompt(), Mode::professional()] {
            assert_eq!(written(said, &mode), said, "{}", mode.name);
        }
    }
}

/// A model may not take the word that says why, what for or under which condition.
#[test]
fn a_rewrite_keeps_the_words_that_carry_the_logic() {
    let refused = |said: &str, wrote: &str, kind: &ModeKind| {
        matches!(
            check_model_output(said, wrote, kind, Formatting::Smart),
            AcceptanceDecision::Reject(_)
        )
    };
    for (said, wrote) in [
        (
            "It's late, so we should close the shop.",
            "It's late, we should close the shop.",
        ),
        (
            "So it doesn't just hold one box. We need the wide shelf.",
            "It doesn't just hold one box. We need the wide shelf.",
        ),
    ] {
        // "So" at the start of a sentence is put back by the rules or refused.
        let kept = match check_model_output(said, wrote, &ModeKind::Prompt, Formatting::Smart) {
            AcceptanceDecision::Accept(text) => text.to_lowercase().contains("so "),
            AcceptanceDecision::Reject(_) => true,
        };
        assert!(kept, "{said}");
        assert_eq!(
            polish_with_rules(said, &Mode::prompt(), &[], Formatting::Smart).unwrap(),
            said
        );
    }
    for (said, wrote) in [
        (
            "Paint the door, but leave the frame as it is.",
            "Paint the door. Leave the frame as it is.",
        ),
        (
            "Close the window because the heater is on.",
            "Close the window. The heater is on.",
        ),
        (
            "Lock the gate unless the car is still outside.",
            "Lock the gate. The car is still outside.",
        ),
        (
            "Call me if the pump stops during the night.",
            "Call me. The pump stops during the night.",
        ),
    ] {
        for kind in [ModeKind::Professional, ModeKind::Prompt] {
            assert!(refused(said, wrote, &kind), "{kind:?} {said}");
        }
    }
    assert!(!refused(
        "Paint the door but leave the frame, um, as it is.",
        "Paint the door. However, leave the frame as it is.",
        &ModeKind::Professional
    ));
}

#[test]
fn a_model_does_not_take_out_the_so_that_draws_a_conclusion() {
    let said = "The hall is already paid for. So let's use it.";
    let wrote = "The hall is already paid for. Let's use it.";
    assert!(matches!(
        check_model_output(said, wrote, &ModeKind::Professional, Formatting::Smart),
        AcceptanceDecision::Reject(_)
    ));
    let text = match cuts_from_model(said, wrote, &ModeKind::Prompt) {
        ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
        ModelRewrite::Refused(_) => said.to_owned(),
    };
    assert_eq!(text, said);
}
