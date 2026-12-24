//! Code said out loud, and numbers written half in digits. The cases are the rows of
//! `fixtures/spoken-code` and `fixtures/formatting/halves.tsv`.

use inflect_core::{CodePlace, Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{
    AcceptanceDecision, Formatting, ModelRewrite, RejectReason, VocabMatcher, check_model_output,
    cuts_from_model, is_command_line, polish_for_place, polish_with_rules, prepare_for_place,
};

fn fixture(file: &str) -> String {
    let path = format!("{}/../../fixtures/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap()
}

fn write(said: &str, mode: &Mode, place: CodePlace) -> String {
    let matcher = VocabMatcher::default();
    polish_for_place(said, mode, &matcher, Formatting::Smart, place)
        .unwrap()
        .text
}

/// How often each word that may stand for a sign is in the text, and how many signs are.
fn signs(text: &str) -> (Vec<usize>, usize) {
    let lower = text.to_lowercase();
    let words = [
        "dot",
        "dash",
        "slash",
        "at",
        "underscore",
        "camel",
        "snake",
        "kebab",
        "host",
    ]
    .iter()
    .map(|sign| {
        lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word == sign)
            .count()
    })
    .collect();
    (words, text.matches(['/', '_', '@']).count())
}

/// The rows of a half that come out wrong: sentences with code, and traps.
fn wrong(file: &str) -> (Vec<String>, Vec<String>) {
    let (mut code, mut traps) = (Vec::new(), Vec::new());
    for row in fixture(file)
        .lines()
        .filter(|l| !l.starts_with('#'))
        .skip(1)
    {
        let [at, said, want] = row.split('\t').collect::<Vec<_>>()[..] else {
            panic!("three columns: {row}");
        };
        let (mode, place) = match at {
            "term" => (Mode::prompt(), CodePlace::Terminal),
            "code" => (Mode::prompt(), CodePlace::Code),
            _ => (Mode::clean(), CodePlace::Prose),
        };
        let got = write(said, &mode, place);
        if want == "=" {
            if signs(&got) != signs(said) {
                traps.push(format!("{said} -> {got}"));
            }
        } else if got != want {
            code.push(format!("{said} -> {got}"));
        }
    }
    (code, traps)
}

#[test]
fn code_said_out_loud_is_code_and_ordinary_words_stay() {
    let (code, traps) = wrong("spoken-code/open.tsv");
    assert!(code.is_empty() && traps.is_empty(), "{code:#?} {traps:#?}");
}

#[test]
fn halves_of_a_number_are_joined_or_left_as_heard() {
    let mut wrong = Vec::new();
    for row in fixture("formatting/halves.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .skip(1)
    {
        let (said, want) = row.split_once('\t').expect("two columns");
        let want = if want == "=" { said } else { want };
        let got = polish_with_rules(said, &Mode::clean(), &[], Formatting::Smart).unwrap();
        if got != want {
            wrong.push(format!("{said} -> {got}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn raw_and_the_setting_off_change_nothing() {
    let said = "Git checkout dash b feature slash login.";
    let matcher = VocabMatcher::default();
    let terminal = CodePlace::Terminal;
    assert_eq!(write(said, &Mode::raw(), terminal), said);
    assert!(!is_command_line(
        said,
        &Mode::raw(),
        Formatting::Smart,
        terminal
    ));
    let off = polish_for_place(said, &Mode::prompt(), &matcher, Formatting::Plain, terminal);
    assert_eq!(off.unwrap().text, said);
}

fn taught(term: &str, heard_as: &str) -> VocabMatcher {
    VocabMatcher::compile(&[VocabEntry {
        id: VocabId::new(term),
        term: term.to_owned(),
        heard_as: vec![heard_as.to_owned()],
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }])
}

fn write_taught(said: &str, matcher: &VocabMatcher, place: CodePlace) -> String {
    polish_for_place(said, &Mode::prompt(), matcher, Formatting::Smart, place)
        .unwrap()
        .text
}

#[test]
fn a_taught_word_does_not_rename_a_file() {
    let matcher = taught("claude", "clawed");
    let got = write_taught("Put it into claude dot md.", &matcher, CodePlace::Code);
    assert_eq!(got, "Put it into CLAUDE.md.");
}

#[test]
fn a_command_has_taught_words_and_stays_a_command() {
    let matcher = taught("quillmark", "quill mark");
    let got = write_taught("cd source slash quill mark", &matcher, CodePlace::Terminal);
    assert_eq!(got, "cd src/quillmark");
    let matcher = taught("Gitte", "git");
    let got = write_taught("git status", &matcher, CodePlace::Terminal);
    assert_eq!(got, "git status");
}

#[test]
fn another_language_is_left_alone() {
    let said = "Der Punkt slash steht at main dot rs";
    let matcher = VocabMatcher::default();
    for place in [CodePlace::Terminal, CodePlace::Code, CodePlace::Prose] {
        let mode = Mode::prompt();
        let got = polish_for_place(said, &mode, &matcher, Formatting::Foreign, place).unwrap();
        assert_eq!(got.text, said);
        assert!(!is_command_line(
            "git status",
            &mode,
            Formatting::Foreign,
            place
        ));
    }
}

#[test]
fn every_mode_keeps_what_the_rules_wrote() {
    let said = "The file is in docs slash setup dot md, and dot env dot local is missing.";
    for mode in [Mode::clean(), Mode::professional(), Mode::casual()] {
        let got = write(said, &mode, CodePlace::Code);
        assert!(
            got.contains("docs/setup.md") && got.contains(" .env.local "),
            "{got}"
        );
    }
}

#[test]
fn a_language_model_cannot_change_code_back() {
    let mode = Mode::professional();
    let said = "Please open source slash main dot rs, run it with dash dash verbose and mail robin at example dot com.";
    let source = prepare_for_place(
        said,
        &mode,
        &VocabMatcher::default(),
        Formatting::Smart,
        CodePlace::Code,
    )
    .text;
    assert_eq!(
        source,
        "Please open src/main.rs, run it with --verbose and mail robin@example.com."
    );
    for (from, to) in [
        ("src/main.rs", "source/main.rs"),
        ("src/main.rs", "the main file"),
        ("--verbose", "verbose"),
        ("--verbose", "dash dash verbose"),
        ("robin@example.com", "Robin at example.com"),
    ] {
        let edit = source.replace(from, to);
        assert_eq!(
            check_model_output(&source, &edit, &mode.kind, Formatting::Smart),
            AcceptanceDecision::Reject(RejectReason::ChangedLiteral),
            "{edit}"
        );
    }

    let rules = "So yeah, open .env.local and run npm run dev with --force.";
    let edit = "Open dot env local and run npm run dev with force.";
    let kept = match cuts_from_model(rules, edit, &Mode::prompt().kind) {
        ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
        ModelRewrite::Refused(_) => rules.to_owned(),
    };
    assert!(
        kept.contains(".env.local") && kept.contains("npm run dev with --force"),
        "{kept}"
    );
}
