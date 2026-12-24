use crate::ids::ModelId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModelKind {
    Speech,
    Llm,
    /// Tells apart who speaks. Nobody chooses one: a setting fetches it.
    Speaker,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelSource {
    HuggingFace {
        repo: String,
        revision: String,
        filename: String,
    },
    Url {
        url: String,
    },
    LocalFile {
        path: PathBuf,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCapabilities {
    pub vocabulary_hints: bool,
    pub word_timings: bool,
    pub streaming: bool,
}

impl ModelCapabilities {
    /// Whether dictations with this model can leave out what other people say. That takes a model
    /// that is decoded at the pauses, which hears a part again without them. Parakeet writes
    /// while it listens. Whisper, the one without word timings, hears a dictation only at its end
    /// and takes too long to hear it twice.
    pub fn can_leave_out_others(self) -> bool {
        self.word_timings && !self.streaming
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelBenchmarks {
    pub label: Option<String>,
    pub word_errors: Option<u32>,
    pub reference_words: Option<u32>,
    pub median_infer_ms: Option<u32>,
}

impl ModelBenchmarks {
    pub fn word_error_rate(&self) -> Option<f64> {
        let errors = self.word_errors?;
        let words = self.reference_words?;
        (words > 0).then(|| f64::from(errors) / f64::from(words))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    pub id: ModelId,
    pub kind: ModelKind,
    pub name: String,
    pub source: ModelSource,
    #[serde(default)]
    pub sha256: Option<String>,
    pub size_bytes: u64,
    pub license: String,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub capabilities: ModelCapabilities,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub recommended: bool,
    #[serde(default)]
    pub benchmarks: Option<ModelBenchmarks>,
}

/// Whether the model in `file` only edits dictations, and wants the request it was made for: it
/// follows no other instructions. Told by its name, as the user may have brought the file.
pub fn is_made_for_dictation(file: &Path) -> bool {
    file.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.to_ascii_lowercase()
                .starts_with("openwhispr-text-edit-")
        })
}

/// The language models on this computer, as far as the modes care.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageModels {
    None,
    /// Only ones made for dictation: they edit in Clean and Professional.
    ForDictation,
    /// One follows the instructions of a mode the user wrote, too.
    FollowInstructions,
}

impl LanguageModels {
    pub fn of(installed: &[InstalledModel]) -> Self {
        if language_model(installed, None, true).is_some() {
            Self::FollowInstructions
        } else if language_model(installed, None, false).is_some() {
            Self::ForDictation
        } else {
            Self::None
        }
    }
}

/// The installed language model that writes: the `chosen` one where it can do the work, else the
/// recommended one, else any. One made for dictation follows no `instructions`, and comes after
/// every other when nobody chose it.
pub fn language_model<'a>(
    installed: &'a [InstalledModel],
    chosen: Option<&ModelId>,
    instructions: bool,
) -> Option<&'a InstalledModel> {
    let for_dictation = |model: &InstalledModel| is_made_for_dictation(&model.path);
    installed
        .iter()
        .filter(|model| model.spec.kind == ModelKind::Llm)
        .filter(|model| !(instructions && for_dictation(model)))
        .min_by_key(|model| {
            let is_chosen = Some(&model.spec.id) == chosen;
            (!is_chosen, for_dictation(model), !model.spec.recommended)
        })
}

impl ModelSpec {
    pub fn language_count(&self) -> usize {
        self.languages.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledModel {
    pub spec: ModelSpec,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub installed_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadPhase {
    Resolving,
    Downloading,
    Verifying,
    Completed,
    Failed { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub model_id: ModelId,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub phase: DownloadPhase,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmarks_word_error_rate_handles_missing_and_zero_words() {
        let empty = ModelBenchmarks::default();
        assert_eq!(empty.word_error_rate(), None);

        let zero = ModelBenchmarks {
            label: None,
            word_errors: Some(10),
            reference_words: Some(0),
            median_infer_ms: Some(50),
        };
        assert_eq!(zero.word_error_rate(), None);

        let measured = ModelBenchmarks {
            label: Some("Recommended".to_owned()),
            word_errors: Some(189),
            reference_words: Some(6887),
            median_infer_ms: Some(67),
        };
        let wer = measured.word_error_rate().expect("wer");
        assert!((wer - (189.0 / 6887.0)).abs() < 1e-12);
    }

    #[test]
    fn a_model_made_for_dictation_never_stands_in_for_one_that_follows_instructions() {
        let model = |id: &str, kind, recommended| InstalledModel {
            spec: ModelSpec {
                id: ModelId::new(id),
                kind,
                name: id.to_owned(),
                source: ModelSource::Url { url: String::new() },
                sha256: None,
                size_bytes: 1,
                license: String::new(),
                languages: Vec::new(),
                capabilities: ModelCapabilities::default(),
                description: None,
                recommended,
                benchmarks: None,
            },
            path: PathBuf::from(format!("/models/{id}.gguf")),
            size_bytes: 1,
            sha256: None,
            installed_at: 0,
        };
        let speech = model("a-speech-model", ModelKind::Speech, true);
        let dictation = model("openwhispr-text-edit-1", ModelKind::Llm, false);
        let large = model("z-large", ModelKind::Llm, false);
        let small = model("z-small", ModelKind::Llm, true);
        let pick = |installed: &[&InstalledModel], chosen: Option<&str>| {
            let installed: Vec<_> = installed.iter().map(|it| (*it).clone()).collect();
            let chosen = chosen.map(ModelId::new);
            [false, true].map(|instructions| {
                language_model(&installed, chosen.as_ref(), instructions)
                    .map(|it| it.spec.id.to_string())
            })
        };
        let both = |id: &str| [Some(id.to_owned()), Some(id.to_owned())];

        let two = [&speech, &dictation, &large];
        assert_eq!(pick(&two, None), both("z-large"));
        assert_eq!(pick(&two, Some("gone")), both("z-large"));
        assert_eq!(
            pick(&two, Some("openwhispr-text-edit-1")),
            [&dictation, &large].map(|it| Some(it.spec.id.to_string()))
        );
        let all = [&dictation, &large, &small];
        assert_eq!(pick(&all, None), both("z-small"));
        assert_eq!(pick(&all, Some("z-large")), both("z-large"));
        assert_eq!(
            pick(&[&speech, &dictation], None),
            [Some(dictation.spec.id.to_string()), None]
        );
        assert_eq!(pick(&[&speech], None), [None, None]);

        for (installed, are) in [
            (vec![], LanguageModels::None),
            (vec![speech], LanguageModels::None),
            (vec![dictation.clone()], LanguageModels::ForDictation),
            (vec![dictation, large], LanguageModels::FollowInstructions),
        ] {
            assert_eq!(LanguageModels::of(&installed), are);
        }
    }

    #[test]
    fn model_spec_language_count_matches_languages_vec() {
        let spec = ModelSpec {
            id: ModelId::new("test-speech"),
            kind: ModelKind::Speech,
            name: "Test Speech".to_owned(),
            source: ModelSource::Url {
                url: "https://example.com/model.gguf".to_owned(),
            },
            sha256: None,
            size_bytes: 1024,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned(), "fr".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: Some("Short description".to_owned()),
            recommended: true,
            benchmarks: Some(ModelBenchmarks {
                label: Some("Recommended".to_owned()),
                word_errors: Some(189),
                reference_words: Some(6887),
                median_infer_ms: Some(67),
            }),
        };
        assert_eq!(spec.language_count(), 2);
    }
}
