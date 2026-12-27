use crate::table::Module;
use crate::text_accept::{Edit, Judged, MODES, edited, edits, formatting, mode, test_texts};

use inflect_core::ModeKind;
use open_text::accept::cuts::{
    ModelRewrite, cuts_from_model, is_messy, leaves_out_a_sentence, loses_more_than_talk, may_all_go, model_may_cut,
    rewrite_from_model,
};
use serde::{Deserialize, Serialize};

/// What a model leaves out, and what looks like it and says something.
const TALK: &[&str] = &[
    "you know,", ", you know,", "you know what I mean?", "you know", "like", "like,", ", like,", "basically", "basically,", "honestly,",
    "literally", "obviously,", "yeah,", "yeah", ", yeah,", "okay,", "oh yeah,", ", right?", "right?", "kind of", "sort of", "I mean,", "I guess",
    "and yeah,", "but", "and", "so", "if", "the", "I", "it's", "to", "can", "when you", "actually,", "no wait,", "—", ";", "\"", "not",
];

#[derive(Clone, Serialize, Deserialize)]
struct Rewritten {
    raw: String,
    wrote: String,
    rules: String,
    mode: String,
    formatting: u8,
}

#[derive(Serialize, Deserialize)]
struct Piece {
    text: String,
    from: usize,
    to: usize,
}

pub fn seen(rewrite: ModelRewrite) -> Judged {
    match rewrite {
        ModelRewrite::Whole(text) => Judged { text: Some(text), reason: None },
        ModelRewrite::Part { text, reason } => Judged { text: Some(text), reason: Some(reason.as_str().to_owned()) },
        ModelRewrite::Refused(reason) => Judged { text: None, reason: Some(reason.as_str().to_owned()) },
    }
}

/// Texts with talk and starts said twice in them, and the same without some of it.
pub fn talked(module: &Module, n: usize) -> Vec<Edit> {
    let mut random = module.random();
    let long: Vec<String> = test_texts().into_iter().filter(|text| text.contains(' ') && text.len() < 2_000).collect();
    let mut all = Vec::new();
    for _ in 0..n {
        let times = random.below(2);
        let from = edited(random.pick(&long), times, &mut random);
        let words: Vec<&str> = from.split(' ').collect();
        let mut raw: Vec<&str> = Vec::new();
        let mut kept: Vec<&str> = Vec::new();
        for (at, word) in words.iter().enumerate() {
            if random.one_in(words.len().clamp(4, 12)) {
                let talk: Vec<&str> = if random.one_in(2) {
                    random.pick(TALK).split(' ').collect()
                } else {
                    // The start of what comes, said twice.
                    let to = (at + 1 + random.below(5)).min(words.len());
                    words[at..to].to_vec()
                };
                raw.extend(&talk);
                if random.one_in(4) {
                    kept.extend(&talk);
                }
            }
            raw.push(word);
            if !random.one_in(40) {
                kept.push(word);
            }
        }
        let mut wrote = kept.join(" ");
        if random.one_in(3) {
            wrote = edited(&wrote, 1, &mut random);
        }
        all.push(Edit { raw: raw.join(" "), wrote });
    }
    all
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut edits = edits(module, 8_000);
    edits.extend(talked(module, 25_000));
    // Both sides take seconds to look through a few thousand words that are all gone.
    edits.retain(|edit| edit.raw.len() < 6_000);
    module.case("leaves_out_a_sentence", edits.iter().cloned(), |edit| leaves_out_a_sentence(&edit.raw, &edit.wrote));
    module.case("loses_more_than_talk", edits.iter().cloned(), |edit| loses_more_than_talk(&edit.raw, &edit.wrote));
    module.case("is_messy", edits.iter().map(|edit| edit.raw.clone()), |text| is_messy(text));
    for (name, mode) in [
        ("clean_may_cut", ModeKind::Clean),
        ("prompt_may_cut", ModeKind::Prompt),
        ("professional_may_cut", ModeKind::Professional),
    ] {
        module.case(name, edits.iter().map(|edit| edit.raw.clone()), |text| model_may_cut(text, &mode));
    }
    for (name, mode) in [("cuts_for_clean", ModeKind::Clean), ("cuts_for_prompt", ModeKind::Prompt)] {
        module.case(name, edits.iter().cloned(), |edit| seen(cuts_from_model(&edit.raw, &edit.wrote, &mode)));
    }
    let pieces = edits.iter().filter(|edit| edit.raw.contains(' ')).map(|edit| {
        let places: Vec<usize> = edit.raw.match_indices(' ').map(|(at, _)| at).collect();
        let at = random.below(places.len());
        let from = if random.one_in(5) { 0 } else { places[at] + 1 };
        let to = places.get(at + 1 + random.below(4)).copied().unwrap_or(edit.raw.len());
        Piece { text: edit.raw.clone(), from, to }
    });
    module.case("may_all_go", pieces.collect::<Vec<_>>(), |piece| may_all_go(&piece.text, piece.from, piece.to));
    let rewritten = edits.iter().map(|edit| Rewritten {
        raw: edit.raw.clone(),
        wrote: edit.wrote.clone(),
        rules: if random.one_in(3) { edited(&edit.raw, 1, &mut random) } else { edit.raw.clone() },
        mode: (*random.pick(MODES)).to_owned(),
        formatting: u8::from(random.one_in(6)) + u8::from(random.one_in(6)),
    });
    module.case("rewrite_from_model", rewritten.collect::<Vec<_>>(), |it| {
        seen(rewrite_from_model(&it.raw, &it.wrote, &it.rules, &mode(&it.mode), formatting(it.formatting)))
    });
}
