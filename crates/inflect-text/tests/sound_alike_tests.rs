//! Words that sound the same, where the mode, the language or the vocabulary decides. What the
//! sentence decides is in `fixtures/cleanup/word-rules.tsv`.

use inflect_core::{CodePlace, Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{
    Formatting, VocabMatcher, polish_for_place, polish_with_rules, prepare_for_model,
};

const HEARD: &str = "We should cell the old laptops before the end of the quarter.";
const MEANT: &str = "We should sell the old laptops before the end of the quarter.";

fn entry(term: &str, heard_as: &[&str]) -> VocabEntry {
    VocabEntry {
        id: VocabId::new(term),
        term: term.to_owned(),
        heard_as: heard_as.iter().map(|&word| word.to_owned()).collect(),
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }
}

fn polish(text: &str, mode: &Mode, vocab: &[VocabEntry], formatting: Formatting) -> String {
    polish_with_rules(text, mode, vocab, formatting).unwrap()
}

#[test]
fn a_model_reads_the_word_that_was_meant() {
    let none = VocabMatcher::compile(&[]);
    let ready = |mode: Mode| prepare_for_model(HEARD, &mode, &none, Formatting::Plain).text;
    assert_eq!(ready(Mode::clean()), MEANT);
    assert_eq!(ready(Mode::raw()), HEARD);
}

#[test]
fn a_dictation_in_another_language_keeps_its_words() {
    assert_eq!(
        polish(HEARD, &Mode::clean(), &[], Formatting::Foreign),
        HEARD
    );
}

#[test]
fn the_users_own_words_win() {
    let clean = |vocab: &[VocabEntry]| polish(HEARD, &Mode::clean(), vocab, Formatting::Plain);
    assert_eq!(clean(&[entry("cell", &[])]), HEARD);
    assert_eq!(
        clean(&[entry("CellCo", &["cell"])]),
        HEARD.replace("cell", "CellCo")
    );
    assert_eq!(clean(&[entry("Kubernetes", &[])]), MEANT);

    let learned = VocabEntry {
        source: VocabSource::Learned,
        ..entry("CellCo", &["cell"])
    };
    assert_eq!(clean(&[learned]), HEARD.replace("cell", "CellCo"));
}

#[test]
fn a_word_that_is_spelled_out_stays() {
    let got = polish(
        "We should cell, C E L L, the old laptops.",
        &Mode::clean(),
        &[],
        Formatting::Smart,
    );
    assert_eq!(got, "We should cell the old laptops.");
}

fn polish_in(place: CodePlace, text: &str) -> String {
    let none = VocabMatcher::default();
    polish_for_place(text, &Mode::clean(), &none, Formatting::Smart, place)
        .unwrap()
        .text
}

#[test]
fn a_coding_app_settles_only_what_the_words_hint_at() {
    let hint = "The bill failed again.";
    assert_eq!(polish_in(CodePlace::Prose, hint), hint);
    assert_eq!(polish_in(CodePlace::Code, hint), "The build failed again.");
    for plain in [
        "He paces around the room.",
        "The bill for the server is due.",
        "We saw a comet.",
        "Lock the file.",
        "How many bar charts are there?",
        "The colonel gave the order.",
    ] {
        assert_eq!(polish_in(CodePlace::Code, plain), plain);
        assert_eq!(polish_in(CodePlace::Terminal, plain), plain);
    }
}

#[test]
fn a_software_word_is_put_right_in_every_mode_but_raw() {
    let heard = "It is slow, it takes a while until it paces.";
    let meant = "It is slow, it takes a while until it pastes.";
    for mode in [
        Mode::clean(),
        Mode::casual(),
        Mode::professional(),
        Mode::prompt(),
    ] {
        let got = polish(heard, &mode, &[], Formatting::Smart);
        assert!(got.contains("until it pastes"), "{got}");
        let ready = prepare_for_model(heard, &mode, &VocabMatcher::default(), Formatting::Smart);
        assert_eq!(ready.text, meant);
    }
    assert_eq!(polish(heard, &Mode::raw(), &[], Formatting::Smart), heard);
    let own = [entry("paces", &[])];
    assert_eq!(
        polish(heard, &Mode::clean(), &own, Formatting::Smart),
        heard
    );
}
