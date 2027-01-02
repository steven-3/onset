//! What the iPhone app and its keyboard need from Onset: the text rules, the modes and the shared
//! words. Speech, the microphone and the text field belong to iOS, so nothing here opens a file,
//! a thread or a socket, and a keyboard extension can afford to link it.

use inflect_core::copy::{self, mode_example, mode_summary};
use inflect_core::{
    FieldText, IOS_SETTINGS, Mode, ModeId, ModeKind, PolishBackend, SettingGroup, SettingPlatform,
    Transcript, VocabEntry, VocabId, VocabSource, setting_descriptors,
};
use inflect_text::{
    Formatting, Look, VocabMatcher, Watched, accept_model_output, build_mode_prompt,
    extract_correction, lay_out_letter, polish_with_matcher_with_hits, prepare_for_model, teach,
};
use std::time::Instant;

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

/// The text around the cursor right after a dictation went in, and as it is now.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct FieldEdit {
    pub vocabulary: Vec<Term>,
    pub inserted: String,
    pub before: String,
    pub after: String,
    pub before_now: String,
    pub after_now: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Correction {
    pub heard: String,
    pub term: String,
}

/// What the iPhone's Settings call a setting, and the line under it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SettingLabel {
    pub id: String,
    pub label: String,
    pub help: String,
}

/// The words every Onset app says the same way.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SharedWords {
    pub listening: String,
    pub rewriting: String,
    pub text_inserted: String,
    pub copied_to_clipboard: String,
    pub not_pasted: String,
    pub cancelled: String,
    pub history_off: String,
    pub history_empty: String,
    pub search_history: String,
    pub today: String,
    pub yesterday: String,
    pub copy: String,
    pub copied: String,
    pub delete: String,
    pub fix_word: String,
    pub what_you_said: String,
    /// Before a word that Onset learned by itself.
    pub learned: String,
    pub undo: String,
    /// The names of two groups of settings.
    pub dictation: String,
    pub history: String,
}

/// The settings the iPhone has: first those it shares with the desktop, then its own.
#[uniffi::export]
pub fn setting_labels() -> Vec<SettingLabel> {
    let shared = setting_descriptors()
        .into_iter()
        .filter(|desc| desc.platforms.contains(&SettingPlatform::Ios))
        .map(|desc| (desc.id, desc.label, desc.help_on(SettingPlatform::Ios)));
    let own = IOS_SETTINGS.iter().map(|own| (own.id, own.label, own.help));
    shared
        .chain(own)
        .map(|(id, label, help)| SettingLabel {
            id: id.to_owned(),
            label: label.to_owned(),
            help: help.to_owned(),
        })
        .collect()
}

