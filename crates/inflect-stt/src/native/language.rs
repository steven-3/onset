//! Which language the model is told, and what happens to a text that came out in another one.

use inflect_core::{ForeignScript, SttOptions, model_language};
use transcribe_cpp::{ErrorKind, RunOptions, Session, Transcript};

/// The language of a dictation, as the loaded model names it.
pub(super) struct PassLanguage {
    /// What the model is told: a code from its own list, and nothing when it knows one language.
    pub(super) asked: Option<String>,
    /// What its text has to be in. `None` when any language may be spoken.
    pub(super) expected: Option<String>,
}

impl PassLanguage {
    pub(super) fn new(opts: &SttOptions, model_languages: &[String]) -> Self {
        if let [only] = model_languages {
            return Self {
                asked: None,
                expected: Some(only.clone()),
            };
        }
        let known = opts
            .language
            .as_deref()
            .map(str::trim)
            .filter(|language| !language.is_empty() && !language.eq_ignore_ascii_case("auto"))
            .and_then(|wanted| model_language(wanted, model_languages))
            .map(str::to_owned);
        Self {
            asked: known.clone(),
            expected: known,
        }
    }

    /// Runs the model over `pcm`. A text with letters of another script than the language's is
    /// decoded once more: without what led the model there, the vocabulary and the text before,
    /// or else without the language it was told. The one with less of the other script is the
    /// transcript. When both are in the other script, that is what was spoken: somebody who
    /// left the setting on English and speaks Chinese keeps their words.
    pub(super) fn run(
        &self,
        session: &mut Session,
        pcm: &[f32],
        mut opts: RunOptions,
    ) -> transcribe_cpp::Result<Transcript> {
        let first = match session.run(pcm, &opts) {
            // A model may list a language and still not take it. It guesses then.
            Err(err) if opts.language.is_some() && err.kind() == ErrorKind::Unsupported => {
                opts.language = None;
                session.run(pcm, &opts)?
            }
            other => other?,
        };
        let Some(expected) = &self.expected else {
            return Ok(first);
        };
        let strayed = ForeignScript::in_text(&first.text, expected);
        if !strayed.is_any() {
            return Ok(first);
        }
        if opts.prompt.is_some() || !opts.vocabulary.is_empty() {
            opts.prompt = None;
            opts.vocabulary.clear();
        } else if opts.language.is_some() {
            opts.language = None;
        } else {
            return Ok(first);
        }
        let second = session.run(pcm, &opts)?;
        let again = ForeignScript::in_text(&second.text, expected);
        let better = !second.text.trim().is_empty() && again.is_less_than(strayed);
        Ok(if better { second } else { first })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(language: Option<&str>, listed: &[&str]) -> (Option<String>, Option<String>) {
        let opts = SttOptions {
            language: language.map(str::to_owned),
            ..SttOptions::default()
        };
        let listed: Vec<String> = listed.iter().map(|code| (*code).to_owned()).collect();
        let language = PassLanguage::new(&opts, &listed);
        (language.asked, language.expected)
    }

    #[test]
    fn a_model_hears_a_code_of_its_own_list_or_none() {
        let code = |code: &str| Some(code.to_owned());
        let nano = ["en", "fr", "zh"];
        assert_eq!(told(Some("fr"), &nano), (code("fr"), code("fr")));
        assert_eq!(told(Some("zh-Hant"), &nano), (code("zh"), code("zh")));
        // One it does not know: English.
        assert_eq!(told(Some("fi"), &nano), (code("en"), code("en")));
        for any in [None, Some("auto"), Some(" ")] {
            assert_eq!(told(any, &nano), (None, None));
        }
        // A model of one language is told nothing, and its text is in that one.
        assert_eq!(told(Some("de"), &["en"]), (None, code("en")));
        assert_eq!(told(None, &["en"]), (None, code("en")));
        // A model that lists nothing might refuse any code.
        assert_eq!(told(Some("en"), &[]), (None, None));
    }
}
