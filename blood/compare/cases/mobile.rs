use crate::table::Module;
use crate::text_accept::edited;
use crate::text_vocab::vocabulary_for;

use inflect_mobile::{CleanText, Correction, RewriteRequest, Term, TextEngine, learn_correction, modes, setting_labels, words};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Word {
    id: String,
    term: String,
    heard_as: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Setup {
    vocabulary: Vec<Word>,
    smart_formatting: bool,
    language: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Said {
    setup: Setup,
    mode: String,
    heard: String,
    /// What a model wrote, for a mode that asks one.
    answer: String,
}

const MODES: &[&str] = &["casual", "clean", "professional", "professional", "prompt", "raw", "from-the-future", ""];
const LANGUAGES: &[Option<&str>] = &[Some("en-US"), Some("en-GB"), Some("EN"), Some("de-DE"), Some("fr-FR"), Some("ja-JP"), Some("é"), Some(""), None];

fn engine(setup: &Setup) -> TextEngine {
    let vocabulary = setup.vocabulary.iter().cloned();
    let vocabulary = vocabulary.map(|word| Term { id: word.id, term: word.term, heard_as: word.heard_as });
    TextEngine::new(vocabulary.collect(), setup.smart_formatting, setup.language.clone())
}

fn clean(clean: CleanText) -> Value {
    json!({ "text": clean.text, "matchedTerms": clean.matched_terms })
}

fn request(asked: &RewriteRequest) -> Value {
    json!({ "instructions": asked.instructions, "prompt": asked.prompt, "source": asked.source })
}

fn written(said: &Said) -> Value {
    let engine = engine(&said.setup);
    let asked = engine.rewrite_request(said.heard.clone(), said.mode.clone());
    let source = asked.as_ref().map_or(&said.heard, |asked| &asked.source).clone();
    json!({
        "clean": clean(engine.clean(said.heard.clone(), said.mode.clone())),
        "hints": engine.hints(),
        "request": asked.as_ref().map(request),
        "rewritten": engine.accept_rewrite(source, said.answer.clone(), said.mode.clone()),
    })
}

#[derive(Clone, Serialize, Deserialize)]
struct Edit {
    inserted: String,
    edited: String,
}

fn fixed() -> Value {
    let words = words();
    json!({
        "words": {
            "listening": words.listening, "rewriting": words.rewriting, "textInserted": words.text_inserted,
            "copiedToClipboard": words.copied_to_clipboard, "notPasted": words.not_pasted, "cancelled": words.cancelled,
            "historyOff": words.history_off, "historyEmpty": words.history_empty, "searchHistory": words.search_history,
            "today": words.today, "yesterday": words.yesterday, "copy": words.copy, "copied": words.copied,
            "delete": words.delete, "fixWord": words.fix_word, "whatYouSaid": words.what_you_said,
            "dictation": words.dictation, "history": words.history,
        },
        "modes": modes().into_iter().map(|mode| json!({
            "id": mode.id, "name": mode.name, "summary": mode.summary, "example": mode.example, "rewrites": mode.rewrites,
        })).collect::<Vec<_>>(),
        "labels": setting_labels().into_iter().map(|one| json!({ "id": one.id, "label": one.label, "help": one.help })).collect::<Vec<_>>(),
    })
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    module.case("fixed", [0_u8], |_| fixed());

    let mut texts = module.texts();
    // A long text without a word that stays takes both sides seconds.
    texts.retain(|text| text.len() < 6_000);
    let said: Vec<Said> = texts
        .iter()
        .map(|heard| {
            let vocabulary = vocabulary_for(heard, &mut random);
            let vocabulary = vocabulary.into_iter().map(|entry| Word { id: entry.id.0, term: entry.term, heard_as: entry.heard_as });
            let setup = Setup {
                vocabulary: vocabulary.collect(),
                smart_formatting: !random.one_in(5),
                language: random.mostly(&LANGUAGES[..1], LANGUAGES).map(str::to_owned),
            };
            let mode = (*random.pick(MODES)).to_owned();
            let asked = engine(&setup).rewrite_request(heard.clone(), mode.clone());
            let source = asked.map_or_else(|| heard.clone(), |asked| asked.source);
            let answer = edited(&source, random.below(3), &mut random);
            Said { setup, mode, heard: heard.clone(), answer }
        })
        .collect();
    module.case("written", said.iter().cloned(), written);

    let edits = texts.iter().filter(|text| text.len() < 400).take(20_000);
    let edits: Vec<Edit> = edits.map(|text| Edit { inserted: text.clone(), edited: edited(text, 1, &mut random) }).collect();
    module.case("learn", edits, |edit| {
        learn_correction(edit.inserted.clone(), edit.edited.clone()).map(|Correction { heard, term }| json!({ "heard": heard, "term": term }))
    });
}
