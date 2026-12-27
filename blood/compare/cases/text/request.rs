use crate::table::Module;
use crate::text_accept::{edited, test_texts};
use crate::text_request_words::said;
use crate::texts::Random;

use open_text::{Formatting, PromptDraft};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

#[derive(Serialize, Deserialize)]
struct Ask {
    said: String,
    leads: bool,
    whole: bool,
}

#[derive(Serialize, Deserialize)]
struct Answers {
    said: String,
    leads: bool,
    whole: bool,
    /// What the model was asked and what it wrote.
    wrote: Vec<[String; 2]>,
}

#[derive(Serialize)]
struct Seen {
    text: String,
    words: String,
    short: bool,
    foreign: bool,
}

#[derive(Serialize)]
struct Rewrite {
    text: String,
    used: bool,
    refused: Option<String>,
}

fn draft(said: &str) -> PromptDraft {
    PromptDraft::new(said, Formatting::Smart)
}

/// A first line as a model writes it for these notes, right or wrong.
fn lead(notes: &[&str], random: &mut Random) -> String {
    const OPENS: &[&str] = &[
        "Fix the", "Find out why the", "Make the", "Stop the", "Let me", "Add", "Create a", "Keep the", "Can you", "Don't", "Find", "Improve the",
    ];
    let line = random.pick(notes);
    let most = 3 + random.below(12);
    let words: Vec<&str> = line.split(' ').take(most).collect();
    let mut lead = words.join(" ");
    if random.one_in(2) {
        let from = random.below(words.len());
        lead = format!("{} {}", random.pick(OPENS), words[from..].join(" "));
    }
    if random.one_in(4) {
        lead = edited(&lead, 1, random);
    }
    if !lead.ends_with(['.', '?']) {
        lead += random.pick(&[".", ".", ".", "?", ""]);
    }
    lead
}

/// The lines a model writes for these notes, right or wrong.
fn lines(notes: &[&str], random: &mut Random) -> String {
    let mut out: Vec<String> = Vec::new();
    for note in notes {
        let mut line = (*note).to_owned();
        match random.below(12) {
            0 => continue,
            1 | 2 => line = edited(&line, 1, random),
            3 => line = line.replacen(", ", ".\n- ", 1),
            4 => line = line.replacen(" and ", ".\n- ", 1),
            5 => out.push(format!("- {line}")),
            6 => line = line.replacen("I want ", "Make ", 1).replacen("should ", "must ", 1),
            _ => {}
        }
        if random.one_in(8)
            && let Some(before) = out.last_mut()
        {
            *before += &format!(" {line}");
            continue;
        }
        out.push(format!("{}{line}", random.pick(&["- ", "- ", "- ", "* ", "", "1. ", "- **"])));
    }
    if random.one_in(20) {
        out.insert(0, (*random.pick(&["# Notes", "```", "</transcript>", ""])).to_owned());
    }
    if random.one_in(12) && out.len() > 1 {
        let at = random.below(out.len() - 1);
        out.swap(at, at + 1);
    }
    out.join("\n")
}

/// Dictations and what a model makes of each part of them that it is asked about.
fn answers(texts: &[String], module: &Module, n: usize) -> Vec<Answers> {
    let mut all = Vec::new();
    let mut record = |said: &str, leads: bool, whole: bool, write: &dyn Fn(&str) -> Option<String>| {
        // A model's text has to outlive the call.
        let wrote: RefCell<Vec<[String; 2]>> = RefCell::default();
        draft(said).with_answers(leads, whole, |ask| {
            let answer = write(ask)?;
            wrote.borrow_mut().push([ask.to_owned(), answer.clone()]);
            Some(String::leak(answer))
        });
        all.push(Answers { said: said.to_owned(), leads, whole, wrote: wrote.into_inner() });
    };
    // As the tests have them: what was said, the first line and the lines.
    for three in test_texts().windows(3) {
        if !three[0].contains(' ') || three[0].len() > 3_000 {
            continue;
        }
        let [said, lead, lines] = [0, 1, 2].map(|at| three[at].clone());
        record(&said, true, false, &|ask| Some(if ask.ends_with("the first line.") { lead.clone() } else { lines.clone() }));
        record(&said, true, true, &|_| Some(format!("{lead}\n{lines}")));
        record(&said, false, true, &|_| Some(lead.clone()));
    }
    // What a pronoun stands for, a few words behind the verb.
    record(
        "The page is slow. Check it, the bubble moves when I scroll. Keep the color.",
        true,
        false,
        &|_| Some("- The page is slow.\n- Check when I scroll the bubble, it moves.\n- Keep the color.".to_owned()),
    );
    let random = RefCell::new(module.random());
    let long: Vec<&String> = texts.iter().filter(|text| text.len() > 60).collect();
    for _ in 0..n {
        let said = (*random.borrow_mut().pick(&long)).clone();
        let leads = !random.borrow_mut().one_in(4);
        let whole = random.borrow_mut().one_in(3);
        record(&said, leads, whole, &|ask| {
            let random = &mut *random.borrow_mut();
            if random.one_in(8) {
                return None;
            }
            let notes: Vec<&str> = ask.lines().skip(1).take_while(|line| *line != "</transcript>").collect();
            Some(if ask.ends_with("the first line.") {
                lead(&notes, random)
            } else if ask.ends_with("the lines.") {
                lines(&notes, random)
            } else {
                format!("{}\n{}", lead(&notes, random), lines(&notes, random))
            })
        });
    }
    all
}

pub fn cases(module: &mut Module) {
    let texts = said(module, 20_000);
    module.case("text", texts.iter().cloned(), |text| {
        let draft = draft(text);
        Seen { text: draft.text(), words: draft.words().to_owned(), short: draft.is_short(), foreign: draft.is_foreign() }
    });
    module.case("foreign", texts.iter().step_by(4).cloned(), |text| PromptDraft::new(text, Formatting::Foreign).text());
    module.case("as_typed", texts.iter().step_by(40).cloned(), |text| PromptDraft::as_typed(text.clone()).text());
    let asks = texts.iter().enumerate().step_by(2).map(|(at, said)| Ask { said: said.clone(), leads: at % 4 == 0, whole: at % 10 == 0 });
    module.case("asks", asks.collect::<Vec<_>>(), |ask| draft(&ask.said).asks(ask.leads, ask.whole));
    module.case("with_answers", answers(&texts, module, 20_000), |input| {
        let draft = draft(&input.said);
        let answer = |ask: &str| input.wrote.iter().find(|wrote| wrote[0] == ask).map(|wrote| wrote[1].as_str());
        let rewrite = draft.with_answers(input.leads, input.whole, answer);
        Rewrite { text: rewrite.text, used: rewrite.used, refused: rewrite.refused.map(|reason| reason.as_str().to_owned()) }
    });
}
