//! A whole recording from the sound to the transcript, with a scripted recognizer in place of
//! transcribe.cpp: what is cut away, raised, asked for and asked again.

use crate::core_voice::{samples, spoken};
use crate::stt_vad::dictation;
use crate::table::Module;
use inflect_core::{SttEngine, SttOptions};
use open_stt::native::{NativeConfig, NativeSttEngine};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Recording {
    /// The name of the file says what the model can.
    model: String,
    sound: Vec<i16>,
    trims: bool,
    opts: SttOptions,
}

fn transcribed(it: &Recording) -> Value {
    let mut engine = NativeSttEngine::with_config(NativeConfig { trim_silence: it.trims, ..NativeConfig::default() });
    engine.load(Path::new(&it.model)).unwrap();
    let info = engine.loaded_info().unwrap().clone();
    match engine.transcribe(&samples(&it.sound), &it.opts) {
        Ok(it) => json!({"info": info, "transcript": {"text": it.text, "segments": it.segments, "language": it.language, "audio_ms": it.audio_ms, "infer_ms": 0}, "said": ""}),
        Err(why) => json!({"info": info, "transcript": null, "said": why.to_string()}),
    }
}

const MODELS: &[&str] = &[
    "/m/cohere_v2.languages.vocabulary.context.style.gguf",
    "/m/parakeet.streams.vocabulary.times.gguf",
    "/m/whisper.languages.vocabulary.context.gguf",
    "/m/whisper.gguf",
    "/m/cohere_v2.languages.times.gguf",
    "/m/other.languages.context.style.gguf",
];
const LANGUAGES: &[Option<&str>] = &[None, Some("en"), Some("de"), Some("zh"), Some("auto"), Some(" EN "), Some("en-US"), Some("tl"), Some("fil"), Some("ja"), Some(""), Some("klingon")];
const NAMES: &[&str] = &["Marc", "Onset", "<|en|>", "a[b", "Größe", "tab\there", "", "你好"];

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let said = spoken();
    let all: Vec<Recording> = (0..420)
        .map(|_| {
            let some = |random: &mut crate::texts::Random| (0..random.below(4)).map(|_| (*random.pick(NAMES)).to_owned()).collect::<Vec<_>>();
            let long = *random.mostly(&[1, 2, 3, 5], &[0, 31]);
            let mut sound = dictation(&said, long, &mut random);
            match random.below(12) {
                0 => sound.clear(),
                1 => sound.iter_mut().for_each(|s| *s = 0),
                2 => sound.truncate(1_600),
                _ => {}
            }
            Recording {
                model: (*random.pick(MODELS)).to_owned(),
                sound,
                trims: !random.one_in(5),
                opts: SttOptions {
                    language: random.pick(LANGUAGES).map(str::to_owned),
                    hints: some(&mut random),
                    names: some(&mut random),
                    word_timings: random.one_in(2),
                    without_slips: random.one_in(2),
                    live_preview: random.one_in(2),
                },
            }
        })
        .collect();
    module.case("transcribed", all, transcribed);
}
