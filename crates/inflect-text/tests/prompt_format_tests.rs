//! What a dictation in the Prompt mode looks like: a paragraph for a short request, a list for
//! things to do, counted things and steps, and paragraphs for what somebody tells. The words
//! themselves are in `prompt_cleanup_tests.rs`.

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
            "The timer keeps running when I close the lid. Stop it then. When I open it again it should ask me if I want to go on.",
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
fn what_belongs_together_stays_together() {
    check(&[
        // What tells something is paragraphs, one for each thing.
        (
            "So I tried the reading list on the train this morning and I have some thoughts. The, the offline part is really nice. It just works, you don't even notice it. But the search is a mess. You type a title, you hit enter, and it shows you every book by that author instead. That's not what anybody wants. So it should show the exact title first. And then the notes. When you write a long note and you turn the phone, the note is gone. I lost two of them like that, and it made me really angry. Can you find out why that happens and save the note while I'm typing? Oh wait, one more thing, can it remember where I stopped reading?",
            "I tried the reading list on the train this morning and I have some thoughts.\n\nThe offline part is really nice. It just works, you don't even notice it.\n\nBut the search is a mess. You type a title, you hit enter, and it shows you every book by that author instead. That's not what anybody wants. So it should show the exact title first.\n\nThen the notes. When you write a long note and you turn the phone, the note is gone. I lost 2 of them like that, and it made me really angry. Find out why that happens and save the note while I'm typing.\n\nCan it remember where I stopped reading?",
        ),
        // Things to do are a list, and each keeps what was said about it.
        (
            "Fix the header on the landing page. Make the save button bigger. It's hard to hit on a phone. Remove the old banner. Rename the tab to Billing.",
            "Fix the header on the landing page.\n- Make the save button bigger. It's hard to hit on a phone.\n- Remove the old banner.\n- Rename the tab to Billing.",
        ),
        (
            "The links don't work on a phone. I tap on them and nothing happens. So can you fix that?",
            "The links don't work on a phone. I tap on them and nothing happens. So fix that.",
        ),
        // What is about all of them stands by itself.
        (
            "Three things. The date on the invoice is the day it was made and not the day it was sent. The file is huge, like four megabytes for one page. The email has no subject. Fix all of them and send me a picture.",
            "3 things:\n- The date on the invoice is the day it was made and not the day it was sent.\n- The file is huge, like 4 megabytes for one page.\n- The email has no subject.\n\nFix all of them and send me a picture.",
        ),
        // Steps in the middle of a longer dictation.
        (
            "We need to talk about the backup. It stopped for some people last week and nobody noticed until they lost a file. From what I can see the disk is full and nobody gets a message. That's really bad. I want two things. First, delete the backups that are older than a month. Second, if a backup fails, show a message in the app. Do the first one today, the second one can wait.",
            "We need to talk about the backup. It stopped for some people last week and nobody noticed until they lost a file. From what I can see the disk is full and nobody gets a message. That's really bad.\n\nI want two things:\n1. Delete the backups that are older than a month.\n2. If a backup fails, show a message in the app.\n\nDo the first one today, the second one can wait.",
        ),
        // The cancel button is not the save button.
        (
            "The settings form needs some work before we ship it next week. The save button is too small on every phone I tried. The cancel button should be gray instead of red, like in the other forms. The labels need more space.",
            "The settings form needs some work before we ship it next week.\n- The save button is too small on every phone I tried.\n- The cancel button should be gray instead of red, like in the other forms.\n- The labels need more space.",
        ),
    ]);
}

#[test]
fn what_somebody_tells_is_paragraphs_and_the_order_comes_after_it() {
    check(&[
        (
            "So I took the new scanner to the market on Saturday, and, um, the good news is that it reads the small labels now. The bad news is that it turns itself off when I put it down, and that only happens on battery. When it's plugged in, it's fine. So can you find out what's different on battery? Don't change anything yet, I only want to know why.",
            "I took the new scanner to the market on Saturday, and the good news is that it reads the small labels now. The bad news is that it turns itself off when I put it down, and that only happens on battery. When it's plugged in, it's fine.\n\nFind out what's different on battery. Don't change anything yet, I only want to know why.",
        ),
        // What is said against an idea keeps its "but" and its place, and a long sentence is not
        // cut in two where no list needs it.
        (
            "The choir gets the whole folder by mail every month, and that costs us a lot of stamps. My idea was to send only the new songs. But then we need to know who has which songs, and what happens when somebody joins in the middle of the year? I guess then they need the whole folder. Can you write that down as a plan, one page?",
            "The choir gets the whole folder by mail every month, and that costs us a lot of stamps. My idea was to send only the new songs. But then we need to know who has which songs, and what happens when somebody joins in the middle of the year? I guess then they need the whole folder.\n\nWrite that down as a plan, one page.",
        ),
        // Nothing moves to the top.
        (
            "I like the new poster, but the letters are too close to each other. Red and pink, I can't tell them apart. The date is at the bottom, and it should be at the top. The map covers half of the picture. So put it on the back. And about the paper, take the thick one, except for the ones we hang outside, those get wet.",
            "I like the new poster, but the letters are too close to each other.\n- Red and pink, I can't tell them apart.\n- The date is at the bottom, and it should be at the top.\n- The map covers half of the picture. So put it on the back.\n- About the paper, take the thick one, except for the ones we hang outside, those get wet.",
        ),
        // A question about all of it, and a limit on the job.
        (
            "I don't want you to plan the whole trip. I just want the train times for the way back. That's all. No hotels, no museums, no restaurants.",
            "I don't want you to plan the whole trip. I just want the train times for the way back. That's all. No hotels, no museums, no restaurants.",
        ),
        (
            "Look at the notes, and if it's the oven, then wait ten minutes before you put the bread in, and don't bake at all if the light stays red.",
            "Look at the notes, and if it's the oven, then wait 10 minutes before you put the bread in, and don't bake at all if the light stays red.",
        ),
    ]);
}

