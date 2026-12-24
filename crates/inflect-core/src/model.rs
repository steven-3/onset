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
