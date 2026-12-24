//! What a dictation in the Prompt mode looks like: one plain line that says what to do, then the
//! details as a list. The words themselves are in `prompt_cleanup_tests.rs`.

use inflect_core::{CodePlace, Mode};
use inflect_text::{Formatting, PromptRewrite, VocabMatcher, prompt_draft_for_place};

fn draft(said: &str) -> inflect_text::PromptDraft {
    let matcher = VocabMatcher::compile(&[]);
    prompt_draft_for_place(
        said,
        &Mode::prompt(),
        &matcher,
        Formatting::Smart,
        CodePlace::Code,
    )
    .unwrap()
    .0
}

/// The prompt with a model that writes `lead` and `lines`, whatever group it is asked about.
fn with_model(said: &str, lead: &str, lines: &str) -> PromptRewrite {
    draft(said).with_answers(true, false, |ask| {
        Some(if ask.ends_with("Write only the first line.") {
            lead
        } else {
            lines
        })
    })
}

fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(said, want)| {
            let got = draft(said).text();
            (got != *want).then(|| format!("said: {said}\n--- got\n{got}\n--- want\n{want}\n"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_request_says_what_to_do_and_then_lists_the_details() {
    check(&[
        (
            "Okay so the timer keeps running when I close the lid. Can you stop it then? And, um, when I open it again it should ask me if I want to go on.",
            "The timer keeps running when I close the lid.\n- Stop it then.\n- When I open it again it should ask me if I want to go on.",
        ),
        // One thought stays one line, and so does a short second one.
        ("Um, run the tests again.", "Run the tests again."),
        (
            "Can you delete the old build folder? But not the one in packages.",
            "Delete the old build folder. But not the one in packages.",
        ),
        // A question stays a question.
        (
            "Hey, so why does the worker restart every night?",
            "Why does the worker restart every night?",
        ),
        (
            "Can we use the same component for both pages?",
            "Can we use the same component for both pages?",
        ),
        (
            "Which file, which file decides what goes into the installer?",
            "Which file decides what goes into the installer?",
        ),
    ]);
}

#[test]
fn a_topic_alone_is_no_first_line() {
    check(&[
        (
            "Yeah, so the calendar. The week should start on Monday. And show the birthdays.",
            "Work on the calendar.\n- The week should start on Monday.\n- Show the birthdays.",
        ),
        (
            "This one's about the backup and it's a bit longer. Keep it for 30 days. Send a message when it fails.",
            "Work on the backup.\n- Keep it for 30 days.\n- Send a message when it fails.",
        ),
        (
            "Two things. The menu is too wide on a phone. And the logo is blurry on my screen.",
            "2 things:\n- The menu is too wide on a phone.\n- The logo is blurry on my screen.",
        ),
        (
            "There are some issues with the print view. The menu is too wide. The logo is blurry on my screen.",
            "Some issues with the print view:\n- The menu is too wide.\n- The logo is blurry on my screen.",
        ),
    ]);
}

#[test]
fn steps_in_their_order_are_numbered() {
    check(&[
        (
            "First run the migration on staging, then check the row counts, and then run it on production. Don't touch the old table.",
            "1. Run the migration on staging.\n2. Check the row counts.\n3. Run it on production.\n- Don't touch the old table.",
        ),
        (
            "I want to get rid of the old logger. So first find every call, then replace it, then delete the file, and at the end run the linter.",
            "I want to get rid of the old logger:\n1. Find every call.\n2. Replace it.\n3. Delete the file.\n4. At the end run the linter.",
        ),
        // What happened is no list of steps.
        (
            "The test fails, then it passes, then it fails again. Find out why. Don't add a retry.",
            "The test fails, then it passes, then it fails again.\n- Find out why.\n- Don't add a retry.",
        ),
    ]);
}

#[test]
fn a_correction_stands_in_place_of_what_it_corrects() {
    check(&[
        (
            "Make the sidebar 240 pixels wide. No wait, 260.",
            "Make the sidebar 260 pixels wide.",
        ),
        (
            "Set the timeout to 20 minutes, no, sorry, 30 minutes, and only for admins.",
            "Set the timeout to 30 minutes, and only for admins.",
        ),
        (
            "Put the button on the left, or no, on the right, next to the title.",
            "Put the button on the right, next to the title.",
        ),
        (
            "I want the export button on the right. Or actually, no, put it in the menu under Share.",
            "Put the export button in the menu under Share.",
        ),
        (
            "Rename it everywhere, no wait, only in the api folder.",
            "Rename it only in the api folder.",
        ),
        (
            "The button does nothing, no error, no message. Find out why.",
            "The button does nothing, no error, no message. Find out why.",
        ),
    ]);
}

#[test]
fn a_step_taken_back_and_a_word_said_twice_read_well() {
    check(&[
        (
            "First pull the branch, then build the installer. After that run the smoke test and publish. Actually no, don't publish, I'll do that later.",
            "1. Pull the branch.\n2. Build the installer.\n3. After that run the smoke test. Don't publish, I'll do that later.",
        ),
        (
            "The status page is too quiet. It should check the server every ten seconds, no, every minute is fine. Show the time of the last check.",
            "The status page is too quiet.\n- It should check the server every minute.\n- Show the time of the last check.",
        ),
        (
            "The print view is empty in some browsers. Try it with Chrome and Firefox, um, Firefox is always the slow one. Leave the margins alone.",
            "The print view is empty in some browsers.\n- Try it with Chrome and Firefox, Firefox is always the slow one.\n- Leave the margins alone.",
        ),
        // Praise is no request, and neither is what was added at the end.
        (
            "I really like the new footer. One thing though, the links are too close together. Give them more room.",
            "The links are too close together.\n- I really like the new footer.\n- Give them more room.",
        ),
        (
            "We have this job that sends the reports, and last week it sent them to people who had left the company months ago. That can't happen again. Also add a flag to turn it off.",
            "We have this job that sends the reports, and last week it sent them to people who had left the company months ago.\n- That can't happen again.\n- Add a flag to turn it off.",
        ),
    ]);
}

#[test]
fn a_wish_stays_a_wish_and_talk_goes() {
    check(&[
        (
            "The upload hangs with big files. What I want is that it checks the size first. It does like three requests, and, like, the bar never moves.",
            "The upload hangs with big files.\n- What I want is that it checks the size first.\n- It does about 3 requests, and the bar never moves.",
        ),
        (
            "The names have to be there right away. They should be, they should be sorted by last name. What was I going to say. Don't load the pictures. Because they are slow.",
            "The names have to be there right away.\n- They should be sorted by last name.\n- Don't load the pictures. Because they are slow.",
        ),
    ]);
}

#[test]
fn a_list_the_speaker_made_and_another_language_keep_their_words() {
    check(&[
        (
            "One, fix the header. Two, it basically needs three rows. Three, ship it.",
            "1. Fix the header\n2. It needs 3 rows\n3. Ship it",
        ),
        (
            "Der Export ist kaputt. Er vergisst die Notizen. Bitte lass das PDF so, wie es ist, und ändere nichts am Namen der Datei.",
            "Der Export ist kaputt.\n- Er vergisst die Notizen.\n- Bitte lass das PDF so, wie es ist, und ändere nichts am Namen der Datei.",
        ),
    ]);
}

/// The words of `term` stand in a row in `text`, whatever is between them.
fn holds(text: &str, term: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.replace('’', "'")
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (text, term) = (words(text), words(term));
    text.windows(term.len()).any(|run| run == term.as_slice())
}

#[test]
fn the_rules_alone_lose_nothing_of_a_request() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/styles/requests.tsv"
    );
    let set = std::fs::read_to_string(path).unwrap();
    let mut wrong = Vec::new();
    for line in set.lines().filter(|line| line.starts_with('Q')) {
        let cells: Vec<&str> = line.split('\t').collect();
        let text = draft(cells[1]).text();
        let lost = cells[2].split(" | ").filter(|term| !holds(&text, term));
        wrong.extend(lost.map(|term| format!("{} {term:?}", cells[0])));
        // A dictation of more than two sentences is a list.
        let sentences = cells[1].matches(['.', '?']).count();
        if sentences > 4 && !text.contains('\n') {
            wrong.push(format!("{} is no list", cells[0]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const UPLOAD: &str = "The upload fails for about 1 in 5 people. I already tried a longer timeout. It retries 5 times, it should only retry 3 times. Don't touch the login. I think it's the proxy.";
const UPLOAD_BY_RULES: &str = "The upload fails for about 1 in 5 people.\n- I already tried a longer timeout.\n- It retries 5 times, it should only retry 3 times.\n- Don't touch the login.\n- I think it's the proxy.";

#[test]
fn a_model_says_the_lines_and_the_first_one_when_it_keeps_to_what_was_said() {
    let wrote = with_model(
        UPLOAD,
        "Find out why the upload fails for some people.",
        "- The upload fails for about 1 in 5 people.\n- I already tried a longer timeout.\n- It retries 5 times and should only retry 3 times.\n- Don't touch the login.\n- I think it's the proxy.",
    );
    assert!(wrote.used);
    assert_eq!(
        wrote.text,
        "Find out why the upload fails for some people.\n- The upload fails for about 1 in 5 people.\n- I already tried a longer timeout.\n- It retries 5 times and should only retry 3 times.\n- Don't touch the login.\n- I think it's the proxy."
    );
}

#[test]
fn a_first_line_that_is_not_what_was_asked_gives_way_to_the_speakers_own() {
    for lead in [
        // Tried already, ruled out, guessed, never said, and an answer.
        "Try a longer timeout.",
        "Fix the login.",
        "Fix the proxy.",
        "Rewrite the payment service.",
        "The upload works again.",
        "",
    ] {
        let wrote = with_model(UPLOAD, lead, "");
        assert_eq!(wrote.text, UPLOAD_BY_RULES, "{lead}");
    }
    let made = "I've actually made you a new logo. It is in the shared folder. Tell me what you think of it.";
    let wrote = with_model(made, "Make a new logo.", "");
    assert!(!wrote.text.contains("Make a new"), "{}", wrote.text);
}

#[test]
fn a_line_that_says_something_else_gives_way_to_the_speakers_own() {
    let said = "The report page is slow. I want it to check the size first. Maybe the images are the reason. Use the table instead of the list. Keep 30 rows and move 12.";
    let kept = [
        "- The report page is slow.",
        "- I want it to check the size first.",
        "- Maybe the images are the reason.",
        "- Use the table instead of the list.",
        "- Keep 30 rows and move 12.",
    ];
    let rules = draft(said).text();
    for (at, wrong) in [
        (0, "- The report page is slow and ugly."),
        // A wish that became a fact, and a guess that did.
        (1, "- It checks the size first."),
        (2, "- The images are the reason."),
        // Things that changed places.
        (3, "- Use the list instead of the table."),
        (4, "- Keep 12 rows and move 30."),
        (4, "- Keep 30 rows and move 13."),
        (4, "- Keep 30 rows."),
    ] {
        let mut lines = kept;
        lines[at] = wrong;
        let wrote = with_model(said, "", &lines.join("\n"));
        assert_eq!(wrote.text, rules, "{wrong}");
        assert!(wrote.refused.is_some(), "{wrong}");
    }
}

#[test]
fn a_reason_and_a_guess_are_not_lost_beside_another_line() {
    let said = "The card jumps when I drop it. I think that's because we wait for the server. Move it right away and only go back if the server says no. Maybe look at the old version, I think it was fine there.";
    let wrote = with_model(
        said,
        "",
        "- The card jumps when I drop it.\n- Move it right away and only go back if the server says no.\n- Look at the old version, I think it was fine there.",
    );
    assert_eq!(
        wrote.text,
        "The card jumps when I drop it.\n- I think that's because we wait for the server.\n- Move it right away and only go back if the server says no.\n- Maybe look at the old version, I think it was fine there."
    );
}

#[test]
fn a_line_cut_in_two_loses_neither_half() {
    let said = "The table sorts wrong. It sorts the numbers as text, and that's in src/usage.tsx. Add a test for it.";
    let wrote = with_model(
        said,
        "",
        "- The table sorts wrong.\n- It sorts the numbers as text.\n- That's in src/usage.tsx.\n- Add a test for it.",
    );
    assert_eq!(
        wrote.text,
        "The table sorts wrong.\n- It sorts the numbers as text. That's in src/usage.tsx.\n- Add a test for it."
    );
}

#[test]
fn a_line_that_only_repeats_the_first_goes() {
    let said = "I need a script that finds files that are there twice. Print a list. Don't delete anything.";
    let wrote = with_model(
        said,
        "Write a script that finds files that are there twice.",
        "- Write a script that finds files that are there twice.\n- Print a list.\n- Don't delete anything.",
    );
    assert_eq!(
        wrote.text,
        "Write a script that finds files that are there twice.\n- Print a list.\n- Don't delete anything."
    );
}

#[test]
fn a_model_that_answers_late_or_only_in_part_leaves_the_layout() {
    let prompt = draft(UPLOAD);
    let none = prompt.with_answers(true, false, |_| None);
    assert_eq!((none.text.as_str(), none.used), (UPLOAD_BY_RULES, false));
    let asks = prompt.asks(true, false);
    assert!(asks.len() > 2, "{asks:?}");
    let first = asks[0].clone();
    let part = prompt.with_answers(true, false, |ask| {
        (ask == first).then_some("- The upload fails for about 1 in 5 people.\n- I already tried a longer timeout.\n- It retries 5 times and should only retry 3 times.")
    });
    assert!(
        part.text.contains("\n- Don't touch the login."),
        "{}",
        part.text
    );
}

#[test]
fn nobody_is_asked_about_one_line_or_a_question() {
    for said in [
        "Rename the settings page to preferences, and leave the old link in place because the help page uses it.",
        "What does the retry flag do? And is it on by default?",
        "One, fix the header. Two, ship it.",
    ] {
        assert!(draft(said).asks(true, false).is_empty(), "{said}");
    }
}

#[test]
fn what_happens_is_no_order_and_a_question_is_no_request() {
    // "I click" tells what happened, and nothing that never went on can stop.
    for (said, wrong) in [
        (
            "The settings are broken. I click the save button and nothing gets stored. Look into it.",
            "- The settings are broken.\n- Click the save button and nothing gets stored.\n- Look into it.",
        ),
        (
            "The list is long. It loads the photos of every page. Make that quicker.",
            "- The list is long.\n- Stop loading the photos of every page.\n- Make that quicker.",
        ),
    ] {
        assert_eq!(with_model(said, "", wrong).text, draft(said).text());
    }
    let asked = "Did anybody ask for a chart? The numbers go into the table. Keep the totals at the bottom.";
    let wrote = with_model(asked, "Make a chart.", "");
    assert!(!wrote.text.starts_with("Make"), "{}", wrote.text);
    let wanted = "The new icons are too thin. Can we go back to the old ones? Keep the new color.";
    let wrote = with_model(wanted, "Go back to the old icons.", "");
    assert!(
        wrote.text.starts_with("Go back to the old icons.\n- "),
        "{}",
        wrote.text
    );
}
