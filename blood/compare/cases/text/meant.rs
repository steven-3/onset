use crate::table::Module;
use crate::text_accept::{Edit, Judged, edited};
use crate::text_letter;
use crate::text_prompts::pair;
use crate::text_vocab::strings;
use crate::texts::{self, Random};

use open_text::meant::{announces_a_slip, build_correction_prompt, meant_by_model};

/// What was heard and what was meant: the tables that say both, and the tests.
fn written() -> Vec<Edit> {
    let mut all = Vec::new();
    for (table, heard) in [
        (include_str!("../../../../fixtures/cleanup/slips.tsv"), 2),
        (include_str!("../../../../fixtures/cleanup/taken-back.tsv"), 4),
    ] {
        for line in table.lines().filter(|line| !line.starts_with('#')) {
            let cells: Vec<&str> = line.split('\t').collect();
            let want = if cells[heard + 1] == "=" { cells[heard] } else { cells[heard + 1] };
            all.push(Edit { raw: cells[heard].to_owned(), wrote: want.to_owned() });
        }
    }
    let said = strings(include_str!("../../../../crates/inflect-text/tests/meant_tests.rs"));
    all.extend(said.windows(2).map(|pair| Edit { raw: pair[0].clone(), wrote: pair[1].clone() }));
    all
}

const SLIPS: &[&str] = &[
    "oh fuck, I meant", "sorry,", "no wait,", "scratch that,", "Scratch that.", "forget it.", "never mind,", "let me start over.", "actually,", "I messed that up,", "no,",
    "in what I just said", "change Friday to Monday", "that's spelled", "S T E P H E N,", "T H O M", "without an h,", "delete that last sentence.", "delete that last function",
    "dictation,", "my bad,", "wait", "rather", "it's not", "won't", "42", "7", "cannot", "her", "it", "Priya", "Start over.", "say that again.", "or", "if", ".", ",", "um,",
];

/// A sentence with an announcement in it, and what a model makes of the two.
fn slipped(n: usize, texts: &[Edit], random: &mut Random) -> Vec<Edit> {
    (0..n)
        .map(|_| {
            let edit = random.pick(texts);
            let mut heard: Vec<&str> = edit.raw.split(' ').collect();
            let mut kept: Vec<&str> = if random.one_in(2) { heard.clone() } else { edit.wrote.split(' ').collect() };
            for _ in 0..random.below(3) {
                // What stands before the announcement goes, and comes again after it.
                let at = random.below(heard.len() + 1);
                let from = at.saturating_sub(random.below(5));
                let again: Vec<&str> = heard[from..at].to_vec();
                let slip = *random.pick(SLIPS);
                heard.splice(at..at, std::iter::once(slip).chain(again));
                if random.one_in(5) {
                    let at = random.below(kept.len() + 1);
                    kept.insert(at, slip);
                }
            }
            let mut wrote = kept.join(" ");
            if random.one_in(2) {
                let times = 1 + random.below(2);
                wrote = edited(&wrote, times, random);
            }
            let mut raw = heard.join(" ");
            if random.one_in(6) {
                raw = edited(&raw, 1, random);
            }
            Edit { raw, wrote }
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let written = written();
    let mut all = slipped(40_000, &written, &mut random);
    // Every word and phrase that announces a slip, with what stood before it gone.
    let words: Vec<String> = [text_letter::listed(module), texts::literals("text.meant.cues")].concat();
    for _ in 0..40_000 {
        let edit = random.pick(&written);
        let said: Vec<&str> = edit.raw.split(' ').take(14).collect();
        let at = 1 + random.below(said.len());
        let from = at.saturating_sub(random.below(5));
        let (word, mark) = (random.pick(&words).clone(), *random.pick(&["", ",", "."]));
        let kept = if random.one_in(4) { word.clone() } else { String::new() };
        all.push(Edit {
            raw: format!("{}{} {word}{} {}", said[..at].join(" "), mark, random.pick(&["", ",", "."]), said[from..].join(" ")),
            wrote: format!("{} {kept} {}", said[..from].join(" "), said[from..].join(" ")),
        });
    }
    all.extend(written);
    let texts = module.some_texts(3_000).into_iter().chain(texts::fixtures()).filter(|text| text.len() < 5_000);
    all.extend(texts.map(|text| {
        let wrote = edited(&text, random.below(4), &mut random);
        Edit { raw: text, wrote }
    }));
    module.case("announces_a_slip", all.iter().map(|edit| edit.raw.clone()), |text| announces_a_slip(text));
    module.case("prompt", all.iter().take(2_000).map(|edit| edit.raw.clone()), |text| pair(build_correction_prompt(text)));
    module.case("meant_by_model", all, |edit| match meant_by_model(&edit.raw, &edit.wrote) {
        Ok(text) => Judged { text: Some(text), reason: None },
        Err(reason) => Judged { text: None, reason: Some(reason.as_str().to_owned()) },
    });
}
