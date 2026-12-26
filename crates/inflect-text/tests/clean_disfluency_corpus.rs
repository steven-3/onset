use inflect_core::{Mode, ModeKind};
use inflect_text::{
    Formatting, ModelRewrite, accept_clean_false_start_output, cuts_from_model,
    has_false_start_candidate, polish_with_rules,
};

/// The section of each row of `disfluencies.txt`, what was heard and what is written for it.
fn rows() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let mut section = "";
    include_str!("data/disfluencies.txt")
        .lines()
        .filter_map(move |line| {
            if let Some(name) = line.strip_prefix('[') {
                section = name.trim_end_matches(']');
                return None;
            }
            let (heard, written) = line.split_once('|').unwrap_or((line, line));
            (!line.is_empty() && !line.starts_with('#')).then_some((section, heard, written))
        })
}

#[test]
fn the_table_of_disfluencies_comes_out_as_it_says() {
    let mut wrong = Vec::new();
    for (section, heard, written) in rows() {
        let got = polish_with_rules(heard, &Mode::clean(), &[], Formatting::Plain).unwrap();
        let left = section.ends_with("left to the model");
        if (got == written) == left
            || section.contains("no sign") && has_false_start_candidate(&got)
        {
            wrong.push(format!("{section}: {heard}\n  {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The model's cut would leave one broken clause of two.
#[test]
fn a_cut_that_runs_two_clauses_together_is_refused() {
    for (raw, cut) in [
        (
            "Fix the bug, the release can wait.",
            "Fix the release can wait.",
        ),
        (
            "Pack the tent, the car is outside.",
            "Pack the car is outside.",
        ),
        (
            "Charge the phone, the battery is at five percent.",
            "Charge the battery is at five percent.",
        ),
    ] {
        assert_eq!(accept_clean_false_start_output(raw, cut), None, "{raw}");
    }
}

/// Whatever run of words a model leaves out of a sentence that must stay, it stays.
#[test]
fn no_cut_a_model_asks_for_changes_a_must_keep_line() {
    let mut broken = Vec::new();
    for (_, text, _) in rows().filter(|(section, ..)| section.starts_with("keep")) {
        let words: Vec<&str> = text.split_whitespace().collect();
        for from in 0..words.len() {
            for to in from + 1..=words.len() {
                let model = [&words[..from], &words[to..]].concat().join(" ");
                let out = match cuts_from_model(text, &model, &ModeKind::Clean) {
                    ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
                    ModelRewrite::Refused(_) => continue,
                };
                if out != text {
                    broken.push(format!("{text} -> {out}"));
                }
            }
        }
    }
    broken.dedup();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