#[uniffi::export]
pub fn words() -> SharedWords {
    SharedWords {
        listening: copy::STATUS_LISTENING_ELLIPSIS.to_owned(),
        rewriting: copy::STATUS_REWRITING.to_owned(),
        text_inserted: copy::CONFIRM_TEXT_INSERTED.to_owned(),
        copied_to_clipboard: copy::CONFIRM_COPIED_TO_CLIPBOARD.to_owned(),
        not_pasted: copy::HISTORY_STATUS_NOT_PASTED.to_owned(),
        cancelled: copy::HISTORY_STATUS_CANCELLED.to_owned(),
        history_off: copy::HISTORY_OFF.to_owned(),
        history_empty: copy::HISTORY_EMPTY_PASTE.to_owned(),
        search_history: copy::HISTORY_SEARCH.to_owned(),
        today: copy::DAY_TODAY.to_owned(),
        yesterday: copy::DAY_YESTERDAY.to_owned(),
        copy: copy::COPY.to_owned(),
        copied: copy::COPIED.to_owned(),
        delete: copy::DELETE.to_owned(),
        fix_word: copy::HISTORY_FIX.to_owned(),
        what_you_said: copy::HISTORY_RAW.to_owned(),
        learned: copy::WORD_LEARNED.to_owned(),
        undo: copy::UNDO.to_owned(),
        dictation: SettingGroup::Dictation.label().to_owned(),
        history: SettingGroup::History.label().to_owned(),
    }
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

/// The entry of the vocabulary that is new, or has more in it, when the user has put a name right
/// in what was inserted and gone on. iOS shows a keyboard only some of the field, so a word at the
/// edge of it may be half a word and teaches nothing.
#[uniffi::export]
pub fn learn_from_field(edit: FieldEdit) -> Option<Term> {
    let mut watched = Watched::find(&edit.inserted, &field(&edit.before, &edit.after))?;
    let mut now = field(&edit.before_now, &edit.after_now);
    let was = format!("{}{}", edit.before, edit.after);
    let (first, last) = (
        now.text.split_whitespace().next()?,
        now.text.split_whitespace().last()?,
    );
    let (starts_cut, ends_cut) = (
        was.split_whitespace()
            .any(|word| word != first && word.ends_with(first)),
        was.split_whitespace()
            .any(|word| word != last && word.starts_with(last)),
    );
    if starts_cut {
        now.start += 1;
        now.cursor = now.cursor.map(|at| at + 1);
    }
    if ends_cut {
        now.at_end = false;
    }
    let Look::There(noticed) = watched.look(&now, Instant::now()) else {
        return None;
    };
    noticed
        .into_iter()
        .filter(|one| one.is_spelling)
        .find_map(|one| {
            let mut entries: Vec<VocabEntry> = edit.vocabulary.iter().cloned().map(entry).collect();
            let learned = teach(&mut entries, &one.correction, &edit.inserted)?;
            let new = entries
                .into_iter()
                .find(|entry| entry.id == learned.entry_id)?;
            // An ordinary word too ("mark" for "Marc"). The iPhone keeps no note of where it is the name.
            new.in_names.is_empty().then_some(Term {
                id: new.id.0,
                term: new.term,
                heard_as: new.heard_as,
            })
        })
}

/// What the keyboard sees of a field, with the cursor between the two.
fn field(before: &str, after: &str) -> FieldText {
    FieldText {
        text: format!("{before}{after}"),
        start: 0,
        at_end: true,
        cursor: Some(before.encode_utf16().count()),
    }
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
        let mode = mode_by_id(&mode);
        match polish_with_matcher_with_hits(&heard, &mode, &self.matcher, self.formatting) {
            Ok(result) => CleanText {
                text: self.laid_out(result.text, &mode),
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
        let mode = mode_by_id(&mode);
        accept_model_output(&source, &answer, &mode.kind, self.formatting)
            .map(|text| self.laid_out(text, &mode))
    }
}

impl TextEngine {
    /// A Professional text with a greeting and a sign-off as the letter it is. Which app the
    /// words go to is not known here.
    fn laid_out(&self, text: String, mode: &Mode) -> String {
        if matches!(mode.kind, ModeKind::Professional) && self.formatting != Formatting::Foreign {
            lay_out_letter(&text, false, None)
        } else {
            text
        }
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

/// The rules lay a prompt out by themselves, and an edit of whole sentences would lose that.
fn rewrites(mode: &Mode) -> bool {
    matches!(mode.polish, PolishBackend::Llm(_))
        && !matches!(mode.kind, ModeKind::Raw | ModeKind::Prompt)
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
        in_names: Vec::new(),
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
    fn a_letter_gets_its_lines_with_and_without_a_model() {
        let engine = engine(&[]);
        let heard = "Hi Dana, um, the van is fixed. You can pick it up today. Best, Robin.";
        let letter = "Hi Dana,\n\nThe van is fixed. You can pick it up today.\n\nBest,\nRobin";
        assert_eq!(clean(&engine, heard, "professional"), letter);
        let request = engine
            .rewrite_request(letter.to_owned(), "professional".to_owned())
            .unwrap();
        let used =
            engine.accept_rewrite(request.source, letter.to_owned(), "professional".to_owned());
        assert_eq!(used.as_deref(), Some(letter));
    }

    /// What is learned when `now` stands in the field after `inserted` did. "|" is the cursor.
    fn learned(
        vocabulary: &[(&str, &[&str])],
        inserted: &str,
        now: &str,
    ) -> Option<(String, Vec<String>)> {
        let (before_now, after_now) = now.split_once('|').unwrap();
        let edit = FieldEdit {
            vocabulary: engine(vocabulary)
                .vocabulary
                .into_iter()
                .map(|entry| Term {
                    id: entry.id.0,
                    term: entry.term,
                    heard_as: entry.heard_as,
                })
                .collect(),
            inserted: inserted.to_owned(),
            before: format!("Hi. {inserted}"),
            after: String::new(),
            before_now: before_now.to_owned(),
            after_now: after_now.to_owned(),
        };
        learn_from_field(edit).map(|term| (term.term, term.heard_as))
    }

    #[test]
    fn a_name_put_right_in_the_field_is_learned_once_the_cursor_has_left_it() {
        let said = "I met Katelyn today.";
        let name = Some(("Kaitlyn".to_owned(), vec!["Katelyn".to_owned()]));
        assert_eq!(learned(&[], said, "Hi. I met Kaitlyn today.|"), name);
        assert_eq!(learned(&[], said, "Hi. I met Kaitlyn |today."), name);
        assert_eq!(learned(&[], said, "Hi. I met Kaitlyn| today."), None);
        assert_eq!(learned(&[], said, "Hi. I met Kait|lyn today."), None);
        let known: &[(&str, &[&str])] = &[("Kaitlyn", &["Caitlin"])];
        let both = vec!["Caitlin".to_owned(), "Katelyn".to_owned()];
        assert_eq!(
            learned(known, said, "Hi. I met Kaitlyn today.|"),
            Some(("Kaitlyn".to_owned(), both))
        );
    }

    #[test]
    fn nothing_else_somebody_changes_in_the_field_is_learned() {
        let said = "I met Katelyn today.";
        // Another word, another person, half a word at the edge of what iOS shows, and all gone.
        for now in [
            "Hi. I saw Katelyn today.|",
            "Hi. I met Robert today.|",
            "telyn today.|",
            "I met Kate|",
            "|",
            "Hi.|",
        ] {
            assert_eq!(learned(&[], said, now), None, "{now}");
        }
        // An ordinary word would be replaced everywhere.
        assert_eq!(
            learned(&[], "I met Mark today.", "Hi. I met Marc today.|"),
            None
        );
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
        for rules_alone in ["casual", "clean", "raw", "prompt"] {
            assert!(ask(rules_alone).is_none(), "{rules_alone}");
        }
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
    fn iphone_settings_never_speak_of_a_mac() {
        let labels = setting_labels();
        let find = |id: &str| labels.iter().find(|setting| setting.id == id);
        assert_eq!(
            find("history.enabled"),
            Some(&SettingLabel {
                id: "history.enabled".into(),
                label: "Save history".into(),
                help: "Your history is stored on this iPhone.".into(),
            })
        );
        assert_eq!(find("smart_formatting").unwrap().label, "Smart formatting");
        assert!(find("haptics").is_some());
        for desktop in [
            "hotkey",
            "paste.paste_at_cursor",
            "launch_at_login",
            "sounds",
        ] {
            assert!(find(desktop).is_none(), "{desktop}");
        }
        for setting in &labels {
            let said = format!("{} {}", setting.label, setting.help);
            assert!(
                !said.contains("Mac") && !said.contains('\u{2014}'),
                "{said}"
            );
        }
    }

    #[test]
    fn shared_words_read_as_on_the_mac() {
        let words = words();
        assert_eq!(words.listening, "Listening…");
        assert_eq!(words.rewriting, "Cleaning up");
        assert_eq!(words.text_inserted, "Text inserted");
        assert_eq!(words.copied_to_clipboard, "Copied to clipboard");
        assert_eq!(words.not_pasted, "Not pasted");
        assert_eq!(words.cancelled, "Canceled");
        assert_eq!(words.history_off, "History is off");
        assert_eq!(
            words.history_empty,
            "Your first dictation will appear here."
        );
        assert_eq!(words.what_you_said, "What you said");
        assert_eq!(words.dictation, "Dictation");
    }

    /// "Um" and "er" are words in these languages, and so are "im", "ive" and "i".
    #[test]
    fn a_dictation_in_another_language_keeps_every_word_in_every_mode() {
        let said = [
            ("de-DE", "Meeting um zehn"),
            ("de-DE", "was will er"),
            ("de-DE", "er war so nett"),
            ("de-DE", "im Park um drei"),
            ("de-DE", "Also um acht am Park, also am Tor"),
            ("nl-NL", "was er een meeting"),
            ("nl-NL", "er was water in de kelder"),
            ("nl-NL", "is er nog, is er nog soep"),
            ("da-DK", "det er for sent"),
            ("da-DK", "her er i dag en bus"),
            ("nb-NO", "det er for kaldt i park"),
            ("pt-BR", "um problema com o motor"),
            ("pt-BR", "so um cafe"),
            ("sv-SE", "i park i dag"),
            ("fr-FR", "il est dans le hall"),
            ("es-ES", "no no, son dos"),
        ];
        for smart_formatting in [true, false] {
            for (language, said) in said {
                let engine = TextEngine::new(Vec::new(), smart_formatting, Some(language.into()));
                let mut first = said[..1].to_uppercase();
                first.push_str(&said[1..]);
                for mode in modes() {
                    let text = clean(&engine, said, &mode.id);
                    let expected = if mode.id == "raw" { said } else { &first };
                    assert_eq!(
                        text.trim_end_matches(['.', '?']),
                        expected,
                        "{} {language}",
                        mode.id
                    );
                }
            }
        }
    }

    /// The model is told to cut "um". In German that is a word, so its edit is not used.
    #[test]
    fn a_rewrite_in_another_language_may_not_drop_a_word_that_is_a_filler_in_english() {
        let german = TextEngine::new(Vec::new(), true, Some("de-DE".into()));
        let mode = "professional";
        let accepts = |said: &str, wrote: &str| {
            let request = german.rewrite_request(said.into(), mode.into()).unwrap();
            german
                .accept_rewrite(request.source, wrote.into(), mode.into())
                .is_some()
        };
        let said = "Was will er morgen im Park machen";
        assert!(
            accepts(said, "Was will er morgen im Park machen?"),
            "{mode}"
        );
        assert!(!accepts(said, "Was will morgen im Park machen?"), "{mode}");
        let said = "Ich komme morgen nicht zum Treffen in Berlin";
        assert!(
            accepts(said, "Ich komme morgen nicht zum Treffen in Berlin."),
            "{mode}"
        );
        assert!(
            !accepts(said, "Ich komme morgen zum Treffen in Berlin."),
            "{mode}"
        );
    }

    #[test]
    fn a_taught_word_is_written_in_any_language() {
        let german = TextEngine::new(
            vec![Term {
                id: "id".into(),
                term: "Kubernetes".into(),
                heard_as: vec!["cooper netties".into()],
            }],
            true,
            Some("de-DE".into()),
        );
        assert_eq!(
            clean(&german, "um zehn in cooper netties", "clean"),
            "Um zehn in Kubernetes"
        );
    }
}
