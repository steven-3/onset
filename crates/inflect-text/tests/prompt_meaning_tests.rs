//! A Prompt or Clean edit never changes what was meant. Every sentence here is invented.

use inflect_core::{CodePlace, Mode, ModeKind};
use inflect_text::{
    AcceptanceDecision, Formatting, ModelRewrite, VocabMatcher, check_model_output,
    cuts_from_model, polish_with_rules, prompt_draft_for_place,
};

/// What goes out when the built-in model, asked to leave words out, wrote `model` for `said`.
fn cuts(said: &str, model: &str, mode: &ModeKind) -> String {
    match cuts_from_model(said, model, mode) {
        ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
        ModelRewrite::Refused(_) => said.to_owned(),
    }
}

fn accepts(said: &str, edit: &str) -> bool {
    matches!(
        check_model_output(said, edit, &ModeKind::Prompt, Formatting::Smart),
        AcceptanceDecision::Accept(_)
    )
}

fn report(wrong: &[String]) {
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// No edit of these may be used, whichever model wrote it, and the built-in one, whose edit is
/// taken cut by cut, leaves the sentence as it is.
#[test]
fn an_edit_that_changes_what_was_meant_is_not_used() {
    let changed = [
        // A question about what is possible became an order.
        (
            "Could you manage a bigger garden?",
            "Manage a bigger garden.",
        ),
        ("Could you reach it somehow?", "Reach it somehow."),
        ("Can you fix it without the key?", "Fix it without the key."),
        ("Can you change the color later?", "Change the color later."),
        (
            "Can you remove stains with vinegar?",
            "Remove stains with vinegar.",
        ),
        ("Would you sell the boat?", "Sell the boat."),
        // An unfinished question became an order.
        (
            "Can you close the gate instead of?",
            "Close the gate instead of.",
        ),
        ("Could you open the box and?", "Open the box and."),
        ("Can you move the?", "Move the."),
        // A wish became an order that says nothing.
        (
            "I want you to be able to fetch my notes.",
            "Be able to fetch my notes.",
        ),
        // A word moved or a pointer went.
        (
            "She took the sticker off that box.",
            "She took off the sticker box.",
        ),
        (
            "She took the sticker off that box.",
            "She took the sticker off the box.",
        ),
        (
            "Paint the door red and the gate white.",
            "Paint the door white and the gate red.",
        ),
        (
            "Move that shelf next to this one.",
            "Move shelf next to this one.",
        ),
        // A condition or a limit went, or holds for something else.
        (
            "The point is to mean that if you buy two, it is 20% off.",
            "The point is to buy two, it is 20% off.",
        ),
        (
            "Make sure it fits and the colours match if it is reused.",
            "Make sure it fits. The colours match. If it is reused.",
        ),
        (
            "I want the lid to fit and the box to close.",
            "I want the lid to fit. The box to close.",
        ),
        (
            "Check that it runs and the light is on.",
            "Check that it runs. The light is on.",
        ),
        ("Only paint the door.", "Paint the door."),
        (
            "Use the ladder instead of the chair.",
            "Use the ladder of the chair.",
        ),
        (
            "Leave the light on until we are back.",
            "Leave the light on, we are back.",
        ),
        ("Do not call unless it leaks.", "Do not call. It leaks."),
        (
            "Bring the red cup or the blue cup.",
            "Bring the red cup, the blue cup.",
        ),
        (
            "Or we could wait for the rain to stop.",
            "We could wait for the rain to stop.",
        ),
        // A word that is filler elsewhere.
        ("Take the right door.", "Take the door."),
        ("The pump works well.", "The pump works."),
        // A preposition became another or went.
        (
            "The obstacle with trains is the noise.",
            "The obstacle to trains is the noise.",
        ),
        ("Send the letter from Ana.", "Send the letter to Ana."),
        (
            "Put the lamp on the table by the door.",
            "Put the lamp on the table the door.",
        ),
        // A subject went, and the fragment before it stayed.
        ("It, you can hear the birds.", "It can hear the birds."),
        // A clause that states a fact went.
        (
            "Print the plan we have where guests park.",
            "Print the plan where guests park.",
        ),
        ("Fix the gate that is stuck.", "Fix the gate."),
        // Two sentences became one.
        (
            "It is far, whatever. How can we get there?",
            "It is far, how can we get there?",
        ),
        // The thought someone had runs into the words before it.
        (
            "To me it's like, okay, rent could go up.",
            "To me it's rent could go up.",
        ),
    ];
    let mut wrong = Vec::new();
    for (said, edit) in changed {
        if accepts(said, edit) {
            wrong.push(format!("used {edit:?}\n for {said:?}"));
        }
        for mode in [ModeKind::Prompt, ModeKind::Clean] {
            let out = cuts(said, edit, &mode);
            if out != said {
                wrong.push(format!("{mode:?} cut {said:?}\n to {out:?}"));
            }
        }
    }
    report(&wrong);
}

#[test]
fn an_edit_adds_no_quote_marks() {
    for (said, edit) in [
        (
            "He wrote, see you soon, and left the note there.",
            "He wrote, \"see you soon,\" and left the note there.",
        ),
        (
            "The sign says no parking here.",
            "The sign says “no parking” here.",
        ),
    ] {
        for kind in [ModeKind::Prompt, ModeKind::Clean, ModeKind::Professional] {
            assert!(
                !matches!(
                    check_model_output(said, edit, &kind, Formatting::Smart),
                    AcceptanceDecision::Accept(_)
                ),
                "{edit}"
            );
        }
        assert_eq!(cuts(said, edit, &ModeKind::Prompt), said);
    }
    let quoted = "The sign says \"no parking\" here, um, today.";
    let edit = "The sign says \"no parking\" here, today.";
    assert!(accepts(quoted, edit));
}

/// What an edit may still do.
#[test]
fn an_edit_that_only_tightens_is_used() {
    let fine = [
        ("Can you fix the gate, please?", "Fix the gate."),
        ("Could you please water the plants?", "Water the plants."),
        (
            "Could you check if the lamp is on?",
            "Check if the lamp is on.",
        ),
        (
            "Can you tell me why the pump is loud?",
            "Tell me why the pump is loud.",
        ),
        (
            "Can you tell me what the lid is made of?",
            "Tell me what the lid is made of.",
        ),
        (
            "Can you open the box and close the gate?",
            "Open the box and close the gate.",
        ),
        ("I want you to fetch my notes.", "Fetch my notes."),
        (
            "Could you take a look at the pump?",
            "Take a look at the pump.",
        ),
        ("Would you mind moving the chairs?", "Move the chairs."),
        (
            "So the lid is loose and it rattles.",
            "The lid is loose. It rattles.",
        ),
        ("And the lid, the lid is loose.", "The lid is loose."),
        (
            "Can you add a shelf and then paint the wall?",
            "- Add a shelf\n- Then paint the wall",
        ),
        (
            "Rename the box and tell me if the label fits.",
            "Rename the box. Tell me if the label fits.",
        ),
        (
            "Um, could you manage a bigger garden, you know, with help?",
            "Could you manage a bigger garden with help?",
        ),
    ];
    let wrong: Vec<String> = fine
        .iter()
        .filter(|(said, edit)| !accepts(said, edit))
        .map(|(said, edit)| {
            let why = check_model_output(said, edit, &ModeKind::Prompt, Formatting::Smart);
            format!("{why:?} {edit:?}\n for {said:?}")
        })
        .collect();
    report(&wrong);
}

/// The built-in model's edit: what may go goes, and the rest of the sentence stays.
#[test]
fn the_built_in_model_cuts_only_what_says_nothing() {
    let prompt = ModeKind::Prompt;
    let clean = ModeKind::Clean;
    let mut wrong = Vec::new();
    for (mode, said, model, want) in [
        (
            &prompt,
            "So, could you manage a bigger garden?",
            "Manage a bigger garden.",
            "Could you manage a bigger garden?",
        ),
        (
            &prompt,
            "Can you check the pump and like listen for a rattle?",
            "Check the pump and listen for a rattle.",
            "Check the pump and listen for a rattle.",
        ),
        // The model joined two sentences and moved a word: the filler still goes.
        (
            &prompt,
            "The lid is basically stuck. Take the tape off that box.",
            "The lid is stuck, take off the tape box.",
            "The lid is basically stuck. Take the tape off that box.",
        ),
        (
            &prompt,
            "We can basically keep the lid. Take the tape off that box.",
            "We can keep the lid, take off the tape box.",
            "We can keep the lid. Take the tape off that box.",
        ),
        (
            &prompt,
            "Maybe the lid should be wider.",
            "The lid should be wider.",
            "Maybe the lid should be wider.",
        ),
        (&prompt, "Yeah, you can.", "You can.", "Yeah, you can."),
        (
            &prompt,
            "Could you maybe look into the noise in the pump?",
            "Look into the noise in the pump.",
            "Look into the noise in the pump.",
        ),
        // Words that look like a start said twice, and are not.
        (
            &clean,
            "Disable the disable button when it is off.",
            "Disable button when it is off.",
            "Disable the disable button when it is off.",
        ),
        (
            &clean,
            "It's the one the coffee shop uses.",
            "It's the coffee shop uses.",
            "It's the one the coffee shop uses.",
        ),
        (
            &clean,
            "She called it again and it rang again.",
            "She called it and it rang again.",
            "She called it again and it rang again.",
        ),
        (
            &clean,
            "Make it super bright, actually, like a lamp.",
            "Make it super like a lamp.",
            "Make it super bright, actually, like a lamp.",
        ),
        (
            &clean,
            "Sing the song, the slow one, at the end.",
            "Sing the slow one, at the end.",
            "Sing the song, the slow one, at the end.",
        ),
        (
            &clean,
            "Leave it until the until it's dry.",
            "Leave it until it's dry.",
            "Leave it until it's dry.",
        ),
        (
            &clean,
            "The cook was like, scratch that, we have no soup.",
            "The cook was we have no soup.",
            "The cook was like, scratch that, we have no soup.",
        ),
        (
            &clean,
            "The driver was like, oh, you can sit here.",
            "The driver was oh, you can sit here.",
            "The driver was like, oh, you can sit here.",
        ),
        (
            &clean,
            "Ask what size it is, so it will fit.",
            "Ask what size it will fit.",
            "Ask what size it is, so it will fit.",
        ),
        // The correction holds for what "not" denies.
        (
            &clean,
            "Paint the lid, not the box, I meant the tray.",
            "Paint the lid, not the tray.",
            "Paint the lid, not the box, I meant the tray.",
        ),
        (
            &clean,
            "So I'm like, fine, leave it there.",
            "So I'm fine, leave it there.",
            "So I'm like, fine, leave it there.",
        ),
        (
            &clean,
            "Okay, honestly, I'm lost.",
            "Okay I'm lost.",
            "Okay, I'm lost.",
        ),
        // Speech without a mark takes the model's, and speech with marks keeps its own.
        (
            &prompt,
            "can you send the letter to ana",
            "Send the letter to Ana.",
            "Send the letter to Ana.",
        ),
        (
            &prompt,
            "Paint the lid, if it is dry call me.",
            "Paint the lid if it is dry, call me.",
            "Paint the lid, if it is dry call me.",
        ),
        // A clause that names what it says, not a start said twice.
        (
            &clean,
            "So what she does is she does the roof, she paints it.",
            "So what she does the roof, she paints it.",
            "So what she does is she does the roof, she paints it.",
        ),
        // A tag takes its question mark with it.
        (
            &clean,
            "It has lids and stuff, you know what I mean?",
            "It has lids and stuff.",
            "It has lids and stuff.",
        ),
        (
            &prompt,
            "What I want is a yard that is not messy, you know what I mean?",
            "What I want is a yard that is not messy.",
            "What I want is a yard that is not messy.",
        ),
        (
            &prompt,
            "It's kind of dangerous for the dog.",
            "It's dangerous for the dog.",
            "It's kind of dangerous for the dog.",
        ),
        (
            &clean,
            "He's kind of slow today.",
            "He's slow today.",
            "He's kind of slow today.",
        ),
        // A name after a cut keeps its comma.
        (
            &clean,
            "Ask the neighbours, like, Pat and Lee.",
            "Ask the neighbours Pat and Lee.",
            "Ask the neighbours, Pat and Lee.",
        ),
        // Two sides that do not read on keep the comma or the dash that stood there.
        (
            &clean,
            "It rained, basically, the match was off.",
            "It rained the match was off.",
            "It rained, the match was off.",
        ),
        (
            &clean,
            "He left — you know — we stayed.",
            "He left we stayed.",
            "He left — we stayed.",
        ),
        (
            &clean,
            "The gate opened, honestly, with a loud noise.",
            "The gate opened with a loud noise.",
            "The gate opened with a loud noise.",
        ),
        // And with no mark there, the filler stays.
        (
            &prompt,
            "It breaks when obviously with the lid open it can work.",
            "It breaks when with the lid open it can work.",
            "It breaks when obviously with the lid open it can work.",
        ),
        (
            &prompt,
            "We need obviously they want a roof.",
            "We need they want a roof.",
            "We need obviously they want a roof.",
        ),
        (
            &prompt,
            "The lid is obviously loose.",
            "The lid is loose.",
            "The lid is loose.",
        ),
        // The word that would be left alone keeps its filler.
        (
            &clean,
            "It seems to, like, with the lid.",
            "It seems to with the lid.",
            "It seems to, like, with the lid.",
        ),
        // "But" and "or" stay when the start after them is dropped.
        (
            &clean,
            "But we could, we could wait.",
            "We could wait.",
            "But we could wait.",
        ),
        // Another verb came back, not the same.
        (
            &clean,
            "We should, we could paint it and then we should wait.",
            "We could paint it and then we should wait.",
            "We should, we could paint it and then we should wait.",
        ),
        (
            &clean,
            "I don't, I like it when they don't call.",
            "I like it when they don't call.",
            "I don't, I like it when they don't call.",
        ),
    ] {
        let out = cuts(said, model, mode);
        if out != want {
            wrong.push(format!("{said:?}\n want {want:?}\n got  {out:?}"));
        }
    }
    report(&wrong);
}

/// Tags and tails that ask and add nothing, which the Prompt rules cut without a model.
#[test]
fn prompt_rules_cut_empty_tags_and_tails() {
    let mut wrong = Vec::new();
    for (said, want) in [
        ("It's a big yard, you know what I mean?", "It's a big yard."),
        (
            "The shelf is full, right? So put it on the floor.",
            "The shelf is full. So put it on the floor.",
        ),
        ("Paint it blue or whatever.", "Paint it blue."),
        (
            "Bring chairs, cups, or whatever. Then call me.",
            "Bring chairs, cups. Then call me.",
        ),
        // These ask, choose, or belong to the sentence.
        ("The shelf is full, right?", "The shelf is full, right?"),
        (
            "The shelf is full, right? Check it.",
            "The shelf is full, right? Check it.",
        ),
        (
            "Is the shelf full, right? So wait.",
            "Is the shelf full, right? So wait.",
        ),
        (
            "Do we turn right? So the bridge is closed.",
            "Do we turn right? So the bridge is closed.",
        ),
        ("Do you know what I mean?", "Do you know what I mean?"),
        (
            "Take the bus or whatever he drives.",
            "Take the bus or whatever he drives.",
        ),
    ] {
        let matcher = VocabMatcher::compile(&[]);
        let (draft, _) = prompt_draft_for_place(
            said,
            &Mode::prompt(),
            &matcher,
            Formatting::Smart,
            CodePlace::Code,
        )
        .unwrap();
        let got = draft.words();
        if got != want {
            wrong.push(format!("{said:?}\n want {want:?}\n got  {got:?}"));
        }
        // Clean cuts the tag no one answers, and leaves "or whatever".
        let clean = polish_with_rules(said, &Mode::clean(), &[], Formatting::Smart).unwrap();
        let tail = said.contains("whatever");
        if clean != if tail { said } else { want } {
            wrong.push(format!("Clean changed {said:?}\n to {clean:?}"));
        }
    }
    report(&wrong);
}
