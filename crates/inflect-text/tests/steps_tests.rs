//! The steps together: a correction in a list, in a mail, in a command and beside a number, a
//! file name in a mail, and the same words where they are meant. Each step reads what the one
//! before it left, so nothing is written twice and no word that was meant goes.

use inflect_core::{CodePlace, Mode};
use inflect_text::{Formatting, VocabMatcher, lay_out_letter, polish_for_place, prepare_for_place};

#[derive(Clone, Copy, PartialEq)]
enum To {
    Mail,
    Notes,
    Editor,
    Terminal,
}
use To::{Editor, Mail, Notes, Terminal};

fn written(said: &str, to: To) -> String {
    let (mode, place) = match to {
        Mail => (Mode::professional(), CodePlace::Prose),
        Notes => (Mode::clean(), CodePlace::Prose),
        Editor => (Mode::prompt(), CodePlace::Code),
        Terminal => (Mode::prompt(), CodePlace::Terminal),
    };
    let matcher = VocabMatcher::default();
    let rules = polish_for_place(said, &mode, &matcher, Formatting::Smart, place)
        .unwrap()
        .text;
    if to == Mail {
        lay_out_letter(&rules, true, None)
    } else {
        rules
    }
}

#[test]
fn a_correction_reaches_into_lists_mails_commands_and_numbers() {
    for (to, said, want) in [
        (
            Notes,
            "We need three things. One, a ladder, no, a step stool. Two, white paint. Three, two \
             brushes.",
            "We need three things:\n1. A step stool\n2. White paint\n3. Two brushes",
        ),
        // The number of an item belongs to the list, and is no number to correct.
        (
            Notes,
            "One, open the file. Two, delete line four. Actually, two, delete line five. Three, \
             save it.",
            "1. Open the file\n2. Delete line 5\n3. Save it",
        ),
        (
            Mail,
            "Hi Nora, can we move the call to Thursday, no wait, Friday at three? The slides are \
             ready. Best, Emil.",
            "Hi Nora,\n\nCan we move the call to Friday at 3? The slides are ready.\n\nBest,\nEmil",
        ),
        (
            Mail,
            "Hi Jonas, I mean, hi Jonah, the keys are at the front desk. Thanks, Ina.",
            "Hi Jonah,\n\nThe keys are at the front desk.\n\nThanks,\nIna",
        ),
        (
            Mail,
            "Hi Ruth, here is what I need. One, the file invoice dot pdf, no, receipt dot pdf. \
             Two, your address. Best, Tim.",
            "Hi Ruth,\n\nHere is what I need:\n1. The file receipt.pdf\n2. Your address\n\nBest,\nTim",
        ),
        (
            Terminal,
            "git reset dash dash hard, no wait, dash dash soft",
            "git reset --soft",
        ),
        (
            Terminal,
            "git commit dash m fix the login, no, fix the logout",
            "git commit -m \"fix the logout\"",
        ),
        (
            Editor,
            "Open source slash server slash routes dot ts, no, index dot ts and add a check.",
            "Open src/server/index.ts and add a check.",
        ),
        (
            Notes,
            "Dinner is at three thirty, no, four.",
            "Dinner is at 4.",
        ),
        (
            Mail,
            "Hello Mr. Falk, the total is four hundred and ten, sorry, four hundred and twenty \
             euros. Please pay by Monday. Kind regards, Ilse Brandt.",
            "Hello Mr. Falk,\n\nThe total is 420 euros. Please pay by Monday.\n\nKind \
             regards,\nIlse Brandt",
        ),
    ] {
        assert_eq!(written(said, to), want, "{said}");
    }
}

#[test]
fn a_no_and_a_wait_that_are_meant_stay_in_every_place() {
    for (to, said, want) in [
        (
            Notes,
            "No, wait for me at the gate.",
            "No, wait for me at the gate.",
        ),
        (
            Notes,
            "Is the shop open? No, it closed at six.",
            "Is the shop open? No, it closed at 6.",
        ),
        (
            Mail,
            "Hi Ada, no, I don't need a ticket. I'll wait until Friday. Best, Finn.",
            "Hi Ada,\n\nNo, I don't need a ticket. I'll wait until Friday.\n\nBest,\nFinn",
        ),
        (
            Editor,
            "If the answer is no, wait five seconds and try again.",
            "If the answer is no, wait 5 seconds and try again.",
        ),
        (
            Terminal,
            "git log dash dash no dash merges",
            "git log --no-merges",
        ),
        (
            Terminal,
            "No, wait, that's the wrong branch.",
            "No, wait, that's the wrong branch.",
        ),
    ] {
        assert_eq!(written(said, to), want, "{said}");
    }
}

/// The finished text goes through every step once more as it is.
#[test]
fn nothing_is_formatted_twice() {
    for (to, said) in [
        (
            Notes,
            "Two things. First, call Ben at nine, no, ten. Second, buy thirty tiles.",
        ),
        (
            Editor,
            "Run it with dash dash verbose, no, dash dash debug and read config dot py.",
        ),
        (
            Terminal,
            "git checkout dash b feature slash login, no, feature slash signup",
        ),
        (
            Mail,
            "Hi Lena, the numbers are in budget dot xlsx, no, costs dot xlsx. Best, Karl.",
        ),
    ] {
        let once = written(said, to);
        assert_eq!(written(&once, to), once, "{said}");
    }
}

/// A language model reads the same words: the right version, with the code in it written.
#[test]
fn a_model_reads_what_is_still_meant() {
    let read = prepare_for_place(
        "Rename config dot py to settings dot py, no, to options dot py at three thirty, no, four.",
        &Mode::prompt(),
        &VocabMatcher::default(),
        Formatting::Smart,
        CodePlace::Code,
    );
    assert_eq!(read.text, "Rename config.py to options.py at 4.");
}
