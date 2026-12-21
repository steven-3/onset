use inflect_core::ModeKind;
use inflect_text::{AcceptanceDecision, Formatting, RejectReason, check_model_output};

fn check(raw: &str, edit: &str) -> AcceptanceDecision {
    check_model_output(raw, edit, &ModeKind::Prompt, Formatting::Plain)
}

#[test]
fn a_prompt_edit_may_cut_greetings_hedges_and_the_frame_around_an_ask() {
    let cases: &[(&str, &str)] = &[
        (
            "Hey, I was wondering if you could maybe add a dark mode toggle to the settings page.",
            "Add a dark mode toggle to the settings page.",
        ),
        (
            "Okay so basically the export is slow. Can you add an index on created at?",
            "The export is slow. Add an index on created at.",
        ),
        (
            "So I need two things. Make the reset link expire after 1 hour, and send an email when the password changes.",
            "- Make the reset link expire after 1 hour.\n- Send an email when the password changes.",
        ),
        (
            "Okay, so first, run the linter. Then run the tests.",
            "Run the linter. Then run the tests.",
        ),
    ];
    for (raw, edit) in cases {
        assert_eq!(
            check(raw, edit),
            AcceptanceDecision::Accept((*edit).to_owned()),
            "{raw}"
        );
    }
}

#[test]
fn a_prompt_edit_keeps_every_requirement_name_number_negation_and_qualifier() {
    let cases: &[(&str, &str, RejectReason)] = &[
        (
            "Can you check the bundle size? I think we're shipping all of lodash. Import only the functions we use.",
            "Check the bundle size. Import only the functions we use.",
            RejectReason::DroppedContent,
        ),
        (
            "I need the export to support XLSX, not just CSV.",
            "The export should support XLSX.",
            RejectReason::DroppedName,
        ),
        (
            "Optimize the image pipeline. It takes 40 seconds per batch and should be under 10.",
            "Optimize the image pipeline. It should be under 10 seconds per batch.",
            RejectReason::ChangedNumbers,
        ),
        (
            "I don't think reviewing these migrations should take that long. Just clean them up.",
            "Review these migrations should take that long. Clean them up.",
            RejectReason::ChangedNegation,
        ),
        (
            "Fix the retry for any request that times out.",
            "Fix the retry for requests that time out.",
            RejectReason::DroppedContent,
        ),
        (
            "Why does the worker restart every few minutes?",
            "The worker restarts every few minutes because of the health check.",
            RejectReason::AnsweredInput,
        ),
    ];
    for (raw, edit, reason) in cases {
        assert_eq!(
            check(raw, edit),
            AcceptanceDecision::Reject(*reason),
            "{raw}"
        );
    }
}

#[test]
fn an_accepted_prompt_edit_loses_the_openers_the_model_left() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "Can you please rename the function and update all the call sites?",
            "Can you please rename the function and update all the call sites?",
            "Rename the function and update all the call sites.",
        ),
        (
            "Hey, just a heads up, the staging database is almost full. Please, don't delete anything yet.",
            "Hey, just a heads up, the staging database is almost full. Please, don't delete anything yet.",
            "The staging database is almost full. Don't delete anything yet.",
        ),
        (
            "So I need you to make two edits.\n- Can you add a retry?\n- Could you log the error?",
            "So I need you to make two edits.\n- Can you add a retry?\n- Could you log the error?",
            "Make two edits.\n- Add a retry.\n- Log the error.",
        ),
    ];
    for (raw, edit, tidied) in cases {
        assert_eq!(
            check(raw, edit),
            AcceptanceDecision::Accept((*tidied).to_owned()),
            "{raw}"
        );
    }
}

#[test]
fn an_opener_that_carries_meaning_stays() {
    let kept: &[&str] = &[
        "Can you not log the token?",
        "So far the tests pass. Fix the lint.",
        "I think that is wrong.",
        "Why does it run twice?",
        "Thanks.",
    ];
    for text in kept {
        assert_eq!(
            check(text, text),
            AcceptanceDecision::Accept((*text).to_owned()),
            "{text}"
        );
    }
}

#[test]
fn a_question_stated_as_a_claim_is_rejected_even_without_its_question_mark() {
    let cases: &[(&str, &str)] = &[
        (
            "so would the skill be able to replicate exactly what we just made",
            "The skill would be able to replicate exactly what we just made.",
        ),
        (
            "Could the cache be stale after a deploy?",
            "The cache could be stale after a deploy.",
        ),
        (
            "Is the worker still running",
            "The worker is still running.",
        ),
    ];
    for (raw, edit) in cases {
        assert_eq!(
            check(raw, edit),
            AcceptanceDecision::Reject(RejectReason::AnsweredInput),
            "{raw}"
        );
    }
    // An order that opens like a question stays an order.
    let order = "Don't touch the schema. Have the API return a 404.";
    assert_eq!(
        check(order, order),
        AcceptanceDecision::Accept(order.to_owned())
    );
}