#[test]
fn counted_things_are_a_list_and_what_comes_after_them_is_not() {
    check(&[
        (
            "Okay, so I have two problems. The first one is that the bell rings twice when somebody opens the gate. I think it's the cable, but I haven't checked. The second one is that the light in the hall goes off too early. The first one is more important, because it wakes the baby. The second one can wait.",
            "2 problems:\n- The first one is that the bell rings twice when somebody opens the gate. I think it's the cable, but I haven't checked.\n- The second one is that the light in the hall goes off too early.\n\nThe first one is more important, because it wakes the baby. The second one can wait.",
        ),
        (
            "The menu looks good. Two changes though. I don't want nuts in the salad, because my sister can't eat them. And the soup should come before the fish. Otherwise go ahead, and send me the bill.",
            "The menu looks good. 2 changes though:\n- I don't want nuts in the salad, because my sister can't eat them.\n- The soup should come before the fish.\n\nOtherwise go ahead, and send me the bill.",
        ),
        (
            "Can you make the sign bigger? And the same for the one at the back door. One more thing, the lamp above it is broken. One more thing, the paint on the fence is wet, so put up a note. And one more thing, don't start before I'm there.",
            "- Make the sign bigger. The same for the one at the back door.\n- The lamp above it is broken.\n- The paint on the fence is wet, so put up a note.\n- Don't start before I'm there.",
        ),
        (
            "There are three boxes in the cellar: the open ones, the ones with tape, and the old ones. The open ones should go to the kitchen. The ones with tape should go to my brother. The old ones can stay, but they need a label.",
            "There are 3 boxes in the cellar: the open ones, the ones with tape, and the old ones.\n- The open ones should go to the kitchen.\n- The ones with tape should go to my brother.\n- The old ones can stay, but they need a label.",
        ),
    ]);
}

#[test]
fn a_step_keeps_what_was_said_about_it() {
    check(&[
        (
            "I need you to do the following. Check that every plant has a label. If one doesn't, write one, but not for the herbs. Then check the soil. It has to be wet. The cactus is always dry, I know that, so skip it. Then check that the windows are closed. The one in the attic doesn't count.",
            "Do the following:\n1. Check that every plant has a label. If one doesn't, write one, but not for the herbs.\n2. Check the soil. It has to be wet. The cactus is always dry, I know that, so skip it.\n3. Check that the windows are closed. The one in the attic doesn't count.",
        ),
        (
            "Let's do this step by step. Start by emptying the shelf. Then wipe it with a dry cloth. After that, put the books back, and if they fit, order them by color. Don't throw anything away until I've looked at it.",
            "Let's do this step by step:\n1. Start by emptying the shelf.\n2. Wipe it with a dry cloth.\n3. After that, put the books back, and if they fit, order them by color.\n\nDon't throw anything away until I've looked at it.",
        ),
        (
            "Do this in this order. First measure the wall. Then check that the old color is dry. And only if that's fine, open the paint. And then send me the bill.",
            "Do this in this order:\n1. Measure the wall.\n2. Check that the old color is dry.\n3. Only if that's fine, open the paint.\n4. Send me the bill.",
        ),
        // Whether that is the order is what the speaker asks.
        (
            "Mix the flour with the water, then add the yeast, then add the salt, right? Or does the salt go in first? And, um, how long does it rest?",
            "Mix the flour with the water, then add the yeast, then add the salt, right? Or does the salt go in first? How long does it rest?",
        ),
    ]);
}

