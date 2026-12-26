use inflect_core::{InflectError, ModelId, ModelKind, ModelSpec, Result};
use serde::Deserialize;
use std::collections::HashSet;

const BUILTIN_CATALOG_JSON: &str = include_str!("../data/catalog.json");

#[derive(Debug, Deserialize)]
struct CatalogDocument {
    #[serde(default)]
    speech: Vec<ModelSpec>,
    #[serde(default)]
    llm: Vec<ModelSpec>,
    #[serde(default)]
    speaker: Vec<ModelSpec>,
}

pub fn builtin_catalog() -> Result<Vec<ModelSpec>> {
    parse_catalog_json(BUILTIN_CATALOG_JSON)
}

pub fn builtin_catalog_by_kind(kind: ModelKind) -> Result<Vec<ModelSpec>> {
    Ok(builtin_catalog()?
        .into_iter()
        .filter(|spec| spec.kind == kind)
        .collect())
}

pub fn find_catalog_model(id: &ModelId) -> Result<Option<ModelSpec>> {
    Ok(builtin_catalog()?.into_iter().find(|spec| &spec.id == id))
}

pub fn recommended_speech_model() -> Result<ModelSpec> {
    let speech = builtin_catalog_by_kind(ModelKind::Speech)?;
    speech
        .iter()
        .find(|spec| spec.recommended)
        .or_else(|| speech.first())
        .cloned()
        .ok_or(InflectError::NoModel)
}

pub fn recommended_llm_model() -> Result<ModelSpec> {
    let llms = builtin_catalog_by_kind(ModelKind::Llm)?;
    llms.iter()
        .find(|spec| spec.recommended)
        .or_else(|| llms.first())
        .cloned()
        .ok_or(InflectError::NoModel)
}

pub fn parse_catalog_json(raw: &str) -> Result<Vec<ModelSpec>> {
    let doc: CatalogDocument = serde_json::from_str(raw)
        .map_err(|err| InflectError::Io(format!("invalid model catalog json: {err}")))?;

    let mut seen_ids = HashSet::new();
    let mut specs = Vec::with_capacity(doc.speech.len() + doc.llm.len() + doc.speaker.len());

    validate_section(doc.speech, ModelKind::Speech, &mut seen_ids, &mut specs)?;
    validate_section(doc.llm, ModelKind::Llm, &mut seen_ids, &mut specs)?;
    validate_section(doc.speaker, ModelKind::Speaker, &mut seen_ids, &mut specs)?;

    Ok(specs)
}

