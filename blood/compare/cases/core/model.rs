use crate::table::Module;
use inflect_core::{
    DownloadProgress, InstalledModel, LanguageModels, ModelBenchmarks, ModelCapabilities, ModelId,
    is_made_for_dictation, language_model,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Wanted {
    installed: Vec<InstalledModel>,
    chosen: Option<ModelId>,
    instructions: bool,
}

const INSTALLED: &[&str] = &[
    r#"{"spec":{"id":"speech-1","kind":"Speech","name":"Speech","source":{"HuggingFace":{"repo":"a/b","revision":"main","filename":"m.gguf"}},"sha256":"ab","size_bytes":5000000000,"license":"MIT","languages":["en","nl-NL"],"capabilities":{"vocabulary_hints":true,"word_timings":true,"streaming":false},"description":"Fast","recommended":true,"benchmarks":{"label":"Ours","word_errors":31,"reference_words":1000,"median_infer_ms":80}},"path":"/m/speech.gguf","size_bytes":5000000000,"sha256":null,"installed_at":1780000000}"#,
    r#"{"spec":{"id":"writer-1","kind":"Llm","name":"Writer","source":{"Url":{"url":"https://example.com/m"}},"size_bytes":1,"license":"MIT"},"path":"/m/writer.gguf","size_bytes":1,"sha256":"cd","installed_at":0}"#,
    r#"{"spec":{"id":"writer-2","kind":"Llm","name":"Writer","source":{"LocalFile":{"path":"/m/x"}},"size_bytes":1,"license":"MIT","recommended":true,"benchmarks":{}},"path":"/m/OpenWhispr-text-edit-2.gguf","size_bytes":1,"sha256":"cd","installed_at":0}"#,
    r#"{"spec":{"id":"who","kind":"Speaker","name":"Who","source":{"Url":{"url":"https://example.com/m"}},"size_bytes":1,"license":"MIT","sha256":null,"description":null,"benchmarks":null},"path":"openwhispr-text-edit-1.gguf","size_bytes":1,"sha256":"cd","installed_at":0}"#,
];

pub fn cases(module: &mut Module) {
    let files = |list: &[&str]| -> Vec<String> { list.iter().map(ToString::to_string).collect() };
    module.saved::<InstalledModel>("installed", &files(INSTALLED), 30_000);
    let progress = [
        r#"{"model_id":"m","downloaded_bytes":5,"total_bytes":10,"phase":"Downloading"}"#,
        r#"{"model_id":"m","downloaded_bytes":5,"total_bytes":null,"phase":{"Failed":{"message":"no \u00e9"}}}"#,
    ];
    module.saved::<DownloadProgress>("progress", &files(&progress), 10_000);
    let benchmarks = [r#"{"label":"Ours","word_errors":31,"reference_words":1000}"#];
    let mut random = module.random();
    let mut rates = module.values::<ModelBenchmarks>(&benchmarks, 2_000);
    rates.extend((0..5_000).map(|_| ModelBenchmarks {
        word_errors: Some(random.below(5_000) as u32),
        reference_words: Some(random.below(5_000) as u32),
        ..ModelBenchmarks::default()
    }));
    module.case("error_rate", rates, ModelBenchmarks::word_error_rate);
    let mut paths = module.texts();
    let ends = ["", "/", "/.", "/..", "/./", "//", "\\", "x/OPENWHISPR-Text-Edit-/"];
    paths.extend((0..5_000).map(|_| {
        let place = random.pick(&["", "/", "/a/b/", "./", "a/../", "C:\\"]);
        let name = random.pick(&["openwhispr-text-edit-1.gguf", "OpenWhispr-Text-Edit-", ".", ".."]);
        format!("{place}{name}{}", random.pick(&ends))
    }));
    module.case("made_for_dictation", paths, |path| {
        is_made_for_dictation(Path::new(path))
    });
    let every = (0..8).map(|n| ModelCapabilities {
        vocabulary_hints: n & 1 > 0,
        word_timings: n & 2 > 0,
        streaming: n & 4 > 0,
    });
    module.case("can_leave_out_others", every, |c| c.can_leave_out_others());
    let models = module.values::<InstalledModel>(INSTALLED, 2_000);
    let wanted = |random: &mut crate::texts::Random| -> Vec<Wanted> {
        let mut one = || Wanted {
            installed: (0..random.below(6))
                .map(|_| {
                    let mut model = random.pick(&models).clone();
                    model.spec.recommended = random.one_in(3);
                    model
                })
                .collect(),
            chosen: random.one_in(2).then(|| random.pick(&models).spec.id.clone()),
            instructions: random.one_in(2),
        };
        (0..10_000).map(|_| one()).collect()
    };
    module.case("language_model", wanted(&mut random), |w| {
        let found = language_model(&w.installed, w.chosen.as_ref(), w.instructions);
        found.and_then(|found| w.installed.iter().position(|model| std::ptr::eq(model, found)))
    });
    module.case("language_models", wanted(&mut random), |w| {
        match LanguageModels::of(&w.installed) {
            LanguageModels::None => "None",
            LanguageModels::ForDictation => "ForDictation",
            LanguageModels::FollowInstructions => "FollowInstructions",
        }
    });
}