#[test]
fn each_point_holds_what_belongs_to_it() {
    check(&[
        // "It" is the ad and not the number, and the rain is no part of the bags.
        (
            "Write an ad for a used bike. It's a red one with 21 gears. The number to call is 555 0199. Don't make it sound like a shop. No price, please, people should ask. I'm in the office until four.",
            "Write an ad for a used bike. It's a red one with 21 gears.\n- The number to call is 555 0199.\n- Don't make it sound like a shop.\n- No price, people should ask.\n- I'm in the office until four.",
        ),
        (
            "Make a list for the picnic. We bring no glass, so only paper cups. It might rain in the afternoon. I'm good at salads. I'm bad at cakes. We have about two hours to prepare it all. I need a plan B for the weather. I mean, a real one, not just an umbrella.",
            "Make a list for the picnic.\n- We bring no glass, so only paper cups.\n- It might rain in the afternoon.\n- I'm good at salads. I'm bad at cakes.\n- We have about 2 hours to prepare it all.\n- I need a plan B for the weather. A real one, not just an umbrella.",
        ),
        // An answer to one's own question is an opinion and stays with it.
        (
            "The club has to work without a boss. That means that everybody can open the door, that everybody pays the same, and that nobody decides alone about more than fifty euros. What should happen when two people want the room on the same day? I'd say ask both and look for another day. Don't share it. Sharing a room has never gone well for us.",
            "The club has to work without a boss. That means that everybody can open the door, that everybody pays the same, and that nobody decides alone about more than 50 euros.\n\nWhat should happen when 2 people want the room on the same day? I'd say ask both and look for another day. Don't share it. Sharing a room has never gone well for us.",
        ),
    ]);
}

#[test]
fn a_greeting_goes_whole_and_talk_is_not_cut_in_the_middle() {
    check(&[
        (
            "Hello, good morning. I hope you're doing well. I wanted to ask if you could maybe help me with a letter to my dentist.",
            "Help me with a letter to my dentist.",
        ),
        (
            "Hey, good morning. Can you have a look at the heating from last night?",
            "Have a look at the heating from last night.",
        ),
        (
            "Okay, so let me think out loud here. We have two gardens and a hose.",
            "Let me think out loud here. We have 2 gardens and a hose.",
        ),
        (
            "Use the thing with the, um, what's it called, the paper filter. For the coffee.",
            "Use the thing with the paper filter. For the coffee.",
        ),
        (
            "Okay. Step one, find the key. Step two, open every window.",
            "1. Find the key\n2. Open every window",
        ),
    ]);
}

#[test]
fn a_topic_alone_is_no_first_line() {
    check(&[
        (
            "Yeah, so the calendar. The week should start on Monday. And show the birthdays.",
            "The calendar:\n- The week should start on Monday.\n- Show the birthdays.",
        ),
        (
            "This one's about the backup. Keep it for 30 days. Send a message when it fails.",
            "The backup:\n- Keep it for 30 days.\n- Send a message when it fails.",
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
            "1. Run the migration on staging.\n2. Check the row counts.\n3. Run it on production.\n\nDon't touch the old table.",
        ),
        (
            "I want to get rid of the old logger. So first find every call, then replace it, then delete the file, and at the end run the linter.",
            "I want to get rid of the old logger:\n1. Find every call.\n2. Replace it.\n3. Delete the file.\n4. At the end run the linter.",
        ),
        // What happened is no list of steps.
        (
            "The test fails, then it passes, then it fails again. Find out why. Don't add a retry.",
            "The test fails, then it passes, then it fails again. Find out why. Don't add a retry.",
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
            "Rename it only in the API folder.",
        ),
        (
            "The button does nothing, no error, no message. Find out why.",
            "The button does nothing, no error, no message. Find out why.",
        ),
    ]);
}

#[test]
fn a_correction_in_doubt_keeps_every_word() {
    check(&[
        (
            "I work on Monday, on Tuesday and, sorry, on Friday too.",
            "I work on Monday, on Tuesday and, sorry, on Friday too.",
        ),
        (
            "Send it by email, no, just in the app. And log it. Don't add a setting.",
            "Send it by email, no, just in the app. Log it. Don't add a setting.",
        ),
        // The color was not taken back with the place.
        (
            "I want the export button in blue on the right. No, put it in the menu.",
            "I want the export button in blue on the right. No, put it in the menu.",
        ),
        (
            "Don't rename it everywhere, no, only in the docs.",
            "Don't rename it everywhere, no, only in the docs.",
        ),
    ]);
}

#[test]
fn code_labels_and_commands_stand_as_the_other_steps_wrote_them() {
    check(&[
        (
            "So npm install fails on my machine. Can you look at package dot json? And don't touch the lock file.",
            "npm install fails on my machine. Look at package.json. Don't touch the lock file.",
        ),
        (
            "First, um, git pull, then npm run build, and then open localhost colon three thousand.",
            "1. git pull.\n2. npm run build.\n3. Open localhost:3000.",
        ),
        // What is in quotes is a label and no "please" to anybody.
        (
            "The error says, quote, please try again, end quote. Change that. Can you make it say, quote, could you try later, end quote.",
            "The error says \"please try again\". Change that. Make it say \"could you try later\".",
        ),
        (
            "Git push dash dash force with lease.",
            "git push --force-with-lease",
        ),
    ]);
}

