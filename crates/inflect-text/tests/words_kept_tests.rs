//! Sentences the rules once read as something else than what was said.

use inflect_core::{CodePlace, Mode, ModeKind, ScreenText, VocabEntry, VocabId, VocabSource};
use inflect_text::{
    Formatting, ModelRewrite, Nearby, OwnName, PromptDraft, VocabMatcher, cuts_from_model,
    edit_from_dictation_model, extract_correction, go_on, lay_out_letter, polish_for_place,
    rewrite_from_model,
};

fn polished(said: &str, mode: &Mode, terms: &[&str], place: CodePlace) -> String {
    let entries: Vec<VocabEntry> = terms
        .iter()
        .map(|term| VocabEntry {
            id: VocabId::new(*term),
            term: (*term).to_owned(),
            heard_as: Vec::new(),
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .collect();
    let matcher = VocabMatcher::compile(&entries);
    polish_for_place(said, mode, &matcher, Formatting::Smart, place)
        .unwrap()
        .text
}

#[test]
fn clean_writes_what_was_said() {
    for (said, wrote) in [
        // A sentence that starts after a number.
        (
            "It is at three thirty. Am I late?",
            "It is at 3:30. Am I late?",
        ),
        (
            "There were 25. 15 more came.",
            "There were 25. 15 more came.",
        ),
        (
            "That was the point. Twenty people came.",
            "That was the point. 20 people came.",
        ),
        ("Ask me, um. 15 people came.", "Ask me. 15 people came."),
        // A number and the word it does not belong to.
        (
            "We have one hundred five-star reviews.",
            "We have 100 five-star reviews.",
        ),
        (
            "We sold two hundred and second prize went to Ana.",
            "We sold 200 and second prize went to Ana.",
        ),
        ("Add ten mm of padding.", "Add 10 mm of padding."),
        ("It is a few mm too wide.", "It is a few mm too wide."),
        // Two clauses that open alike.
        (
            "I know what it is, I know what it does.",
            "I know what it is, I know what it does.",
        ),
        (
            "The meeting is over, the meeting notes are out.",
            "The meeting is over, the meeting notes are out.",
        ),
        ("He, um, I think, is late.", "He, I think, is late."),
        (
            "She was like, \"really, you did that?\"",
            "She was like, \"really, you did that?\"",
        ),
        (
            "The sign was like \"closed\".",
            "The sign was like \"closed\".",
        ),
        // Ordinary words that spell a product.
        ("I only shop if I have to.", "I only shop if I have to."),
        ("He speeds up spot checks.", "He speeds up spot checks."),
        ("We need fast API calls.", "We need fast API calls."),
        (
            "The open AI question remains.",
            "The open AI question remains.",
        ),
        (
            "Open it and type script tags by hand.",
            "Open it and type script tags by hand.",
        ),
        ("I drove to get hub caps.", "I drove to get hub caps."),
        ("Push it to get hub.", "Push it to GitHub."),
        (
            "We use React and type script.",
            "We use React and TypeScript.",
        ),
        // Marks and capitals.
        (
            "Bring cups, etc. and a cloth.",
            "Bring cups, etc. and a cloth.",
        ),
        (
            "Bring a jacket, e.g. the blue one.",
            "Bring a jacket, e.g. the blue one.",
        ),
        (
            "We toured the. Louvre last week.",
            "We toured the Louvre last week.",
        ),
        // Corrections.
        ("Meet at 3:30 am, no, 3:30 pm.", "Meet at 3:30 PM."),
        ("Turn the lights off, no, on.", "Turn the lights on."),
        (
            "I bought milk, let me correct that, I bought bread.",
            "I bought bread.",
        ),
    ] {
        assert_eq!(polished(said, &Mode::clean(), &[], CodePlace::Prose), wrote);
    }
}

#[test]
fn professional_takes_no_word_for_a_command_when_the_recognizer_writes_marks() {
    for said in [
        "We launched new line items for the budget.",
        "The training period next week is full.",
        "My comma key is broken.",
    ] {
        assert_eq!(
            polished(said, &Mode::professional(), &[], CodePlace::Prose),
            said
        );
    }
}

#[test]
fn a_term_that_differs_from_a_word_by_its_signs_needs_them() {
    for (term, said, wrote) in [
        ("C++", "Plan C is ready.", "Plan C is ready."),
        (
            "C++",
            "I write C++ and c plus plus.",
            "I write C++ and C++.",
        ),
        (".NET", "The net result is good.", "The net result is good."),
        (".NET", "Use dot net here.", "Use .NET here."),
        ("Ian", "So I an hour ago left.", "So I an hour ago left."),
    ] {
        for mode in [Mode::raw(), Mode::clean()] {
            assert_eq!(polished(said, &mode, &[term], CodePlace::Prose), wrote);
        }
    }
    // Raw keeps what only sounds like a term.
    let said = "The kuberneties cluster is down.";
    assert_eq!(
        polished(said, &Mode::raw(), &["Kubernetes"], CodePlace::Prose),
        said
    );
}

#[test]
fn spoken_code_leaves_other_words_alone() {
    for (said, wrote) in [
        ("Echo equals.", "Echo equals."),
        ("So .env must stay.", ".env must stay."),
        ("So --force is needed.", "--force is needed."),
        (
            "The dash-cam saves to config dot json.",
            "The dash-cam saves to config.json.",
        ),
        ("bunx prettier dash dash write", "bunx prettier --write"),
    ] {
        assert_eq!(polished(said, &Mode::prompt(), &[], CodePlace::Code), wrote);
    }
}

#[test]
fn a_name_is_the_owners_only_when_it_is_theirs() {
    for (account, said, wrote) in [
        ("Дмитрий Волков", "It is done. Best, Анна.", None),
        ("Dana Reed", "Read.", None),
        (
            "Dana Reed",
            "It is done. Best, Read.",
            Some("It is done. Best, Reed."),
        ),
    ] {
        let name = OwnName::from_account(account).unwrap();
        assert_eq!(name.put_right(said, false).as_deref(), wrote, "{said}");
    }
}

#[test]
fn fixing_a_name_does_not_learn_the_word_before_it() {
    let learned = |before: &str, after: &str| {
        let made = extract_correction(before, after).unwrap().unwrap();
        (made.heard, made.replacement)
    };
    let one = |heard: &str, meant: &str| (heard.to_owned(), meant.to_owned());
    assert_eq!(
        learned("Send Quen the file today", "Send Qwen the file today"),
        one("Quen", "Qwen")
    );
    assert_eq!(
        learned(
            "We use Hugging Fase for this",
            "We use Hugging Face for this"
        ),
        one("Hugging Fase", "Hugging Face")
    );
}

#[test]
fn marks_around_a_name_or_a_short_form_stay() {
    let screen = ScreenText {
        pieces: vec!["const listView = open()".to_owned()],
        ..ScreenText::default()
    };
    let nearby = Nearby::new(Some(&screen), &[]);
    let said = "Go to the list, view the first one.";
    assert_eq!(nearby.put_right(said, |_| false), None);

    assert_eq!(
        go_on("cups, plates, etc.", "Bring ", " and a cloth"),
        "cups, plates, etc."
    );
    assert_eq!(
        lay_out_letter("Hi Dana & Marcus, the van is back. Best, Owen", true, None),
        "Hi Dana & Marcus,\n\nThe van is back.\n\nBest,\nOwen"
    );
}

#[test]
fn an_edit_of_a_model_loses_nothing_that_was_said() {
    let prompt = ModeKind::Prompt;
    // "So" opens a German order.
    let said = "So machen wir das Fenster kleiner und den Knopf blau.";
    assert_eq!(
        rewrite_from_model(said, said, said, &prompt, Formatting::Foreign),
        ModelRewrite::Whole(said.to_owned())
    );
    // A start that was dropped goes, whatever else the sentence holds.
    let rules = "Open the staging, the production config of the well-known app.";
    let ModelRewrite::Whole(text) = cuts_from_model(
        rules,
        "Open the production config of the well-known app.",
        &ModeKind::Clean,
    ) else {
        panic!("refused");
    };
    assert_eq!(text, "Open the production config of the well-known app.");
    for (rules, wrote) in [
        ("the second one", "the 2nd one"),
        ("It cost five euros.", "It cost €5."),
    ] {
        match edit_from_dictation_model(rules, wrote, &[]) {
            ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => assert_eq!(text, rules),
            ModelRewrite::Refused(_) => {}
        }
    }
}

#[test]
fn a_prompt_keeps_its_topic_and_every_line_the_model_lost() {
    let draft = PromptDraft::new(
        "The login page. The button is blue. The footer is too tall on small screens.",
        Formatting::Smart,
    );
    let wrote = "Bake a cake.\nThe button is blue.\nThe footer is too tall on small screens.";
    let text = draft.with_answers(false, true, |_| Some(wrote)).text;
    assert!(text.contains("login page"), "{text}");
}

#[test]
fn marks_that_stand_alone_do_not_stop_a_prompt() {
    let said = "I want the - - - - button on the right. No, put it in the menu.";
    let text = PromptDraft::new(said, Formatting::Smart).text();
    assert!(
        text.contains("on the right") && text.contains("in the menu"),
        "{text}"
    );
}
