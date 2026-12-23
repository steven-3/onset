//! Words that sound the same, where the mode, the language or the vocabulary decides. What the
//! sentence decides is in `fixtures/cleanup/word-rules.tsv`.

use inflect_core::{Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{Formatting, VocabMatcher, polish_with_rules, prepare_for_model};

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
fn every_mode_but_raw_writes_the_word_that_was_meant() {
    for mode in Mode::built_in() {
        let got = polish(HEARD, &mode, &[], Formatting::Plain);
        let has_meant = got.to_lowercase().contains("should sell the old laptops");
        assert_eq!(has_meant, mode != Mode::raw(), "{}: {got}", mode.name);
    }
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