/// A Prompt edit may turn a polite request to act ("could you", "would you mind" and a verb)
/// into an instruction. Every other question stays a question, a hedged claim stays in doubt,
/// and nobody else does what the speaker said they or the assistant would do.
#[test]
fn a_prompt_edit_keeps_what_was_asked_of_whom_and_how_sure() {
    let changed: &[(&str, &str)] = &[
        (
            "I was wondering if deleting the alias would break Ren's bookmarks?",
            "Deleting the alias would break Ren's bookmarks.",
        ),
        (
            "Maybe the panel was already empty when we got there?",
            "The panel was already empty when we got there.",
        ),
        (
            "I want to know if you can do this without a dependency?",
            "I want to know if you can do this without a dependency.",
        ),
        (
            "I was thinking, maybe we should move the API keys into environment variables. What do you think?",
            "We should move the API keys into environment variables.",
        ),
        (
            "I think I saw a second alert after I closed the first one can you verify?",
            "I saw a second alert after I closed the first one. Verify.",
        ),
        (
            "So, um, I think the problem is in the token refresh. Can you check why the refresh token expires after 5 minutes instead of 30?",
            "The problem is in the token refresh. Check why the refresh token expires after 5 minutes instead of 30.",
        ),
        (
            "Could you look at the git history and figure out when the dark mode colors changed? I think it was sometime last week.",
            "Look at the git history and figure out when the dark mode colors changed. It was sometime last week.",
        ),
        (
            "While you're in there there's a typo in Niamh's byline too.",
            "While I'm in there, there's a typo in Niamh's byline too.",
        ),
        (
            "So, the thing I need is a way to impersonate a user from the admin panel.",
            "The thing you need is a way to impersonate a user from the admin panel.",
        ),
        (
            "Can you have the export also mark rows that failed validation?",
            "Have the export mark rows that failed validation.",
        ),
    ];
    let mut wrong: Vec<String> = changed
        .iter()
        .filter(|(raw, edit)| matches!(check(raw, edit), AcceptanceDecision::Accept(_)))
        .map(|(raw, edit)| format!("accepted {edit:?} for {raw:?}"))
        .collect();
    let kept: &[(&str, &str)] = &[
        (
            "Could you tell me if the gray badge means the upload never started?",
            "Tell me if the gray badge means the upload never started.",
        ),
        (
            "Would you mind checking if the old address is still in the footer?",
            "Check if the old address is still in the footer.",
        ),
        (
            "Hey before you do anything could you check whether this is even our repo?",
            "Before you do anything, check whether this is even our repo.",
        ),
        (
            "I think we should probably leave the old export alone for now.",
            "We should probably leave the old export alone for now.",
        ),
        (
            "I guess the fix might be in the parser but don't assume that.",
            "The fix might be in the parser but don't assume that.",
        ),
        (
            "Can you look at the flaky test in checkout.spec.ts? It fails maybe one out of five runs.",
            "Look at the flaky test in checkout.spec.ts. It fails maybe one out of five runs.",
        ),
        (
            "Can you double check that the backup job actually runs at 3 AM?",
            "Double check that the backup job actually runs at 3 AM.",
        ),
    ];
    wrong.extend(kept.iter().filter_map(|(raw, edit)| {
        let decision = check(raw, edit);
        (decision != AcceptanceDecision::Accept((*edit).to_owned()))
            .then(|| format!("{decision:?} for {edit:?} from {raw:?}"))
    }));
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// A dictation that takes back what it said and says it again ("90, no wait, 19") goes out as
/// Clean: no model edit of it is used, however close.
#[test]
fn a_dictation_that_corrects_itself_is_not_rewritten() {
    let cases: &[(&str, &str)] = &[
        (
            "Could you maybe bump the timeout to 90? No wait 19 seconds for reads only.",
            "Bump the timeout to 90 seconds. No wait 19 seconds for reads only.",
        ),
        (
            "Use the west bucket no wait the other one not the staging one.",
            "Use the west bucket, no wait the other one, not the staging one.",
        ),
        (
            "Actually I only want a plan for rolling back the search index.",
            "I only want a plan for rolling back the search index.",
        ),
        (
            "Look in the folder called I think it's assets no actually static.",
            "Look in the folder called static.",
        ),
        (
            "Hey I mean the name should be new space tab all lowercase.",
            "The name should be new space tab all lowercase.",
        ),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter(|(raw, edit)| matches!(check(raw, edit), AcceptanceDecision::Accept(_)))
        .map(|(raw, edit)| format!("accepted {edit:?} for {raw:?}"))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
