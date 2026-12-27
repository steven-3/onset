//! What a small model's edit may take out of a text, and how a long text is handed to it.

use inflect_core::{Mode, ModeKind};
use inflect_text::{
    Formatting, ModelRewrite, build_piece_prompt, cuts_from_model, fit_between, is_messy,
    model_may_cut, pieces, polish_with_rules, rewrite_from_model,
};

/// The text Clean sends out when the model wrote `model` for `rules`.
fn clean(rules: &str, model: &str) -> String {
    match cuts_from_model(rules, model, &ModeKind::Clean) {
        ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
        ModelRewrite::Refused(_) => rules.to_owned(),
    }
}

fn prompt(rules: &str, model: &str) -> String {
    match rewrite_from_model(rules, model, rules, &ModeKind::Prompt, Formatting::Smart) {
        ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
        ModelRewrite::Refused(_) => rules.to_owned(),
    }
}

#[test]
fn clean_leaves_out_filler_and_starts_that_were_dropped() {
    for (rules, model) in [
        (
            "The green button is like way too close to the edge.",
            "The green button is way too close to the edge.",
        ),
        (
            "We can basically drop the second table.",
            "We can drop the second table.",
        ),
        (
            "The report opens, you know, when it wants to.",
            "The report opens when it wants to.",
        ),
        (
            "If I open the, if I open it twice the timer stops.",
            "If I open it twice the timer stops.",
        ),
        (
            "Add a row to the, add a row to the summary table.",
            "Add a row to the summary table.",
        ),
    ] {
        assert_eq!(clean(rules, model), model, "{rules}");
        assert!(is_messy(rules), "Clean would not ask about: {rules}");
    }
}

/// One unsafe cut costs nothing but itself: the safe ones beside it are made.
#[test]
fn a_safe_cut_is_made_beside_one_that_is_not() {
    let rules = "The green button is like way too close to the edge. Don't move the red one.";
    assert_eq!(
        clean(rules, "The green button is too close. Move the red one."),
        "The green button is way too close to the edge. Don't move the red one."
    );
}

#[test]
fn clean_uses_no_word_the_model_changed_added_or_moved() {
    for (rules, model) in [
        ("Ship it on Friday.", "Ship it on Monday."),
        ("Ship it on Friday.", "On Friday ship it."),
        ("Ship it on Friday.", "Ship it on Friday. Sounds good!"),
        ("What time is it there?", "It is four o'clock there."),
        ("Remove all three rows.", ""),
    ] {
        assert_eq!(clean(rules, model), rules, "{model}");
    }
}

#[test]
fn like_stays_where_it_says_something() {
    for rules in [
        "I like the second layout.",
        "Make it look like the old page.",
        "It is like putting a lid on a sieve.",
        "Users can like comments.",
        "Do it like that one.",
        "Pick something like blue.",
        "What was it like?",
        "It is slow, like the first version.",
    ] {
        assert_eq!(clean(rules, &rules.replacen("like ", "", 1)), rules);
        assert_eq!(clean(rules, &rules.replacen(" like", "", 1)), rules);
    }
}

#[test]
fn a_start_that_holds_something_of_its_own_stays() {
    for (rules, model) in [
        // The number, the negation, and the name do not come back.
        (
            "Send 3 copies, send the copies to the office.",
            "Send the copies to the office.",
        ),
        ("Do not lock it, lock it at night.", "Lock it at night."),
        (
            "Ask Marta about it, ask about it before noon.",
            "Ask about it before noon.",
        ),
        // Two clauses, a doubled word that is meant.
        (
            "He kicked the ball, the ball hit the window.",
            "He kicked the ball hit the window.",
        ),
        ("It went on and on.", "It went on."),
        // The words after "I mean" are the ones that count.
        ("Paint it blue, I mean green.", "Paint it blue."),
        // Set phrases that say a word twice, and "like" as the verb.
        (
            "It is under the first license as well as the second one.",
            "It is under the first license as the second one.",
        ),
        (
            "It opens if and only if you push it.",
            "It opens if you push it.",
        ),
        (
            "If you like, you can enter a text.",
            "If you can enter a text.",
        ),
    ] {
        assert_eq!(clean(rules, model), rules, "{model}");
    }
}

