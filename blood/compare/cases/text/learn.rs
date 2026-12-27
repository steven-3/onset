use crate::table::Module;
use crate::text_vocab::{other_spelling, tests, vocabulary_for};
use crate::texts::{self, Random};

use inflect_core::VocabEntry;
use open_text::learn::{CorrectionCandidate, MergeOutcome, extract_correction, merge_correction};
use serde::{Deserialize, Serialize};

/// What Onset wrote, and what somebody made of it: `heard` became `meant`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Edit {
    pub inserted: String,
    pub edited: String,
    pub heard: String,
    pub meant: String,
}

const NAMES: &[&str] = &[
    "Katelyn",
    "Kaitlyn",
    "Steven",
    "Stephen",
    "Marc",
    "Grok",
    "Claude",
    "NoteSector",
    "PostHog",
    "Kubernetes",
    "ripgrep",
    "Priya",
    "José",
    "Zoë",
    "T3 Code",
    "Ada Smith",
    "ESLint",
    "Vexera",
    "TypeScript",
    "résumé",
    "Termin",
    "Grace",
    "Vercel",
    "Alyssa's",
    "GitHub",
];

/// The sentences of the tests with one or two words changed the way people change them, and those of
/// the table of edits as they are.
pub fn edits(n: usize, random: &mut Random) -> Vec<Edit> {
    let table = include_str!("../../../../crates/inflect-text/tests/data/edits.txt");
    let mut all = Vec::new();
    let mut sentences: Vec<String> = tests();
    for line in table
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
    {
        let cells: Vec<&str> = line.split('|').collect();
        let (heard, meant) = cells[2].split_once('>').unwrap_or(("", ""));
        all.push(Edit {
            inserted: cells[0].to_owned(),
            edited: cells[1].to_owned(),
            heard: heard.to_owned(),
            meant: meant.to_owned(),
        });
        sentences.push(cells[0].to_owned());
    }
    sentences.retain(|text| text.contains(' ') && text.len() < 400);
    let names: Vec<&str> = include_str!("../../../../crates/inflect-text/data/peoples_names.txt")
        .lines()
        .step_by(7)
        .collect();
    for _ in 0..n {
        let mut words: Vec<String> = random
            .pick(&sentences)
            .split(' ')
            .map(str::to_owned)
            .collect();
        let at = random.below(words.len());
        let to = (at + 1 + random.below(3) / 2).min(words.len());
        let mut heard = words[at..to].join(" ");
        let mut meant = match random.below(5) {
            0 => (*random.pick(NAMES)).to_owned(),
            1 => {
                let name = *random.pick(&names);
                heard = other_spelling(name, random);
                let first = name.chars().next().unwrap().to_uppercase();
                first.chain(name.chars().skip(1)).collect()
            }
            2 => {
                let name = *random.pick(NAMES);
                heard = other_spelling(name, random);
                name.to_owned()
            }
            3 => heard.replace(' ', ""),
            _ => heard.clone(),
        };
        if random.one_in(2) {
            meant = other_spelling(&meant, random);
        }
        if random.one_in(12) {
            meant += random.pick(&["'s", "’s", "s", ".", ","]);
        }
        words.splice(at..to, [heard.clone()]);
        let inserted = words.join(" ");
        words[at] = meant.clone();
        if random.one_in(6) {
            let at = random.below(words.len());
            words.insert(
                at,
                random
                    .pick(&["please", "Dana", "more\n", "two"])
                    .to_string(),
            );
        }
        all.push(Edit {
            inserted,
            edited: words.join(" "),
            heard,
            meant,
        });
    }
    all
}

#[derive(Serialize, Deserialize)]
struct Merge {
    entries: Vec<VocabEntry>,
    heard: String,
    meant: String,
}

#[derive(Serialize)]
pub struct Correction {
    heard: String,
    replacement: String,
}

pub fn correction(found: CorrectionCandidate) -> Correction {
    Correction {
        heard: found.heard,
        replacement: found.replacement,
    }
}

#[derive(Serialize)]
struct Merged {
    outcome: String,
    entries: Vec<VocabEntry>,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let edits = edits(40_000, &mut random);
    let merges: Vec<Merge> = edits
        .iter()
        .take(15_000)
        .map(|edit| Merge {
            entries: vocabulary_for(&edit.inserted, &mut random),
            heard: edit.heard.clone(),
            meant: edit.meant.clone(),
        })
        .collect();
    let mut pairs = edits;
    let odd = texts::with_changed_copies(module.literals().to_vec(), 5_000, &mut random);
    pairs.extend(odd.windows(2).map(|pair| Edit {
        inserted: pair[0].clone(),
        edited: pair[1].clone(),
        heard: String::new(),
        meant: String::new(),
    }));
    module.case("extract_correction", pairs, |edit| {
        extract_correction(&edit.inserted, &edit.edited)
            .unwrap()
            .map(correction)
    });
    module.case("merge_correction", merges, |merge| {
        let mut entries = merge.entries.clone();
        let mut outcome = String::new();
        // Twice, so that the second finds the first, and once with another case.
        for meant in [
            merge.meant.clone(),
            merge.meant.clone(),
            merge.meant.to_uppercase(),
        ] {
            let candidate = CorrectionCandidate {
                heard: merge.heard.clone(),
                replacement: meant,
            };
            outcome += &match merge_correction(&mut entries, &candidate) {
                MergeOutcome::AddedAlias { entry_id } => format!("alias {entry_id}|"),
                MergeOutcome::CreatedEntry { entry_id } => format!("created {entry_id}|"),
                MergeOutcome::AlreadyPresent { entry_id } => format!("present {entry_id}|"),
            };
        }
        Merged { outcome, entries }
    });
}
