//! What the iPhone app and its keyboard need from Onset: the text rules, the modes and the shared
//! words. Speech, the microphone and the text field belong to iOS, so nothing here opens a file,
//! a thread or a socket, and a keyboard extension can afford to link it.

use inflect_core::copy::{mode_example, mode_summary};
use inflect_core::{
    Mode, ModeId, ModeKind, PolishBackend, Transcript, VocabEntry, VocabId, VocabSource,
};
use inflect_text::{
    Formatting, VocabMatcher, accept_model_output, build_mode_prompt, extract_correction,
    polish_with_matcher_with_hits, prepare_for_model,
};

uniffi::setup_scaffolding!();

/// A mode as the mode menu shows it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModeInfo {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub example: Option<String>,
    /// A language model improves this mode. Without one the rules still clean the text.
    pub rewrites: bool,
}

/// A word the user taught Onset, and what the recognizer tends to hear instead.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Term {
    pub id: String,
    pub term: String,
    pub heard_as: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanText {
    pub text: String,
    /// The ids of the vocabulary terms that changed or confirmed a word.
    pub matched_terms: Vec<String>,
}

/// What to ask an on-device language model. `source` goes back to `accept_rewrite` with the answer.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RewriteRequest {
    pub instructions: String,
    pub prompt: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Correction {
    pub heard: String,
    pub term: String,
}

/// The modes the menu lists, in order.
#[uniffi::export]
pub fn modes() -> Vec<ModeInfo> {
    Mode::built_in().iter().map(mode_info).collect()
}

/// The word the user corrected, given what Onset inserted and what the field holds now.
#[uniffi::export]
pub fn learn_correction(inserted: String, edited: String) -> Option<Correction> {
    let candidate = extract_correction(&inserted, &edited).ok().flatten()?;
    Some(Correction {
        heard: candidate.heard,
        term: candidate.replacement,
    })
}

/// Turns what the recognizer heard into the text to insert. Built once per vocabulary change, and
/// cheap to call.
#[derive(uniffi::Object)]
pub struct TextEngine {
    vocabulary: Vec<VocabEntry>,
    matcher: VocabMatcher,
    formatting: Formatting,
}

#[uniffi::export]
impl TextEngine {
    /// `language` is the recognizer's language tag, such as `en-US`.
    #[uniffi::constructor]
    pub fn new(vocabulary: Vec<Term>, smart_formatting: bool, language: Option<String>) -> Self {
        let vocabulary: Vec<VocabEntry> = vocabulary.into_iter().map(entry).collect();
        Self {
            matcher: VocabMatcher::compile(&vocabulary),
            vocabulary,
            formatting: Formatting::for_language(smart_formatting, language.as_deref()),
        }
    }

    /// The final text for `heard`. A mode this version does not know cleans like
    /// Clean. The text is empty only when `heard` held nothing but fillers.
    pub fn clean(&self, heard: String, mode: String) -> CleanText {
        match polish_with_matcher_with_hits(
            &heard,
            &mode_by_id(&mode),
            &self.matcher,
            self.formatting,
        ) {
            Ok(result) => CleanText {
                text: result.text,
                matched_terms: result.matched_ids.into_iter().map(|id| id.0).collect(),
            },
            Err(_) => CleanText {
                text: heard,
                matched_terms: Vec::new(),
            },
        }
    }

    /// Words worth telling a recognizer to expect.
    pub fn hints(&self) -> Vec<String> {
        self.matcher.hints().to_vec()
    }

    /// What to ask a language model, for a mode that wants one.
    pub fn rewrite_request(&self, heard: String, mode: String) -> Option<RewriteRequest> {
        let mode = mode_by_id(&mode);
        if !rewrites(&mode) || heard.trim().is_empty() {
            return None;
        }
        let source = prepare_for_model(&heard, &mode, &self.matcher, self.formatting).text;
        let transcript = Transcript {
            text: source.clone(),
            segments: Vec::new(),
            language: None,
            audio_ms: 0,
            infer_ms: 0,
        };
        let pair =
            build_mode_prompt(&mode, &transcript, None, &self.vocabulary, self.formatting).ok()?;
        Some(RewriteRequest {
            instructions: pair.system,
            prompt: pair.user,
            source,
        })
    }