#[test]
fn words_in_quotes_stay() {
    let rules = "The label says \"like new\" and it is like way too big.";
    assert_eq!(
        clean(rules, "The label says \"new\" and it is way too big."),
        rules
    );
}

#[test]
fn prompt_keeps_an_answer_a_condition_and_an_actor_the_model_left_out() {
    for (rules, model) in [
        (
            "Yes, you can. Start with the login page.",
            "Start with the login page.",
        ),
        (
            "Restart the server if the queue is full.",
            "Restart the server.",
        ),
        // Who does it.
        (
            "Open a ticket and I will have that ticket track this bug.",
            "Open a ticket and I will track this bug.",
        ),
        (
            "Let the team test it and then the team ships it.",
            "Test it and then the team ships it.",
        ),
        (
            "Change the header. Do not touch the footer.",
            "Change the header.",
        ),
    ] {
        assert_eq!(prompt(rules, model), rules, "{model}");
    }
}

#[test]
fn prompt_leaves_out_words_said_twice_whichever_the_model_kept() {
    let text = "If I open the lid, if I open the lid twice the timer stops. Fix the timer.";
    let once = "If I open the lid twice the timer stops. Fix the timer.";
    assert_eq!(prompt(text, once), once);
}

#[test]
fn prompt_makes_a_request_an_instruction_when_the_rest_of_the_edit_is_refused() {
    assert_eq!(
        prompt(
            "Can you add a retry to the upload? It fails twice a day.",
            "Add a retry to the upload? It fails once a day.",
        ),
        "Add a retry to the upload. It fails twice a day."
    );
}

#[test]
fn a_mode_the_user_wrote_takes_no_single_cuts() {
    let kind = ModeKind::Custom {
        instructions: "Write it as a haiku.".to_owned(),
    };
    let said = "The green button is like way too close to the edge.";
    for model in ["", "Sure, here is the haiku you asked for:"] {
        assert!(matches!(
            rewrite_from_model(said, model, said, &kind, Formatting::Plain),
            ModelRewrite::Refused(_)
        ));
    }
}

#[test]
fn a_tidy_text_is_not_messy() {
    for text in [
        "The build is green and the tests pass.",
        "I like the second layout.",
        "Make it look like the old page.",
        "What kind of table is it?",
        "Do you know where the file is?",
        "",
    ] {
        assert!(!is_messy(text), "{text}");
    }
}

