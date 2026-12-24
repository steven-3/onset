//! The words of a Prompt dictation before they are laid out (`prompt_format_tests.rs`), and what a
//! rewrite of plain sentences may change of them, as in a language whose lines are not checked.

use inflect_core::{CodePlace, Mode, ModeKind};
use inflect_text::{
    AcceptanceDecision, Formatting, ModelRewrite, RejectReason, VocabMatcher, check_model_output,
    cuts_from_model, polish_with_rules, prepare_for_model, prompt_draft_for_place, remove_fillers,
    rewrite_from_model,
};

fn rules(text: &str, mode: &Mode) -> String {
    polish_with_rules(text, mode, &[], Formatting::Smart).unwrap()
}

fn prompt(text: &str) -> String {
    words(text, Formatting::Smart)
}

fn words(text: &str, formatting: Formatting) -> String {
    let matcher = VocabMatcher::compile(&[]);
    let (draft, _) =
        prompt_draft_for_place(text, &Mode::prompt(), &matcher, formatting, CodePlace::Code)
            .unwrap();
    draft.words().to_owned()
}

/// What goes out for `raw` when the model wrote `model`, and why it was not used whole.
fn with_model(raw: &str, model: &str) -> (String, bool, Option<RejectReason>) {
    let rules = prompt(raw);
    match rewrite_from_model(raw, model, &rules, &ModeKind::Prompt, Formatting::Smart) {
        ModelRewrite::Whole(text) => (text, true, None),
        ModelRewrite::Part { text, reason } => (text, true, Some(reason)),
        ModelRewrite::Refused(reason) => (rules, false, Some(reason)),
    }
}

fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(input, expected)| {
            let got = prompt(input);
            (got != *expected).then(|| format!("{input:?}\n  want {expected:?}\n  got  {got:?}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn prompt_rules_cut_greetings_openers_and_empty_softeners() {
    check(&[
        (
            "Okay so the build fails on Linux.",
            "The build fails on Linux.",
        ),
        ("So yeah, the menu is done.", "The menu is done."),
        (
            "The menu is done. Oh yeah, the footer is missing a link.",
            "The menu is done. The footer is missing a link.",
        ),
        ("Alright, open the second tab.", "Open the second tab."),
        ("Okay, yeah, I closed the ticket.", "I closed the ticket."),
        (
            "Hey Claude, quick question. Why does the job run twice?",
            "Why does the job run twice?",
        ),
        (
            "Honestly, the form is too long. If it stays, honestly, we should cut it in half.",
            "The form is too long. If it stays, we should cut it in half.",
        ),
        (
            "We're gonna like basically leave it open.",
            "We're gonna leave it open.",
        ),
        ("The header is you know broken.", "The header is broken."),
        ("Rename the file. Thanks.", "Rename the file."),
        ("Rename the file, thanks.", "Rename the file."),
        ("The thing is, the list is empty.", "The list is empty."),
        ("Okay so first, run the linter.", "First, run the linter."),
        ("So yeah, basically the log is empty.", "The log is empty."),
        ("Yo, the build is red.", "The build is red."),
        // A capital inside the first word stays as it is.
        ("Okay so useEffect runs twice.", "useEffect runs twice."),
    ]);
}

#[test]
fn prompt_rules_keep_what_only_looks_like_fluff() {
    let kept = [
        "So far the tests pass.",
        "So that is why it fails.",
        "So good.",
        "So basically the same.",
        "Hi Sarah, the build is done.",
        "So does the client.",
        "Yeah, the second one.",
        "Yeah, but only on Fridays.",
        "Okay.",
        "Thanks.",
        "Hello, world should print first.",
        "The two pages are basically the same.",
        "The migration is basically done.",
        "What kind of error is it?",
        "The page looks kind of empty.",
        "Use the same sort of button.",
        "Do you know where it lives?",
        "Is it okay to delete the branch?",
        "I think the cache is stale.",
        "Maybe the lock is never released.",
        "Take the word basically out of the notes.",
        "The fillers are honestly, basically, and you know.",
        "The label says \"Okay so we start\" and nothing else.",
        "The endpoint is gone. So the client must stop calling it.",
        "Can you check the log?",
    ];
    check(&kept.map(|text| (text, text)));
}

/// "Honestly, bring another chair" would be an order without its first word.
#[test]
fn an_opening_adverb_stays_where_no_subject_follows() {
    check(&[
        ("Honestly, the chair is broken.", "The chair is broken."),
        ("Basically, users can't log in.", "Users can't log in."),
        ("Honestly, we should wait.", "We should wait."),
    ]);
    let kept = [
        "Honestly, bring another chair, but I still like this one.",
        "Basically, paint it red.",
        "Honestly, move the chair that is broken.",
        "Basically, wash what was left outside.",
        "Obviously, bring up a different chair, but I still like this one.",
        "Obviously, the chair is broken.",
    ];
    check(&kept.map(|text| (text, text)));
    // The built-in model left the adverb out.
    let cut = |said: &str, model: &str| match cuts_from_model(said, model, &ModeKind::Prompt) {
        ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
        ModelRewrite::Refused(_) => said.to_owned(),
    };
    assert_eq!(
        cut("Obviously, the chair is broken.", "The chair is broken."),
        "The chair is broken."
    );
    for (said, model) in [
        (
            "Obviously, bring up a different chair, but I still like this one.",
            "Bring up a different chair, but I still like this one.",
        ),
        ("Literally, move the chair now.", "Move the chair now."),
    ] {
        assert_eq!(cut(said, model), said);
    }
}

#[test]
fn nothing_is_left_of_a_tag_but_the_words_that_led_to_it() {
    check(&[
        (
            "The yard is big. And yeah, you know what I mean?",
            "The yard is big.",
        ),
        ("Yeah, you know what I mean?", "Yeah."),
        ("The yard is big. And yeah.", "The yard is big. And yeah."),
        (
            "And yeah, the yard is big, you know what I mean?",
            "And the yard is big.",
        ),
    ]);
}

#[test]
fn a_prompt_of_greetings_only_is_not_empty() {
    check(&[
        ("Hello. Hi there.", "Hello. Hi there."),
        ("Hey Claude. Thank you.", "Hey Claude. Thank you."),
        ("Hello. Open the tab.", "Open the tab."),
    ]);
    let said = "Hello. Hi there.";
    assert_eq!(with_model(said, said).0, said);
}

#[test]
fn only_the_prompt_style_cuts_openers() {
    let said = "Okay so the build fails. Honestly, the log looks kind of empty.";
    assert_eq!(rules(said, &Mode::clean()), said);
    assert_eq!(
        prompt(said),
        "The build fails. The log looks kind of empty."
    );
}

#[test]
fn a_correction_is_applied_and_the_rest_is_cut_as_usual() {
    let said = "Okay so use port 80, no wait, 81. Honestly, the log is empty.";
    assert_eq!(prompt(said), "Use port 81. The log is empty.");
}

/// What the rules could not place is left to the speaker, word for word.
#[test]
fn a_correction_nothing_fits_keeps_the_rules_text() {
    let said = "Use the proxy, no wait, the cache is what fails. Honestly, the log is empty.";
    assert_eq!(prompt(said), said);
}

#[test]
fn every_prompt_rules_text_passes_the_check_a_rewrite_must_pass() {
    let matcher = VocabMatcher::compile(&[]);
    for set in ["prompt", "review/prompt", "rambling"] {
        for (said, _) in cases(set) {
            let wrote = prompt(&said);
            // Prompt and Clean also differ in their figures, which are no cut.
            let clean = polish_with_rules(&said, &Mode::clean(), &[], Formatting::Plain).unwrap();
            if words(&said, Formatting::Plain) == clean {
                continue;
            }
            // The text a model would edit, which holds the lists and digits the rules write, less
            // the restarts and asides the word rules cut in every mode.
            let said = prepare_for_model(&said, &Mode::prompt(), &matcher, Formatting::Smart).text;
            let said = remove_fillers(&said).unwrap();
            assert!(
                matches!(
                    check_model_output(&said, &wrote, &ModeKind::Prompt, Formatting::Smart),
                    AcceptanceDecision::Accept(_)
                ),
                "{said}\n{wrote}"
            );
        }
    }
}

/// The dictations of a style set and the terms each must keep.
fn cases(set: &str) -> Vec<(String, Vec<String>)> {
    let path = format!(
        "{}/../../fixtures/styles/{set}.tsv",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("id\t") && !line.is_empty())
        .map(|line| {
            let mut cells = line.split('\t').skip(1);
            let said = cells.next().unwrap().to_owned();
            let terms = cells.next().unwrap().split(" | ").map(str::to_owned);
            (said, terms.collect())
        })
        .collect()
}

#[test]
fn a_rewrite_that_passes_is_used_whole() {
    assert_eq!(
        with_model(
            "Hey, could you maybe add a retry? The upload fails a lot.",
            "Add a retry. The upload fails a lot."
        ),
        (
            "Add a retry. The upload fails a lot.".to_owned(),
            true,
            None
        )
    );
}

/// A small model copies much of what it is given, so its edit gets the cuts the rules make.
#[test]
fn a_used_rewrite_loses_the_fluff_the_model_left() {
    let said = "Um, keep that as like the main page. Oh yeah, the footer is, honestly, too tall. We can just kind of hide it.";
    let left = "Keep that as like the main page. Oh yeah, the footer is, honestly, too tall. We can just kind of hide it.";
    assert_eq!(
        with_model(said, left).0,
        "Keep that as the main page. The footer is too tall. We can just hide it."
    );
}

#[test]
fn a_refused_rewrite_gives_the_sentences_that_pass() {
    // The model dropped "in staging" from the second sentence.
    assert_eq!(
        with_model(
            "Can you add a retry to the upload? It only fails in staging. Could you log the status code too?",
            "Add a retry to the upload. It only fails. Log the status code too."
        ),
        (
            "Add a retry to the upload. It only fails in staging. Log the status code too."
                .to_owned(),
            true,
            Some(RejectReason::DroppedContent)
        )
    );
}

#[test]
fn a_sentence_the_model_left_out_comes_from_the_rules() {
    assert_eq!(
        with_model(
            "Can you rename the button? The footer overlaps on small screens. Honestly, could you check the margins?",
            "Rename the button. Check the margins."
        ),
        (
            "Rename the button. The footer overlaps on small screens. Check the margins."
                .to_owned(),
            true,
            Some(RejectReason::LengthDrift)
        )
    );
}

#[test]
fn a_rewrite_of_a_corrected_dictation_is_used_when_it_keeps_the_right_version() {
    let said = "Can you open the report? Set the limit to 90. No wait, 19. Could you run the export after that?";
    let right = "Open the report. Set the limit to 19. Run the export after that.";
    assert_eq!(with_model(said, right), (right.to_owned(), true, None));
    // The one that was taken back does not come back.
    let wrong = "Open the report. Set the limit to 90. Run the export after that.";
    assert_eq!(with_model(said, wrong).0, right);
    // One nobody corrected is still not used.
    let open =
        "Look at the proxy. No wait, the cache is what fails. Could you run the export after that?";
    let (text, _, reason) = with_model(open, "Look at the cache. Run the export after that.");
    assert_eq!(
        text,
        "Look at the proxy. No wait, the cache is what fails. Run the export after that."
    );
    assert_eq!(reason, Some(RejectReason::SelfCorrection));
}

#[test]
fn a_rewrite_with_nothing_to_use_is_refused() {
    let said = "Can you check the cache? It is stale after a deploy.";
    for model in [
        "The cache is stale because the key has no version.",
        "Sure, here is what I would do about that problem.",
        "```\ncheck cache\n```",
    ] {
        let (text, used, reason) = with_model(said, model);
        assert_eq!((text.as_str(), used), (said, false), "{model}");
        assert!(reason.is_some());
    }
}

#[test]
fn a_mix_never_changes_a_number_a_name_a_negation_or_the_order() {
    let said = "Can you open the billing page? Move 30 rows to Postgres. Don't touch the 12 rows in Redis. Could you check the footer?";
    for model in [
        "Open the billing page. Move 13 rows to Postgres. Don't touch the 12 rows in Redis. Check the footer.",
        "Open the billing page. Move 30 rows. Don't touch the 12 rows in Redis. Check the footer.",
        "Open the billing page. Move 30 rows to Postgres. Touch the 12 rows in Redis. Check the footer.",
        "Check the footer. Move 30 rows to Postgres. Open the billing page.",
        "Open the billing page. Move 12 rows to Postgres. Don't touch the 30 rows in Redis. Check the footer.",
    ] {
        let (text, _, _) = with_model(said, model);
        let places: Vec<usize> = [
            "billing page",
            "30 rows to Postgres",
            "Don't touch the 12 rows in Redis",
            "the footer",
        ]
        .iter()
        .map(|part| {
            text.find(part)
                .unwrap_or_else(|| panic!("{part:?} is gone from {text:?}"))
        })
        .collect();
        assert!(places.is_sorted(), "{text}");
        assert_eq!(text.matches("rows").count(), 2, "{text}");
    }
}

#[test]
fn a_rewrite_that_drops_a_word_the_speaker_talks_about_is_not_used_there() {
    let (text, _, _) = with_model(
        "Could you drop the word like from the copy? The filler list catches uh and hmm.",
        "Drop the word from the copy. The filler list catches.",
    );
    assert!(text.contains("the word like"), "{text}");
    assert!(text.contains("uh and hmm"), "{text}");
}

/// The sentence that names the sound does not say so by itself: the one before it does.
#[test]
fn a_used_sentence_keeps_the_sound_another_sentence_explains() {
    let (text, used, _) = with_model(
        "The filler list is too short. Can you add the same rule for, uh. It has 30 rows today. Could you check the footer?",
        "The filler list is too short. Add the same rule for. It has 13 rows today. Check the footer.",
    );
    assert!(used);
    assert_eq!(
        text,
        "The filler list is too short. Add the same rule for uh. It has 30 rows today. Check the footer."
    );
}

#[test]
fn other_modes_use_a_rewrite_whole_or_not_at_all() {
    let said = "Please send the report. It has 40 pages.";
    assert_eq!(
        rewrite_from_model(
            said,
            "Please send the report. It has 14 pages.",
            said,
            &ModeKind::Professional,
            Formatting::Smart
        ),
        ModelRewrite::Refused(RejectReason::ChangedNumbers)
    );
}

#[test]
fn a_rewrite_that_trades_two_numbers_is_refused() {
    assert_eq!(
        check_model_output(
            "Move 30 rows to the archive and keep 12 rows here.",
            "Move 12 rows to the archive and keep 30 rows here.",
            &ModeKind::Prompt,
            Formatting::Plain
        ),
        AcceptanceDecision::Reject(RejectReason::ChangedNumbers)
    );
}

/// Rewrites damaged in every way a small model damages them: a word or a sentence gone, two
/// traded, one said twice, a full stop lost, one word in three gone. Whatever of them is used beside the rules' own
/// sentences, each term the rules text holds is still there, in order, and nothing is said twice.
#[test]
fn no_part_used_rewrite_loses_a_term() {
    let mut random = 0x2545_f491_4f6c_dd1d_u64;
    let mut below = move |n: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % n as u64) as usize
    };
    let mut used = 0;
    for set in ["prompt", "rambling"] {
        for (said, terms) in cases(set) {
            let rules = prompt(&said);
            for round in 0..24 {
                let mut words: Vec<&str> = rules.split(' ').collect();
                for _ in 0..=below(3) {
                    let (at, other) = (below(words.len()), below(words.len()));
                    match below(6) {
                        0 => drop(words.remove(at)),
                        1 => words.swap(at, other),
                        2 => words[at] = words[other],
                        3 => words[at] = words[at].trim_end_matches(['.', '?', ',']),
                        4 => words.insert(at, words[other]),
                        _ => {
                            let end = words[at..]
                                .iter()
                                .position(|word| word.ends_with(['.', '?']))
                                .map_or(words.len(), |end| at + end + 1);
                            words.drain(at..end);
                        }
                    }
                    if words.len() < 2 {
                        words = rules.split(' ').collect();
                    }
                }
                if round % 3 == 0 {
                    words.retain(|_| below(3) > 0);
                }
                let model = words.join(" ");
                let ModelRewrite::Part { text, .. } =
                    rewrite_from_model(&said, &model, &rules, &ModeKind::Prompt, Formatting::Smart)
                else {
                    continue;
                };
                used += 1;
                for term in &terms {
                    assert!(
                        places(&text, term).len() >= places(&rules, term).len(),
                        "{term:?}\nsaid:  {said}\nmodel: {model}\nout:   {text}"
                    );
                }
                assert!(
                    text.split(' ').count() <= rules.split(' ').count(),
                    "added words\nrules: {rules}\nout:   {text}"
                );
                let order = |text: &str| -> Vec<usize> {
                    let mut at: Vec<(usize, usize)> = terms
                        .iter()
                        .enumerate()
                        .filter_map(|(id, term)| Some((*places(text, term).first()?, id)))
                        .collect();
                    at.sort_unstable();
                    at.into_iter().map(|(_, id)| id).collect()
                };
                assert_eq!(order(&text), order(&rules), "{model}\n{text}");
            }
        }
    }
    assert!(used > 30, "only {used} rewrites were used in part");
}

/// Where the words of `term` stand in a row in `text`, each in any inflection.
fn places(text: &str, term: &str) -> Vec<usize> {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(|word| {
                // "logging", "logs" and "log" are one word.
                let stem = word.trim_end_matches("ing").trim_end_matches('s');
                stem.replace("gg", "g")
            })
            .collect()
    };
    let (text, term) = (words(text), words(term));
    text.windows(term.len())
        .enumerate()
        .filter(|(_, run)| *run == term.as_slice())
        .map(|(at, _)| at)
        .collect()
}

/// The speaker went from one question to another: which of the two they mean is not the model's
/// to say.
#[test]
fn a_rewrite_that_drops_a_question_word_is_refused() {
    assert_eq!(
        check_model_output(
            "Where does, how does the queue empty? I need to know today.",
            "Where does the queue empty? I need to know today.",
            &ModeKind::Prompt,
            Formatting::Plain
        ),
        AcceptanceDecision::Reject(RejectReason::DroppedContent)
    );
}