/// Every path, option, name in code, figure and command the other steps wrote is in the prompt.
#[test]
fn no_code_is_lost_or_changed_on_the_way_into_the_lines() {
    let set = |name: &str| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
        std::fs::read_to_string(format!("{root}{name}")).unwrap()
    };
    let around = "The page is slow today. Look at the second one first.";
    let mut wrong = Vec::new();
    let mut count = 0;
    for (name, column) in [("spoken-code/open.tsv", 1), ("formatting/digits.tsv", 2)] {
        let set = set(name);
        for line in set.lines().filter(|line| !line.starts_with('#')).skip(1) {
            let Some(said) = line.split('\t').nth(column) else {
                continue;
            };
            // Alone, and as one of several lines.
            for said in [said.to_owned(), format!("{} {around}", said.trim_end())] {
                let draft = draft(&said);
                let (words, text) = (draft.words(), draft.text());
                let tokens = |text: &str| -> Vec<String> {
                    text.split_whitespace()
                        .map(|word| word.trim_matches(['.', ',', '?', '!', '(', ')', ':', '"']))
                        .filter(|word| {
                            word.contains(|c: char| c.is_ascii_digit() || "/_@.\\=".contains(c))
                                || word.starts_with("--")
                                || word.chars().skip(1).any(char::is_uppercase)
                        })
                        .map(str::to_owned)
                        .collect()
                };
                let wrote = tokens(&text);
                count += 1;
                for token in tokens(words) {
                    // The number of an item is written again by the layout.
                    if !wrote.contains(&token) && !text.contains(&format!("{token}. ")) {
                        wrong.push(format!("{token} of {words:?}\n{text}"));
                    }
                }
            }
        }
    }
    assert!(count > 400, "{count}");
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn nothing_that_was_meant_goes_for_the_sake_of_the_layout() {
    check(&[
        // Three things, and an answer to one's own question.
        (
            "The button, the button label and the icon should be blue. Leave the rest alone. Test it on a phone.",
            "The button, the button label and the icon should be blue. Leave the rest alone. Test it on a phone.",
        ),
        (
            "Do we need the cache? Yes. Then keep it. But make it smaller. Not sure how much.",
            "Do we need the cache? Yes. Then keep it. But make it smaller. Not sure how much.",
        ),
        (
            "Is it the proxy? I don't know. Check the logs. Don't restart anything.",
            "Is it the proxy? I don't know. Check the logs. Don't restart anything.",
        ),
        // Questions stay questions.
        (
            "Can we delete the old export folder?",
            "Can we delete the old export folder?",
        ),
        (
            "Can we move the button without breaking the grid?",
            "Can we move the button without breaking the grid?",
        ),
        (
            "The login. Why does it fail? Is it the proxy?",
            "The login: why does it fail? Is it the proxy?",
        ),
        (
            "We ship on Monday, not Friday, right?",
            "We ship on Monday, not Friday, right?",
        ),
        (
            "Write a slogan for a bakery. I need three ideas. Make them short. No puns.",
            "Write a slogan for a bakery. I need 3 ideas. Make them short. No puns.",
        ),
        (
            "I need a test user for staging. Give it admin rights. Call it demo.",
            "I need a test user for staging. Give it admin rights. Call it demo.",
        ),
        // Two orders about one thing are no double.
        (
            "Scroll the list up. Scroll the list down. See if it jumps.",
            "Scroll the list up. Scroll the list down. See if it jumps.",
        ),
        (
            "Use the cache. Clear the cache on logout. Keep the timeout.",
            "Use the cache. Clear the cache on logout. Keep the timeout.",
        ),
        // How sure, how much and when.
        (
            "The plans are basically the same, but the second one is kind of slow. The moment I log in, it crashes. Find out why.",
            "The plans are basically the same, but the second one is kind of slow. The moment I log in, it crashes. Find out why.",
        ),
        (
            "The list was, I don't know, eight pages long. Cut it down. Keep the first page.",
            "The list was, I don't know, 8 pages long. Cut it down. Keep the first page.",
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
            "The status page is too quiet. It should check the server every minute. Show the time of the last check.",
        ),
        (
            "The print view is empty in some browsers. Try it with Chrome and Firefox, um, Firefox is always the slow one. Leave the margins alone.",
            "The print view is empty in some browsers. Try it with Chrome and Firefox, Firefox is always the slow one. Leave the margins alone.",
        ),
        // Praise is no request, and neither is what was added at the end.
        (
            "I really like the new footer. One thing though, the links are too close together. Give them more room.",
            "I really like the new footer. The links are too close together. Give them more room.",
        ),
        (
            "We have this job that sends the reports, and last week it sent them to people who had left the company months ago. That can't happen again. Also add a flag to turn it off.",
            "We have this job that sends the reports, and last week it sent them to people who had left the company months ago. That can't happen again. Add a flag to turn it off.",
        ),
    ]);
}