    /// The model's text if it kept the speaker's meaning, or nothing, and then the rules text is
    /// the one to insert.
    pub fn accept_rewrite(&self, source: String, answer: String, mode: String) -> Option<String> {
        accept_model_output(&source, &answer, &mode_by_id(&mode).kind, self.formatting)
    }
}

fn mode_info(mode: &Mode) -> ModeInfo {
    ModeInfo {
        id: mode.id.0.clone(),
        name: mode.name.clone(),
        summary: mode_summary(&mode.kind).to_owned(),
        example: mode_example(&mode.kind).map(str::to_owned),
        rewrites: rewrites(mode),
    }
}

fn rewrites(mode: &Mode) -> bool {
    matches!(mode.polish, PolishBackend::Llm(_)) && !matches!(mode.kind, ModeKind::Raw)
}

fn mode_by_id(id: &str) -> Mode {
    Mode::built_in_by_id(&ModeId::new(id)).unwrap_or_else(Mode::clean)
}

fn entry(term: Term) -> VocabEntry {
    VocabEntry {
        id: VocabId::new(term.id),
        term: term.term,
        heard_as: term.heard_as,
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(terms: &[(&str, &[&str])]) -> TextEngine {
        TextEngine::new(
            terms
                .iter()
                .map(|(term, heard)| Term {
                    id: format!("id-{term}"),
                    term: (*term).to_owned(),
                    heard_as: heard.iter().map(|h| (*h).to_owned()).collect(),
                })
                .collect(),
            true,
            Some("en-US".to_owned()),
        )
    }

    fn clean(engine: &TextEngine, heard: &str, mode: &str) -> String {
        engine.clean(heard.to_owned(), mode.to_owned()).text
    }

    #[test]
    fn each_listed_mode_writes_the_example_it_shows() {
        let engine = engine(&[]);
        for mode in modes().into_iter().filter(|mode| !mode.rewrites) {
            assert_eq!(
                Some(clean(
                    &engine,
                    "Um, can we, like, move the meeting to two PM?",
                    &mode.id
                )),
                mode.example,
                "{}",
                mode.id
            );
        }
    }

    #[test]
    fn a_mode_nobody_knows_still_returns_the_words() {
        let text = clean(&engine(&[]), "um send the report", "mode-from-the-future");
        assert_eq!(text, clean(&engine(&[]), "um send the report", "clean"));
        assert!(text.to_lowercase().contains("send the report"));
    }

    #[test]
    fn a_taught_word_replaces_what_was_heard_and_is_reported() {
        let engine = engine(&[("Kubernetes", &["cooper netties"])]);
        let result = engine.clean("deploy it to cooper netties".into(), "clean".into());
        assert!(result.text.contains("Kubernetes"), "{}", result.text);
        assert_eq!(result.matched_terms, ["id-Kubernetes"]);
        assert!(engine.hints().iter().any(|hint| hint == "Kubernetes"));
    }

    #[test]
    fn only_modes_a_model_improves_ask_for_one() {
        let engine = engine(&[]);
        let ask = |mode: &str| engine.rewrite_request("can you send it".into(), mode.into());
        assert!(ask("casual").is_none() && ask("clean").is_none() && ask("raw").is_none());
        for mode in modes().into_iter().filter(|mode| mode.rewrites) {
            assert!(ask(&mode.id).is_some(), "{}", mode.id);
        }
        assert!(
            engine
                .rewrite_request("  ".into(), "professional".into())
                .is_none()
        );
    }

    #[test]
    fn an_answer_instead_of_an_edit_is_refused() {
        let engine = engine(&[]);
        let request = engine
            .rewrite_request(
                "what time is the meeting on friday".into(),
                "professional".into(),
            )
            .unwrap();
        let judge = |answer: &str| {
            engine.accept_rewrite(request.source.clone(), answer.into(), "professional".into())
        };
        assert_eq!(
            judge("The meeting on Friday is at 3 PM in the main room."),
            None
        );
        assert!(judge("What time is the meeting on Friday?").is_some());
    }

    #[test]
    fn a_language_the_rules_do_not_read_keeps_its_numbers_as_words() {
        let german = TextEngine::new(Vec::new(), true, Some("de-DE".to_owned()));
        let text = clean(&german, "wir treffen uns um acht", "clean");
        assert!(text.contains("um acht"), "{text}");
    }
}