fn validate_section(
    entries: Vec<ModelSpec>,
    expected_kind: ModelKind,
    seen_ids: &mut HashSet<ModelId>,
    out: &mut Vec<ModelSpec>,
) -> Result<()> {
    for spec in entries {
        if spec.id.as_str().trim().is_empty() {
            return Err(InflectError::Io("catalog model has empty id".to_owned()));
        }
        if spec.kind != expected_kind {
            return Err(InflectError::Io(format!(
                "catalog model '{}' has kind {:?} in {:?} section",
                spec.id, spec.kind, expected_kind
            )));
        }
        if !seen_ids.insert(spec.id.clone()) {
            return Err(InflectError::Io(format!(
                "duplicate catalog model id '{}'",
                spec.id
            )));
        }
        out.push(spec);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{ModelSource, is_made_for_dictation};

    fn is_hex(s: &str, expected_len: usize) -> bool {
        s.len() == expected_len && s.bytes().all(|b| b.is_ascii_hexdigit())
    }

    #[test]
    fn builtin_catalog_contains_four_pinned_speech_models_with_nano_recommended() {
        let catalog = builtin_catalog().expect("load builtin catalog");
        let speech = builtin_catalog_by_kind(ModelKind::Speech).expect("speech catalog");
        assert_eq!(speech.len(), 4);
        assert_eq!(catalog.len(), 8);

        let recommended: Vec<&ModelSpec> = speech.iter().filter(|m| m.recommended).collect();
        assert_eq!(recommended.len(), 1);
        assert_eq!(recommended[0].id.as_str(), "cohere-transcribe-2.0-nano");
        assert_eq!(
            recommended_speech_model().expect("recommended").id,
            ModelId::new("cohere-transcribe-2.0-nano")
        );

        let nano = &speech[0];
        assert_eq!(nano.language_count(), 14);
        assert!(nano.capabilities.word_timings);
        assert!(nano.capabilities.vocabulary_hints);
        assert!(!nano.capabilities.streaming);

        let full = find_catalog_model(&ModelId::new("cohere-transcribe-2.0"))
            .expect("lookup")
            .expect("full cohere present");
        assert_eq!(full.language_count(), 14);

        let parakeet = find_catalog_model(&ModelId::new("parakeet-unified-en-0.6b"))
            .expect("lookup")
            .expect("parakeet present");
        assert_eq!(parakeet.languages, vec!["en"]);
        assert!(parakeet.capabilities.vocabulary_hints);
        assert!(parakeet.capabilities.word_timings);
        assert!(parakeet.capabilities.streaming);

        let whisper = find_catalog_model(&ModelId::new("whisper-large-v3-turbo"))
            .expect("lookup")
            .expect("whisper present");
        assert_eq!(whisper.language_count(), 100);
        assert!(whisper.capabilities.vocabulary_hints);
        assert!(!whisper.capabilities.word_timings);

        for spec in &speech {
            assert_eq!(spec.kind, ModelKind::Speech);
            assert!(is_hex(spec.sha256.as_deref().unwrap_or(""), 64));
            match &spec.source {
                ModelSource::HuggingFace {
                    repo,
                    revision,
                    filename,
                } => {
                    assert!(repo.contains('/'));
                    assert!(is_hex(revision, 40), "unpinned revision {revision}");
                    assert!(filename.ends_with(".gguf"));
                }
                other => panic!("expected HuggingFace source, got {other:?}"),
            }
        }
    }

    #[test]
    fn llm_section_contains_three_pinned_models_with_qwen25_recommended() {
        let llms = builtin_catalog_by_kind(ModelKind::Llm).expect("llm catalog");
        assert_eq!(llms.len(), 3);

        let recommended: Vec<&ModelSpec> = llms.iter().filter(|m| m.recommended).collect();
        assert_eq!(recommended.len(), 1);
        assert_eq!(recommended[0].id.as_str(), "qwen2.5-1.5b-instruct-q4_k_m");
        assert_eq!(
            recommended_llm_model().expect("recommended llm").id,
            ModelId::new("qwen2.5-1.5b-instruct-q4_k_m")
        );

        let edits = &llms[2];
        assert_eq!(edits.name, "OpenWhispr Text Edit 0.8B");
        assert_eq!(edits.license, "AGPL-3.0");
        assert!(inflect_core::copy::model_license(&edits.license).is_some());
        assert!(!edits.recommended);
        let ModelSource::HuggingFace { filename, .. } = &edits.source else {
            panic!("comes from its makers' page");
        };
        assert!(is_made_for_dictation(std::path::Path::new(filename)));

        for spec in &llms {
            assert_eq!(spec.kind, ModelKind::Llm);
            assert!(is_hex(spec.sha256.as_deref().unwrap_or(""), 64));
            match &spec.source {
                ModelSource::HuggingFace {
                    repo,
                    revision,
                    filename,
                } => {
                    assert!(repo.contains('/'));
                    assert!(is_hex(revision, 40), "unpinned revision {revision}");
                    assert!(filename.ends_with(".gguf"));
                }
                other => panic!("expected HuggingFace source, got {other:?}"),
            }
        }
    }

    #[test]
    fn the_speaker_model_the_setting_fetches_is_pinned() {
        let speakers = builtin_catalog_by_kind(ModelKind::Speaker).expect("speaker catalog");
        assert_eq!(speakers.len(), 1);
        let model = &speakers[0];
        assert_eq!(model.id.as_str(), inflect_core::SPEAKER_MODEL);
        assert_eq!(model.license, "OpenMDW 1.1");
        // The page Models has no row for it, so the setting names it.
        let said = inflect_core::copy::OWN_VOICE_MODEL;
        let size = format!("{} MB", model.size_bytes / 1_000_000);
        for part in [&model.name, &model.license, &size] {
            assert!(said.contains(part), "{part}");
        }
        assert!(is_hex(model.sha256.as_deref().unwrap_or(""), 64));
        let ModelSource::HuggingFace { revision, .. } = &model.source else {
            panic!("{:?}", model.source);
        };
        assert!(is_hex(revision, 40));
    }

    #[test]
    fn parse_catalog_rejects_duplicate_ids_and_section_kind_mismatch() {
        let duplicate = r#"{
            "speech": [
                {
                    "id": "dup",
                    "kind": "Speech",
                    "name": "A",
                    "source": { "Url": { "url": "https://example.com/a.gguf" } },
                    "size_bytes": 10,
                    "license": "MIT"
                },
                {
                    "id": "dup",
                    "kind": "Speech",
                    "name": "B",
                    "source": { "Url": { "url": "https://example.com/b.gguf" } },
                    "size_bytes": 10,
                    "license": "MIT"
                }
            ],
            "llm": []
        }"#;
        let dup_err = parse_catalog_json(duplicate).expect_err("duplicate must fail");
        assert!(matches!(dup_err, InflectError::Io(_)));

        let wrong_section = r#"{
            "speech": [
                {
                    "id": "misplaced",
                    "kind": "Llm",
                    "name": "Wrong Section",
                    "source": { "Url": { "url": "https://example.com/a.gguf" } },
                    "size_bytes": 10,
                    "license": "MIT"
                }
            ],
            "llm": []
        }"#;
        let mismatch_err = parse_catalog_json(wrong_section).expect_err("wrong section must fail");
        assert!(matches!(mismatch_err, InflectError::Io(_)));
    }
}
