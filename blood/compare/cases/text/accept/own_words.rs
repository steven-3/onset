use crate::table::Module;
use crate::text_accept::edits;

use open_text::accept::own_words::{changes_what_was_said, line_up};
use open_text::accept::prompt::{lower_words, without_fluff};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Edit {
    said: String,
    fluff: Vec<bool>,
    wrote: String,
}

#[derive(Serialize, Deserialize)]
struct Words {
    said: Vec<String>,
    wrote: Vec<String>,
}

/// Which bytes `without_fluff` cuts, but for the spaces, which the module never asks about.
fn fluff_in(raw: &str, listed: bool) -> Vec<bool> {
    let left = without_fluff(raw, listed);
    let mut cut = Vec::with_capacity(raw.len());
    for (was, is) in raw.chars().zip(left.chars()) {
        cut.extend(vec![was != is; was.len_utf8()]);
    }
    cut
}

pub fn cases(module: &mut Module) {
    let edits = edits(module, 40_000);
    let words = edits.iter().map(|edit| Words {
        said: lower_words(&edit.raw),
        wrote: lower_words(&edit.wrote),
    });
    let mut words: Vec<Words> = words.collect();
    let long = |n: usize| (0..n).map(|k| (k * k % 97).to_string()).collect::<Vec<_>>();
    for (n, m) in [(0, 0), (0, 9), (2_100, 2_001), (900, 70), (3, 5_000)] {
        words.push(Words { said: long(n), wrote: long(m).into_iter().rev().collect() });
    }
    module.case("line_up", words, |words| line_up(&words.said, &words.wrote));
    let edits = edits.into_iter().enumerate().map(|(at, edit)| Edit {
        fluff: fluff_in(&edit.raw, at % 4 == 0),
        said: edit.raw,
        wrote: edit.wrote,
    });
    module.case("changes_what_was_said", edits, |edit| {
        changes_what_was_said(&edit.said, &edit.fluff, &edit.wrote).map(|reason| reason.as_str())
    });
}