/// The engine asks the model nothing about a piece it can change nothing in. Whatever a model
/// leaves out of such a piece, and however much, the text is the one a plain copy gives.
#[test]
fn a_piece_the_model_is_not_asked_about_is_the_same_whatever_it_would_have_said() {
    // The column with what was said, and the set.
    let texts = [
        (1, include_str!("../../../fixtures/styles/prompt.tsv")),
        (1, include_str!("../../../fixtures/styles/rambling.tsv")),
        (
            1,
            include_str!("../../../fixtures/styles/review/prompt.tsv"),
        ),
        (1, include_str!("../../../fixtures/styles/professional.tsv")),
        (3, include_str!("../../../fixtures/cleanup/spoken.tsv")),
        (2, include_str!("../../../fixtures/formatting/lists.tsv")),
        (2, include_str!("../../../fixtures/formatting/digits.tsv")),
    ];
    let mut seed = 7u64;
    let mut chance = |of: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % of
    };
    let (mut asked, mut spared) = (0, 0);
    let lines = texts
        .iter()
        .flat_map(|(column, set)| set.lines().map(move |line| (*column, line)));
    for (column, line) in lines {
        let said = line.split('\t').nth(column);
        let Some(said) = said.filter(|_| !line.starts_with('#')) else {
            continue;
        };
        for mode in [Mode::prompt(), Mode::clean()] {
            let rules = polish_with_rules(said, &mode, &[], Formatting::Smart).unwrap();
            for piece in pieces(&rules) {
                let text = piece.text;
                if model_may_cut(text, &mode.kind) {
                    asked += 1;
                    continue;
                }
                spared += 1;
                let sent = |wrote: &str| match cuts_from_model(text, wrote, &mode.kind) {
                    ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
                    ModelRewrite::Refused(_) => text.to_owned(),
                };
                let copied = sent(text);
                if column == 2 {
                    // A spoken list keeps its lines and its figures.
                    let kept = |text: &str| {
                        let digits = text
                            .chars()
                            .filter(char::is_ascii_digit)
                            .collect::<String>();
                        (text.lines().count(), digits)
                    };
                    assert_eq!(kept(&copied), kept(text), "{text}\n{copied}");
                }
                let words: Vec<&str> = text.split(' ').collect();
                for _ in 0..12 {
                    let (from, run) = (chance(words.len() as u64), 1 + chance(6));
                    let more = chance(9);
                    let kept: Vec<&str> = words
                        .iter()
                        .enumerate()
                        .filter(|(at, _)| {
                            let at = *at as u64;
                            !(from..from + run).contains(&at) && (more == 0 || at % 9 != more)
                        })
                        .map(|(_, word)| *word)
                        .collect();
                    let out = sent(&kept.join(" "));
                    // A model that dropped much of an ask leaves its opener, as one that failed.
                    assert!(
                        out == copied || out == text,
                        "{text}\n{}\n{out}",
                        kept.join(" ")
                    );
                }
            }
        }
    }
    assert!(asked > 20 && spared > 500, "{asked} asked, {spared} spared");
}

const LONG: &str = "The import page takes a minute to open. It reads every row before it shows one.\n\n\
    We could show the first page and load the rest while the user reads it. \
    When a row is broken it says so at the very end, which is too late to be of any use to the \
    person who has to fix it, and then the whole import has to start again from the first row, \
    so most people give up and send the file to support, and support does it by hand on Mondays. \
    1. Show a count.\n2. Show the broken rows. Is that much work?";

#[test]
fn the_pieces_of_a_text_put_together_are_the_text() {
    for text in (0..LONG.len()).map(|end| &LONG[..end]) {
        let joined: String = pieces(text)
            .iter()
            .map(|piece| format!("{}{}", piece.text, piece.gap))
            .collect();
        assert_eq!(joined, text.trim_start(), "{text:?}");
    }
    let most = pieces(LONG)
        .iter()
        .map(|piece| piece.text.split_whitespace().count())
        .max();
    assert!(most.is_some_and(|words| words <= 40), "{most:?}");
    assert!(pieces(LONG).len() > 3);
}

/// Only the last piece or two of a growing text may change, so what was edited while the user
/// spoke is still there at release.
#[test]
fn the_first_pieces_stay_the_same_while_the_text_grows() {
    let whole: Vec<&str> = pieces(LONG).iter().map(|piece| piece.text).collect();
    let ends = LONG.match_indices(['.', '?']).map(|(at, _)| at + 1);
    for end in ends.filter(|&end| LONG[end..].starts_with([' ', '\n'])) {
        let so_far = pieces(&LONG[..end]);
        let same = so_far
            .iter()
            .zip(&whole)
            .take_while(|(piece, whole)| piece.text == **whole)
            .count();
        assert!(same + 1 >= so_far.len(), "at {end}: {so_far:?}");
    }
}

#[test]
fn an_edit_ends_and_starts_as_its_piece_did() {
    for (piece, edit, fits) in [
        ("It is slow.", "It is slow", "It is slow."),
        ("Is it slow?", " Is it slow? ", "Is it slow?"),
        ("When it opens,", "When it opens.", "When it opens,"),
        (
            "and it stops there,",
            "And it stops there.",
            "and it stops there,",
        ),
        ("No mark at all", "No mark at all", "No mark at all"),
        // The same word, written with letters of another length.
        ("straße is wet", "Straẞe is wet", "straße is wet"),
    ] {
        assert_eq!(fit_between(piece, edit), fits);
    }
}