#[test]
fn a_wish_stays_a_wish_and_talk_goes() {
    check(&[
        (
            "The upload hangs with big files. What I want is that it checks the size first. It does like three requests, and, like, the bar never moves.",
            "The upload hangs with big files. What I want is that it checks the size first. It does about 3 requests, and the bar never moves.",
        ),
        (
            "The names have to be there right away. They should be, they should be sorted by last name. What was I going to say. Don't load the pictures. Because they are slow.",
            "The names have to be there right away. They should be sorted by last name. Don't load the pictures. Because they are slow.",
        ),
    ]);
}

#[test]
fn a_list_the_speaker_made_and_another_language_keep_their_words() {
    check(&[
        (
            "One, fix the header. Two, um, it needs like, it needs three rows. Three, ship it.",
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
        // Nobody reads a long dictation as one block.
        if text.split_whitespace().count() > 75 && !text.contains('\n') {
            wrong.push(format!("{} is one block", cells[0]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const UPLOAD: &str = "The upload fails for about 1 in 5 people. I already tried a longer timeout. It retries 5 times, it should only retry 3 times. Don't touch the login. I think it's the proxy.";
const UPLOAD_BY_RULES: &str = "The upload fails for about 1 in 5 people. I already tried a longer timeout. It retries 5 times, it should only retry 3 times. Don't touch the login. I think it's the proxy.";

#[test]
fn a_model_says_the_lines_and_the_first_one_when_it_keeps_to_what_was_said() {
    let said = "The upload fails for about 1 in 5 people. I already tried a longer timeout. It retries 5 times, it should only retry 3 times. Don't touch the login. Find out why it fails.";
    let wrote = with_model(
        said,
        "Find out why the upload fails.",
        "- The upload fails for about 1 in 5 people.\n- I already tried a longer timeout.\n- It retries 5 times and should only retry 3 times.\n- Don't touch the login.",
    );
    assert!(wrote.used);
    // The first line names what the last one points at, which the speaker did not say.
    assert_eq!(
        wrote.text,
        "Find out why the upload fails.\n- The upload fails for about 1 in 5 people.\n- I already tried a longer timeout.\n- It retries 5 times and should only retry 3 times.\n- Don't touch the login.\n- Find out why it fails."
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
    let check = "The report page is slow. It loads every row at once. Check if the export still works. Don't touch the filter.";
    let wrote = with_model(check, "Fix the report page and the export.", "");
    assert_eq!(wrote.text, draft(check).text());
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
fn a_suggestion_a_wish_and_every_word_stay_what_they_were() {
    let said = "People type a number and get nothing, because we only search by name. What if we ask for the camera first, and then for the photos. Delete the old exports folder beside the build output when the nightly job has finished.";
    let kept = [
        "- People type a number and get nothing, because we only search by name.",
        "- What if we ask for the camera first, and then for the photos.",
        "- Delete the old exports folder beside the build output when the nightly job has finished.",
    ];
    let rules = draft(said).text();
    for (at, wrong) in [
        (
            0,
            "- People type a number and get nothing, because we only search by name. I want to change the search by name.",
        ),
        (1, "- Ask for the camera first, and then for the photos."),
        (
            2,
            "- Delete the exports folder beside the build output when the nightly job has finished.",
        ),
    ] {
        let mut lines = kept;
        lines[at] = wrong;
        let wrote = with_model(said, "", &lines.join("\n"));
        assert_eq!(wrote.text, rules, "{wrong}");
    }
    let page = "Let's do the pricing page. It should have 3 plans. Show the yearly price too. Team is the one that stands out.";
    let wrote = with_model(page, "Fix the pricing page.", "");
    assert!(wrote.text.starts_with("Let's do the pricing page. It"));
}

#[test]
fn a_model_writes_no_code_another_way() {
    let said = "The build breaks in src/routes.ts since yesterday. Run git rebase -i first. Call the class DateRangePicker. Run the tests with --release. The label says \"please try again\".";
    let kept = [
        "- The build breaks in src/routes.ts since yesterday.",
        "- Run git rebase -i first.",
        "- Call the class DateRangePicker.",
        "- Run the tests with --release.",
        "- The label says \"please try again\".",
    ];
    let rules = draft(said).text();
    let same = with_model(said, "", &kept.join("\n"));
    assert!(same.used);
    assert_eq!(same.text, rules);
    for (at, wrong) in [
        (0, "- The build breaks in src/route.ts since yesterday."),
        (0, "- The build breaks in routes.ts since yesterday."),
        (1, "- Run git rebase first."),
        (1, "- Rebase with git -i first."),
        (2, "- Call the class Daterangepicker."),
        (3, "- Run the tests with release."),
        (4, "- The label says \"try again\"."),
        (4, "- The label says please."),
    ] {
        let mut lines = kept;
        lines[at] = wrong;
        let wrote = with_model(said, "", &lines.join("\n"));
        assert_eq!(wrote.text, rules, "{wrong}");
    }
    let lead = with_model(said, "Fix the build in src/route.ts.", "");
    assert_eq!(lead.text, rules);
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
        "The card jumps when I drop it. I think that's because we wait for the server. Move it right away and only go back if the server says no. Maybe look at the old version, I think it was fine there."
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
        "The table sorts wrong. It sorts the numbers as text. That's in src/usage.tsx. Add a test for it."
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
        "I need a script that finds files that are there twice. Print a list. Don't delete anything."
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
        part.text.contains("Don't touch the login."),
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

#[test]
fn lines_that_lean_on_each_other_stay_together() {
    check(&[
        (
            "Can you round the corners? Not all of them. Only the outer ones.",
            "Round the corners. Not all of them. Only the outer ones.",
        ),
        (
            "With the drawer closed, the map should fill the window. With it open, keep the map at half. And the zoom has to stay the same.",
            "With the drawer closed, the map should fill the window. With it open, keep the map at half. The zoom has to stay the same.",
        ),
        (
            "Dr. Hansen gets the first copy. Mrs. Ito gets the second one. Print both of them on Monday.",
            "Dr. Hansen gets the first copy. Mrs. Ito gets the second one. Print both of them on Monday.",
        ),
        // Which of the two holds is in the word "actually".
        (
            "Make the menu wider. Actually, leave the menu alone and make the text smaller.",
            "Make the menu wider. Actually, leave the menu alone and make the text smaller.",
        ),
    ]);
}

#[test]
fn the_first_line_is_what_the_request_is_about() {
    check(&[
        (
            "The comments feature. People can't delete their own comments. Add a button for that.",
            "The comments feature:\n- People can't delete their own comments.\n- Add a button for that.",
        ),
        (
            "I'm on the train so the line is bad. Rename the folder to archive. Keep the old name in the docs.",
            "I'm on the train so the line is bad. Rename the folder to archive. Keep the old name in the docs.",
        ),
        (
            "Okay, next. When I scroll fast the pictures flicker. They are loaded too late. Load them earlier.",
            "When I scroll fast the pictures flicker. They are loaded too late. Load them earlier.",
        ),
        (
            "Okay so here's what I'm thinking. People open the app and see an empty list. Show them an example. They can delete it.",
            "People open the app and see an empty list. Show them an example. They can delete it.",
        ),
    ]);
}

/// Every sentence of these stands in the prompt, whatever its layout.
fn keeps(dictations: &[&str]) {
    let plain = |text: &str| -> String {
        let text = text.replace("\n- ", " ").replace("\n\n", " ");
        format!(" {} ", text.trim_start_matches("- "))
    };
    let wrong: Vec<String> = dictations
        .iter()
        .filter_map(|said| {
            let got = draft(said).text();
            (plain(&got) != plain(said)).then(|| format!("said: {said}\n--- got\n{got}\n"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_sentence_with_a_word_more_is_another_sentence() {
    keeps(&[
        // An exception, a condition, a limit, a place, a number, a time, a describing word.
        "Delete the old users. Don't delete the old users that still pay. Send me a list of who was deleted.",
        "Notify me when a payment fails. Don't notify me when a payment fails for a test account. Everything else goes to the finance channel, not to me.",
        "Show the total. Show the total without tax. Show the tax. Send me a picture of both pages, so I can compare them with the old design before Monday.",
        "Test the payment. Test the payment with an expired card. Test the refund. Write down what you see on the screen each time, and send me the notes.",
        "The shop is closed. The shop is closed on Mondays. If you need bread, go to the one behind the station, they are open every day until late at night.",
        "It works. It works on my phone. On the laptop it hangs, and I have no idea why. Have a look at it before the weekend starts and we all leave for the lake.",
        "Pack the tent. Pack the small tent. Pack the food, and don't forget the thing for the coffee like last time, that was really bad for all of us.",
        "Paint the fence. Paint the fence white. The gate stays green. If there is some paint left, do the bench too, but only if it doesn't rain on Friday.",
        "Call Anna. Call Anna's mother. Call the school and tell them that nobody is coming on Friday, because we are all at the wedding in the mountains.",
        // What is done twice.
        "Turn left at the church. Go straight for a while. Turn left at the school. Go straight for a while. The house is the one with the green door and the big trees.",
        "Save the file. Close the app and wait for a minute or so. Open it again. Save the file. Tell me if the date on the file changed or if it stayed the same.",
    ]);
    // Said again right away in the same words.
    check(&[(
        "Send the list to Anna. Send the list to Anna. Write a short note to the others that the date moved to the last Friday in March, and that the place is still the same.",
        "Send the list to Anna. Write a short note to the others that the date moved to the last Friday in March, and that the place is still the same.",
    )]);
    // A model's first line that says more takes nothing away from the others.
    let said = "The payment page is new. Test the payment. Test the payment with an expired card. Don't touch the login.";
    let wrote = with_model(
        said,
        "Test the payment with an expired card.",
        "- The payment page is new.\n- Test the payment.\n- Test the payment with an expired card.\n- Don't touch the login.",
    );
    assert!(
        wrote.text.contains("Test the payment. ") || wrote.text.contains("Test the payment.\n"),
        "{}",
        wrote.text
    );
}

#[test]
fn an_answer_stays_wherever_it_stands() {
    keeps(&[
        "You asked if you should delete the backup. Yes. But first make a new one.",
        "Mia asked whether she can bring a friend. Yes. Leo asked too. No.",
        "You wanted to know whether I eat meat. Yes, but no pork.",
        "You asked about the color. Yeah, blue is fine.",
        "About the second question. Yes.",
        "Right, left, then right again.",
        "Is it the left one or the right one? Right.",
        "Which floor is it? Third.",
        "When should we start? Now, not tomorrow.",
        "Leo wants to borrow the car. Okay, but only until noon.",
        "Leo wants to borrow the car. Okay. He has to fill it up.",
        "He asked tea or coffee. Both. She asked too. Neither.",
        "What should the sign say? Hello.",
        "Is that all? That's it.",
        "How did it go? Well.",
        "What else did he say? I didn't hear all of it.",
    ]);
    check(&[(
        "Yeah, so the login page is slow.",
        "The login page is slow.",
    )]);
}

#[test]
fn words_that_only_look_like_a_lead_in_stay() {
    keeps(&[
        "OK and Cancel are swapped. Fix that.",
        "The first thing is broken.",
        "One thing is clear. We need more chairs.",
        "By the way he looked at me, I knew it was over.",
        "You know what he said? He said no.",
        "So few people came that we cancelled it.",
        "It was hot. Then we swam.",
        "I like it. So does my sister.",
        "It's a trowel. Also called a spatula.",
        "It flickers sometimes. Like when I scroll fast.",
        "Second, third and last place get nothing.",
        "Like, share, and subscribe.",
        "Oh no, the milk is gone.",
        "This works, this works, this doesn't.",
        "Would you use it?",
        "The driver said sorry. The driver said sorry, but he gave no number. I have a photo of his plate. I have a photo of my car too. The damage is not small, and I want them to pay all of it, not half.",
        // Whole sentences.
        "This is the first text. This is too long. The other text is fine.",
        "This is too long. Make it shorter.",
        "I hope Leo gets well.",
        "The blue one with the scratch. That's it. Bring that one.",
        // A sentence that leans on a long one before it.
        "We went to the market on Saturday with the whole family and the dogs of my neighbor because it was sunny, and the kids want to go there again next week. Not all of them. The small dog hated it and I had to carry it the whole way back to the car.",
    ]);
}

/// The second part of a long sentence takes in what is said of it next.
#[test]
fn a_correction_of_a_long_sentence_is_not_lost() {
    let said = "We should move the desk because the light from the window is bad for the screen and I get a headache after an hour of work, and we should rename the room everywhere. No, only in the calendar. The chair can stay, but it needs new wheels, the old ones make marks on the floor.";
    let text = draft(said).text();
    assert!(text.contains("only in the calendar"), "{text}");
    assert!(!text.contains("everywhere"), "{text}");
}

#[test]
fn a_name_said_before_its_sentence_is_not_joined_to_it() {
    keeps(&[
        "The only problem, it crashes when I close the lid.",
        "My worry, it won't be ready by Friday.",
        "The plan, they come early and we eat late.",
        "My sister, it's her birthday.",
        "The header, it's too big.",
    ]);
}

#[test]
fn a_question_that_is_answered_either_way_stays_one() {
    keeps(&[
        "Can you add another user to the same team? Or is that not possible?",
        "Can we move the meeting to Friday? If not, I'll skip it.",
        "Can you delete a branch that has been merged?",
        "Can you close the account? Is that possible?",
        "He asked me, can you send the file?",
        "Can we move it, yes. Can we cancel it, no.",
    ]);
    check(&[
        (
            "Can you rename the folder? If it fails, try again.",
            "Rename the folder. If it fails, try again.",
        ),
        (
            "Can you write a script that renames files?",
            "Write a script that renames files.",
        ),
        ("Can you rename the file, please?", "Rename the file."),
    ]);
}

#[test]
fn a_word_that_says_something_is_no_talk() {
    keeps(&[
        "It is like flying a kite.",
        "He never says please.",
        "We want to please the customer.",
        "The film we saw, what was it called, find it for me.",
        "Step left, step left, step right.",
        "Check if Bora Bora is open in May.",
        "He should be, you should be too.",
        "I need a tool to cut tiles.",
        "I'm looking at a flat and it has a garden.",
        "Call it blue. Not blue, sky blue.",
        "I asked every child. No, every child is fine.",
        "I want the lamp on the desk when guests come. No, put it in the hall.",
    ]);
    check(&[
        (
            "The, um, what's it called, the drill is broken.",
            "The drill is broken.",
        ),
        (
            "The book on the, how do you say, on the shelf is mine.",
            "The book on the shelf is mine.",
        ),
    ]);
}

#[test]
fn two_lines_about_the_same_things_both_stay() {
    let said = "Between the header and the list there is too much space. Between the rows it's okay. Make the first one smaller.";
    assert!(draft(said).text().contains("Between the rows it's okay."));
}

#[test]
fn a_first_line_never_says_more_or_less_than_was_asked() {
    for (said, wrong) in [
        // What the speaker weighs is no order.
        (
            "The scanner is broken. We could buy one that costs 80 a month. Or we build a small one. What do you think?",
            "Buy one that costs 80 a month.",
        ),
        (
            "The new table is empty for some people. Is that a mistake or on purpose? The old one has 30 rows.",
            "Find out if the new table is a mistake or on purpose.",
        ),
        (
            "The voucher field is empty after I go back. The button says pay now when the amount is zero. It should say finish order.",
            "Find out why the voucher field is empty and the button says pay now.",
        ),
        (
            "The names look fine in the app. In the export they are broken. It's probably the encoding. Look into it.",
            "The app looks fine, but it's probably the encoding.",
        ),
    ] {
        let wrote = with_model(said, wrong, "");
        assert_eq!(wrote.text, draft(said).text(), "{wrong}");
    }
}

#[test]
fn a_line_never_turns_who_does_what() {
    for (said, wrong) in [
        (
            "The reset is next. When somebody types a wrong code we say this code doesn't exist. We should always say the same thing.",
            "- The reset is next.\n- When somebody types a wrong code, say this code doesn't exist.\n- We should always say the same thing.",
        ),
        (
            "Run the checks first. If they pass I'll tell you and then you can upload it. Keep the old build.",
            "- Run the checks first.\n- If they pass, tell me and then upload it.\n- Keep the old build.",
        ),
        (
            "The logo looks lost. The logo should go to the start page when I click it. Keep the color.",
            "- The logo looks lost.\n- Move the logo to the start page when I click it.\n- Keep the color.",
        ),
    ] {
        assert_eq!(
            with_model(said, "", wrong).text,
            draft(said).text(),
            "{wrong}"
        );
    }
    // A permission is not lost beside a first line with the same words.
    let said = "People open the app and see an empty list. Let's show them an example project the first time. They can delete it. It should have 2 tasks.";
    let wrote = with_model(
        said,
        "Show an example project the first time people open the app.",
        "- People open the app and see an empty list.\n- Show an example project the first time, they can delete it.\n- It should have 2 tasks.",
    );
    assert!(wrote.text.contains("can delete it"), "{}", wrote.text);
}

/// Somebody who thinks out loud says "a few notes" and tells them. A line for each sentence made
/// "Okay?" a point of its own.
#[test]
fn a_few_notes_that_are_told_are_paragraphs() {
    let said = "So I have a few notes. I see this old menu, new menu thing. First off there should \
        never be a front page where it's just a photo and there's nothing else on it for people \
        to read or to click. Okay? That's really bad. I'd want a big title, some small text, a \
        button, and maybe a form for a table on the right, so people know where they are and what \
        they can do there. Either there's a photo beside the title or there's one behind it, \
        okay? On a phone, obviously, it depends. Right? Then, yeah. The menu on the phone should \
        be three lines that turn into a cross. You know what I mean?";
    let got = draft(said).text();
    assert!(!got.contains("\n- "), "{got}");
    assert!(got.contains("it depends. Right?"), "{got}");
    assert!(
        got.contains("on it for people to read or to click. Okay? That's"),
        "{got}"
    );
    for talk in ["yeah", "You know what I mean"] {
        assert!(!got.contains(talk), "{got}");
    }
}

#[test]
fn a_few_short_things_are_still_a_list() {
    check(&[(
        "I have a few bugs. The login is slow. The header is cut off. The export button does \
         nothing.",
        "A few bugs:\n- The login is slow.\n- The header is cut off.\n- The export button does \
         nothing.",
    )]);
}

#[test]
fn a_question_that_only_wants_a_nod_is_no_point() {
    let got = draft(
        "Fix the login page. Okay? Then make the header smaller. Move the logo to the \
        left. Right? Add a link to the help page and test it on a phone.",
    )
    .text();
    assert!(
        !got.contains("- Okay?") && !got.contains("- Right?"),
        "{got}"
    );
}
