use crate::table::Module;

use open_text::smart::words::{Out, Word, push_capitalized, split};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct Seen {
    parts: [String; 4],
    ends_sentence: bool,
    ends_clause: bool,
    starts_line: bool,
    starts_upper: bool,
}

fn seen(word: &Word<'_>) -> Seen {
    Seen {
        parts: [word.gap, word.lead, word.core, word.trail].map(str::to_owned),
        ends_sentence: word.ends_sentence(),
        ends_clause: word.ends_clause(),
        starts_line: word.starts_line(),
        starts_upper: word.starts_upper(),
    }
}

/// `text` written again with something done after each word, by the digits of `steps`.
#[derive(Serialize, Deserialize)]
struct Written {
    text: String,
    steps: Vec<u8>,
}

#[derive(Serialize)]
struct Wrote {
    text: String,
    figures: usize,
    line: String,
}

fn written(input: &Written) -> Wrote {
    let mut out = Out::with_capacity(input.text.len());
    let mut figures = 0;
    for (at, word) in split(&input.text).iter().enumerate() {
        match input.steps[at % input.steps.len()] {
            0 => out.word_starting_line(word),
            1 => out.line_break(1),
            2 => out.line_break(2),
            3 => out.trim_end_matches(&[',', ';', '”']),
            4 => out.push(word.core),
            _ => out.word(word),
        }
        figures += usize::from(out.ends_in_a_figure());
    }
    let line = out.current_line().to_owned();
    Wrote {
        text: out.finish(),
        figures,
        line,
    }
}

pub fn cases(module: &mut Module) {
    let texts = module.texts();
    module.case("split", texts.iter().cloned(), |text| {
        split(text).iter().map(seen).collect::<Vec<_>>()
    });
    let mut random = module.random();
    let inputs: Vec<Written> = texts
        .iter()
        .map(|text| Written {
            text: text.clone(),
            steps: (0..1 + random.below(9))
                .map(|_| random.below(12) as u8)
                .collect(),
        })
        .collect();
    module.case("written", inputs, written);
    module.case("push_capitalized", texts, |text| {
        let mut out = String::from("é ");
        push_capitalized(&mut out, text);
        out
    });
}