/// The helper keeps what it has read, so all pieces of a mode open with the same instructions.
#[test]
fn every_piece_of_a_mode_gets_the_same_instructions() {
    for mode in [Mode::clean(), Mode::prompt(), Mode::professional()] {
        let ask = |piece: &str| build_piece_prompt(&mode, piece, Formatting::Smart).unwrap();
        let (one, other) = (ask("Open the door."), ask("Close 2 windows."));
        assert_eq!(one.system, other.system, "{}", mode.name);
        assert!(one.user.contains("Open the door."));
        assert!(!one.system.contains("Open the door."));
    }
}

/// The rules' own text is what the pieces are cut from, so nothing the rules did is undone.
#[test]
fn a_model_that_copies_its_pieces_changes_nothing() {
    let rules = polish_with_rules(LONG, &Mode::clean(), &[], Formatting::Smart).unwrap();
    let out: String = pieces(&rules)
        .iter()
        .map(|p| format!("{}{}", fit_between(p.text, &clean(p.text, p.text)), p.gap))
        .collect();
    assert_eq!(out, rules);
}

/// A model may write anything, and the recognizer nearly so.
#[test]
fn no_text_or_edit_makes_the_checks_fail() {
    const PARTS: &[&str] = &[
        "like",
        "Like",
        "you know",
        "I mean",
        "kind of",
        "the",
        "the",
        "if I",
        "don't",
        "it’s",
        "é",
        "ÉTÉ",
        "日本語",
        "🙂",
        "3.5",
        "2.",
        "- ",
        "\n",
        "\n\n",
        "\"",
        "“",
        "”",
        "—",
        "-",
        ",",
        ".",
        "?",
        "...",
        "`a_b`",
        "end-to-end",
        "ß",
        "İ",
        "'",
        "can you",
        "add",
        "right?",
        "  ",
        "\u{200b}",
        "e\u{301}",
    ];
    let mut seed = 7_u64;
    let mut below = |most: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % most as u64).unwrap()
    };
    for _ in 0..5_000 {
        let mut text = || -> String {
            let glue = [" ", "", " "];
            (0..below(24))
                .map(|_| format!("{}{}", PARTS[below(PARTS.len())], glue[below(3)]))
                .collect()
        };
        let (said, model) = (text(), text());
        let joined: String = pieces(&said)
            .iter()
            .map(|p| format!("{}{}", p.text, p.gap))
            .collect();
        assert_eq!(joined, said.trim_start());
        is_messy(&said);
        fit_between(&said, &clean(&said, &model));
        fit_between(&said, &prompt(&said, &model));
        fit_between(&said, "");
    }
}

#[test]
fn professional_refuses_an_edit_that_lost_part_of_what_was_said() {
    for (said, model) in [
        (
            "We think the room is free, is that still right?",
            "We think the room is free.",
        ),
        (
            "I can come as a guest only, I won't be speaking.",
            "I can come as a guest, but I won't be speaking.",
        ),
        (
            "Leave out the word um. It sounds unsure.",
            "Leave out the word. It sounds unsure.",
        ),
        (
            "Yes, that works. The van comes at noon and the crew unloads it.",
            "The van comes at noon and the crew unloads it.",
        ),
    ] {
        let kind = ModeKind::Professional;
        assert!(
            !matches!(
                rewrite_from_model(said, model, said, &kind, Formatting::Smart),
                ModelRewrite::Whole(_)
            ),
            "{model}"
        );
    }
}

#[test]
fn a_service_that_leaves_out_most_of_a_long_dictation_does_not_hold_the_text_back() {
    let said: Vec<String> = (0..2_000)
        .map(|n| {
            format!(
                "pump{}",
                "abcdefghij"
                    .chars()
                    .cycle()
                    .skip(n % 10)
                    .take(1 + n / 200)
                    .collect::<String>()
            )
        })
        .collect();
    let kept = said[1_400..].join(" ");
    let start = std::time::Instant::now();
    let _ = cuts_from_model(&said.join(" "), &kept, &ModeKind::Clean);
    // Without a limit on how long a dropped start may be, this takes many times longer.
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}
