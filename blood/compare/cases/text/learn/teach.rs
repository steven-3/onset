use crate::table::Module;
use crate::text_learn::edits;
use crate::text_vocab::{other_spelling, vocabulary_for};

use inflect_core::{LearnedWord, VocabEntry, VocabSource};
use open_text::learn::CorrectionCandidate;
use open_text::learn::teach::{
    edge_of, forget, is_guard_of, raise_capitals, take_back, teach, teach_asked,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Within {
    phrase: String,
    word: String,
}

#[derive(Serialize, Deserialize)]
struct Lesson {
    entries: Vec<VocabEntry>,
    heard: String,
    meant: String,
    inserted: String,
}

#[derive(Serialize)]
struct Taught {
    learned: Option<LearnedWord>,
    entries: Vec<VocabEntry>,
    /// What is left after `forget`.
    left: Vec<VocabEntry>,
}

#[derive(Serialize)]
struct TakenBack {
    term: Option<String>,
    entries: Vec<VocabEntry>,
}

fn change(lesson: &Lesson) -> CorrectionCandidate {
    CorrectionCandidate {
        heard: lesson.heard.clone(),
        replacement: lesson.meant.clone(),
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut inputs = Vec::new();
    for text in module.some_texts(10_000) {
        let words: Vec<&str> = text.split(' ').collect();
        let from = random.below(words.len());
        let phrase = words[from..(from + 1 + random.below(4)).min(words.len())].join(" ");
        let word = match random.below(4) {
            0 => words[from].to_owned(),
            1 => words[from].to_uppercase(),
            2 => phrase.split(' ').next_back().unwrap().to_lowercase(),
            _ => phrase.chars().skip(random.below(6)).collect(),
        };
        inputs.push(Within { phrase, word });
    }
    module.case("edge_of", inputs, |i| {
        edge_of(&i.phrase, &i.word).map(|(before, behind)| [before.to_owned(), behind.to_owned()])
    });

    let mut lessons = |n: usize| -> Vec<Lesson> {
        edits(n, &mut random)
            .into_iter()
            .map(|edit| {
                let mut entries = vocabulary_for(&edit.inserted, &mut random);
                // Often the vocabulary has one of the two already.
                if let Some(entry) = entries.first_mut() {
                    match random.below(6) {
                        0 => entry.term = edit.meant.clone(),
                        1 => entry.term = edit.heard.clone(),
                        2 => entry.heard_as.push(edit.heard.clone()),
                        3 => {
                            entry.term = edit.meant.clone();
                            entry.heard_as.push(edit.heard.clone());
                            entry.in_names.push(edit.heard.clone());
                        }
                        4 => {
                            entry.source = VocabSource::Learned;
                            entry.term = other_spelling(&edit.heard, &mut random).to_lowercase();
                        }
                        _ => {}
                    }
                }
                Lesson {
                    entries,
                    heard: edit.heard,
                    meant: edit.meant,
                    inserted: edit.inserted,
                }
            })
            .collect()
    };
    let after = |learned: Option<LearnedWord>, entries: Vec<VocabEntry>| {
        let mut left = entries.clone();
        if let Some(learned) = &learned {
            forget(&mut left, learned);
        }
        Taught {
            learned,
            entries,
            left,
        }
    };
    module.case("teach", lessons(30_000), |lesson| {
        let mut entries = lesson.entries.clone();
        let learned = teach(&mut entries, &change(lesson), &lesson.inserted);
        after(learned, entries)
    });
    module.case("teach_asked", lessons(30_000), |lesson| {
        let mut entries = lesson.entries.clone();
        let learned = teach_asked(&mut entries, &change(lesson), &lesson.inserted);
        after(learned, entries)
    });
    // The user writes back what they said in the place of the term.
    module.case("take_back", lessons(20_000), |lesson| {
        let mut entries = lesson.entries.clone();
        let change = CorrectionCandidate {
            heard: entries
                .first()
                .map_or_else(String::new, |entry| entry.term.clone()),
            replacement: lesson.heard.clone(),
        };
        let term = take_back(&mut entries, &change, &lesson.inserted);
        TakenBack { term, entries }
    });
    module.case("raise_capitals", lessons(20_000), |lesson| {
        let mut entries = lesson.entries.clone();
        raise_capitals(&mut entries, &lesson.inserted);
        entries
    });
    module.case("is_guard_of", lessons(20_000), |lesson| {
        let guards = lesson.entries.iter().flat_map(|entry| {
            entry
                .in_names
                .iter()
                .map(|phrase| is_guard_of(phrase, entry))
                .chain([
                    is_guard_of(&lesson.heard, entry),
                    is_guard_of(&format!("{} {}", lesson.meant, lesson.heard), entry),
                ])
        });
        guards.collect::<Vec<_>>()
    });
}
