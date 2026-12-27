//! What a language model makes of a dictation, one piece at a time. The rules write the text and
//! split it at sentence ends; the model edits each piece, and `inflect_text` takes from an edit
//! only what is safe. While the key is held the pieces already spoken are edited, so that after
//! release only the last one or two remain. Answers are kept by the text they are for: whatever
//! the recognizer changes on the way, an answer is used only for the very words it was given.
//!
//! The time limit runs from release. When it ends, the pieces that are done go out, and the
//! rules' own text stands for the rest.

use super::pipeline::empty_transcript;
use super::style::SetAside;
use super::{EngineActor, EngineMsg, Reply, StyleState, apple, elapsed_ms, epoch_ms};
use crate::engine::PolishRun;
use crate::log::{FallbackLogPayload, LogEvent};
use inflect_core::{
    AppContext, CodePlace, FrontApp, InflectError, LlmCancel, LlmProvider, LlmRequest, LlmResponse,
    Mode, ModeId, ModeKind, PolishBackend, ProviderConfig, ProviderId, ProviderKind, Result,
    Rewrite, RewriteOutcome, SessionEvent, SessionId, SessionState, Transcript, VocabEntry,
    VocabId, is_made_for_dictation, is_mail,
};
use inflect_text::{
    Formatting, Letter, ModelRewrite, Nearby, OwnName, PromptDraft, PromptPair, RejectReason,
    Spoken, VocabMatchResult, VocabMatcher, build_dictation_prompt, build_mode_prompt,
    build_piece_prompt, capitalized, cuts_from_model, dictation_model_may_help,
    edit_from_dictation_model, fit_between, is_command_line, lay_out_letter, model_may_cut, pieces,
    polish_for_place, prepare_for_place, prompt_draft_for_place, prompt_instructions,
    rewrite_from_model,
};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const MAX_LLM_TOKENS: u32 = 1_024;
const LOCAL_LLM_WARM_TIMEOUT: Duration = Duration::from_secs(10);
/// How long Clean waits for the model after release. Clean is the rules' text; the model only
/// takes more out of it, and one piece of 15 to 40 words takes it 100 to 300 ms.
const CLEAN_WAIT_MS: u32 = 400;
/// How long Prompt waits for a model on this computer after release. What it wrote until then is
/// used, and the rules write the rest.
const PROMPT_WAIT_MS: u32 = 1_000;
/// How long it waits for a model at work on a request of a few words.
const SHORT_PROMPT_WAIT_MS: u32 = 150;
/// How long the built-in model may take for one piece. The time after release is shorter and
/// ends a request by a cancel, which leaves the helper running.
const LOCAL_ANSWER_LIMIT: Duration = Duration::from_secs(10);
/// How the log and History name a rewrite that stopped for a field that takes secret text.
pub(super) const PASSWORD_FIELD: &str = "password_field";

/// Who edits a dictation in a mode.
enum Writer {
    /// The rules alone, which is all the mode asks for.
    Rules,
    /// The rules, because the model the mode asks for cannot be had.
    Missing(RewriteOutcome),
    Model {
        provider: Arc<dyn LlmProvider>,
        by: By,
    },
}

/// Where a model runs, and what it can be trusted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    /// The installed model. It runs on this computer, so it may read the words before release.
    Local,
    /// Apple's, on this computer too.
    Apple,
    /// A connected service, which gets the words after release, all at once.
    Service,
}

impl By {
    fn local(self) -> bool {
        self != Self::Service
    }

    /// The 1.5B model made up what to do in a third of its first lines.
    fn leads(self) -> bool {
        self != Self::Local
    }
}

/// About how long Apple's model takes for an answer: 0.4 seconds to read, and 25 ms for each word
/// it writes. A first line has 12 words at most.
fn apple_answer(prompt: Option<&PromptDraft>, source: &str) -> Duration {
    let first_line = prompt.is_some_and(|prompt| prompt.asks_for_lead() == source);
    let words = if first_line {
        12
    } else {
        source.split_whitespace().count()
    };
    Duration::from_millis(400 + 25 * words as u64)
}

/// Why a request brought no text.
#[derive(Debug, Clone)]
pub(crate) enum Miss {
    PasswordField,
    TooSlow,
    Failed(String),
}

pub(crate) type Answer = std::result::Result<String, Miss>;

/// One request to a model and the text it is about.
struct Ask {
    /// What the model reads.
    source: String,
    /// The rules' own text for it.
    rules: String,
    gap: String,
    /// No edit could change anything here, so the model is not asked.
    skip: bool,
}

/// What is known of a dictation besides its words.
#[derive(Clone, Copy)]
pub(super) struct About<'a> {
    /// The words go to a mail.
    pub(super) to_mail: bool,
    /// How much of the code said out loud is written as code there.
    pub(super) place: CodePlace,
    pub(super) own_name: Option<&'a OwnName>,
    /// The names it may have, when they were read.
    pub(super) nearby: Option<&'a Nearby>,
}

/// `text` as heard, with a name where it has something that sounds like one and is no word.
pub(super) fn with_names_nearby<'a>(
    text: &'a str,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
    about: About<'_>,
) -> Cow<'a, str> {
    if matches!(mode.kind, ModeKind::Raw) || formatting == Formatting::Foreign {
        return Cow::Borrowed(text);
    }
    about
        .nearby
        .unwrap_or_else(|| Nearby::without_a_window())
        .put_right(text, |word| matcher.reads(word))
        .map_or(Cow::Borrowed(text), Cow::Owned)
}

/// The text the rules make of a dictation, and in Professional the letter it was read as.
pub(super) fn written_by_rules(
    said: Spoken<'_>,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
    about: About<'_>,
) -> Result<(VocabMatchResult, Option<Letter>)> {
    let text = with_names_nearby(said.text(), mode, matcher, formatting, about);
    written_with_the_names(said.with(&text), mode, matcher, formatting, about)
}

/// [`written_by_rules`] for a text with the names nearby in it.
fn written_with_the_names(
    said: Spoken<'_>,
    mode: &Mode,
    matcher: &VocabMatcher,
    formatting: Formatting,
    about: About<'_>,
) -> Result<(VocabMatchResult, Option<Letter>)> {
    let text = with_own_name(said.text(), mode, about);
    let mut rules = polish_for_place(said.with(&text), mode, matcher, formatting, about.place)?;
    let letter = (matches!(mode.kind, ModeKind::Professional) && formatting != Formatting::Foreign)
        .then(|| Letter::read(&rules.text, about.to_mail, about.own_name));
    if let Some(letter) = &letter {
        rules.text = letter.write(letter.body());
    }
    Ok((rules, letter))
}

/// `text` with the name of who dictates spelled as their account spells it.
fn with_own_name<'a>(text: &'a str, mode: &Mode, about: About<'_>) -> Cow<'a, str> {
    about
        .own_name
        .filter(|_| !matches!(mode.kind, ModeKind::Raw))
        .and_then(|name| name.put_right(text, about.to_mail))
        .map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Reads the name on the account on a thread of its own: a directory service may be slow to
/// tell it.
pub(super) fn read_own_name(front_app: &Arc<dyn FrontApp>) -> Arc<OnceLock<Option<OwnName>>> {
    let name = Arc::new(OnceLock::new());
    let (front_app, found) = (front_app.clone(), name.clone());
    let _ = thread::Builder::new()
        .name("inflect-own-name".to_owned())
        .spawn(move || {
            let account = front_app.account_name();
            let _ = found.set(account.as_deref().and_then(OwnName::from_account));
        });
    name
}

/// A dictation as the rules wrote it, and what a model is asked about it.
struct Draft {
    mode: Mode,
    rules: VocabMatchResult,
    asks: Vec<Ask>,
    /// The text is edited in pieces by the built-in model.
    split: bool,
    /// The lines of a Prompt dictation.
    prompt: Option<PromptDraft>,
    by: By,
    /// What the model was asked with. The instructions are primed before the language is known.
    asked_with: Formatting,
    /// How the words were read. Its edit is held against this.
    formatting: Formatting,
    /// The words the user taught and the window shows, when a model made for dictation edits.
    for_dictation: Option<Vec<String>>,
    command: bool,
    /// In Professional, the greeting and the sign-off around the words a model edits.
    letter: Option<Letter>,
    to_mail: bool,
    own_name: Option<OwnName>,
}

/// What goes out once the model has answered, or its time is up.
struct Finished {
    text: String,
    hits: Vec<VocabId>,
    /// `None` when nothing was asked.
    outcome: Option<RewriteOutcome>,
    /// Why part of the rewrite was not used, for the log.
    partly: Option<&'static str>,
    /// Why some of it was not used, in words for `PolishRun`.
    why_not: Option<String>,
    used: bool,
}

/// Whether a mode's text may be edited in pieces. What a mode the user wrote asks for ("sum it
/// up") may need all of the text at once, and Casual's text has no sentence ends.
fn in_pieces(mode: &Mode, local: bool) -> bool {
    local
        && matches!(
            mode.kind,
            ModeKind::Clean | ModeKind::Professional | ModeKind::Prompt
        )
}

/// The built-in model is asked only to leave words out, so nothing else of its edit is used.
fn takes_cuts(mode: &Mode) -> bool {
    matches!(mode.kind, ModeKind::Clean | ModeKind::Prompt)
}

/// Clean asks for no rewrite: the model may only leave out words, and History says nothing
/// about one that did not. So does Prompt in another language than English, whose filler no
/// rule knows.
fn only_cuts(mode: &Mode) -> bool {
    matches!(mode.kind, ModeKind::Clean | ModeKind::Prompt)
        && matches!(mode.polish, PolishBackend::Rules)
}

impl Draft {
    fn new(
        said: Spoken<'_>,
        mode: &Mode,
        matcher: &VocabMatcher,
        formatting: Formatting,
        prompt_formatting: Formatting,
        by: By,
        about: About<'_>,
    ) -> Result<Self> {
        let text = &*with_names_nearby(said.text(), mode, matcher, formatting, about);
        let said = said.with(text);
        let mut prompt = None;
        let mut words = None;
        let (rules, letter) = if matches!(mode.kind, ModeKind::Prompt) {
            let text = with_own_name(text, mode, about);
            let (draft, matched_ids) =
                prompt_draft_for_place(said.with(&text), mode, matcher, formatting, about.place)?;
            let text = draft.text();
            if draft.is_foreign() {
                words = Some(draft.words().to_owned());
            } else {
                prompt = Some(draft);
            }
            (VocabMatchResult { text, matched_ids }, None)
        } else {
            written_with_the_names(said, mode, matcher, formatting, about)?
        };
        let split = prompt.is_none() && in_pieces(mode, by.local());
        // A command for a terminal is finished: a model can only break it.
        let command = is_command_line(said, mode, formatting, about.place);
        let flat = letter
            .as_ref()
            .map_or(words.as_deref().unwrap_or(&rules.text), Letter::body);
        // A small model runs two paragraphs together, so a piece never holds a part of two.
        let blocks: Vec<&str> = if letter.is_some() {
            flat.split_inclusive("\n\n").collect()
        } else {
            vec![flat]
        };
        let asks = if let Some(prompt) = &prompt {
            // Word rules write the prompt, unless a model was picked for the mode.
            let lines = if only_cuts(mode) {
                Vec::new()
            } else {
                prompt.asks(by.leads(), !by.local())
            };
            lines
                .into_iter()
                .map(|source| Ask {
                    source,
                    rules: String::new(),
                    gap: String::new(),
                    skip: false,
                })
                .collect()
        } else if split {
            blocks
                .into_iter()
                .flat_map(pieces)
                .enumerate()
                .map(|(at, piece)| Ask {
                    // Behind a greeting the first words may be in lower case. The model reads
                    // them as it will once the greeting has a line of its own.
                    source: if at == 0 && letter.is_some() {
                        capitalized(piece.text)
                    } else {
                        piece.text.to_owned()
                    },
                    rules: piece.text.to_owned(),
                    gap: piece.gap.to_owned(),
                    skip: command || takes_cuts(mode) && !model_may_cut(piece.text, &mode.kind),
                })
                .collect()
        } else {
            vec![Ask {
                source: prepare_for_place(said, mode, matcher, formatting, about.place).text,
                rules: words.unwrap_or_else(|| rules.text.clone()),
                gap: String::new(),
                skip: command,
            }]
        };
        Ok(Self {
            mode: mode.clone(),
            rules,
            asks,
            split,
            prompt,
            by,
            asked_with: prompt_formatting,
            formatting,
            for_dictation: None,
            command,
            letter,
            to_mail: about.to_mail,
            own_name: about.own_name.cloned(),
        })
    }

    /// The draft for `provider`. A model made for dictation is asked about more than Clean asks
    /// another one, and in its own way.
    fn for_provider(
        mut self,
        provider: &dyn LlmProvider,
        names: impl FnOnce() -> Vec<String>,
    ) -> Self {
        if self.split && provider.is_made_for_dictation() {
            for ask in &mut self.asks {
                ask.skip = self.command || !dictation_model_may_help(&ask.rules);
            }
            self.for_dictation = Some(names());
        }
        self
    }

    fn leaves_out(&self) -> bool {
        self.split && takes_cuts(&self.mode)
    }

    fn is_a_short_prompt(&self) -> bool {
        self.prompt.as_ref().is_some_and(PromptDraft::is_short)
    }

    /// The texts to ask about, in order.
    fn sources(&self) -> impl Iterator<Item = &String> {
        self.asks
            .iter()
            .filter(|ask| !ask.skip)
            .map(|ask| &ask.source)
    }

    fn request(&self, source: &str, vocab: &[VocabEntry], deadline: Instant) -> Result<LlmRequest> {
        let prompt = if self.prompt.is_some() {
            PromptPair {
                system: prompt_instructions(self.by.leads()).to_owned(),
                user: source.to_owned(),
            }
        } else if let Some(names) = &self.for_dictation {
            build_dictation_prompt(source, names)
        } else if self.split {
            build_piece_prompt(&self.mode, source, self.asked_with)?
        } else {
            let transcript = Transcript {
                text: source.to_owned(),
                ..empty_transcript()
            };
            build_mode_prompt(&self.mode, &transcript, None, vocab, self.asked_with)?
        };
        // An edit is no longer than its piece. A model that goes on is repeating itself.
        let words = u32::try_from(source.split_whitespace().count()).unwrap_or(u32::MAX);
        let most = if self.split || (self.prompt.is_some() && self.by.local()) {
            words.saturating_mul(3).saturating_add(32)
        } else {
            MAX_LLM_TOKENS
        };
        Ok(LlmRequest {
            system_prompt: prompt.system,
            user_prompt: prompt.user,
            max_tokens: most.min(MAX_LLM_TOKENS),
            temperature: temperature_for(&self.mode),
            deadline,
        })
    }

    fn finish(self, answers: &HashMap<String, Answer>, matcher: &VocabMatcher) -> Finished {
        let mut text = String::with_capacity(self.rules.text.len());
        let (mut asked, mut used, mut changed) = (false, false, false);
        let mut rejected: Option<(RejectReason, &'static str)> = None;
        let mut miss: Option<Miss> = None;
        if let Some(prompt) = &self.prompt {
            let answer = |source: &str| answers.get(source)?.as_deref().ok();
            let rewrite = prompt.with_answers(self.by.leads(), !self.by.local(), answer);
            asked = !self.asks.is_empty();
            used = rewrite.used;
            rejected = rewrite
                .refused
                .map(|reason| (reason, reason.as_str_for_part()));
            miss = self.sources().find_map(|source| match answers.get(source) {
                None => Some(Miss::TooSlow),
                Some(answer) => answer.as_ref().err().cloned(),
            });
            text = rewrite.text;
        }
        for ask in self.asks.iter().filter(|_| self.prompt.is_none()) {
            let mut out = None;
            if ask.skip {
                // What any answer would have given, "Can you check it?" as "Check it." included.
                if let ModelRewrite::Whole(edit) =
                    cuts_from_model(&ask.rules, &ask.rules, &self.mode.kind)
                {
                    changed |= edit != ask.rules;
                    out = Some(edit);
                }
            } else {
                asked = true;
                match answers.get(&ask.source).unwrap_or(&Err(Miss::TooSlow)) {
                    Ok(wrote) => {
                        let kind = &self.mode.kind;
                        let edit = if let Some(names) = &self.for_dictation {
                            edit_from_dictation_model(&ask.rules, wrote, names)
                        } else if self.leaves_out() {
                            cuts_from_model(&ask.rules, wrote, kind)
                        } else {
                            rewrite_from_model(
                                &ask.source,
                                wrote,
                                &ask.rules,
                                kind,
                                self.formatting,
                            )
                        };
                        let (edit, reason) = match edit {
                            ModelRewrite::Whole(edit) => (Some(edit), None),
                            ModelRewrite::Part { text, reason } => (Some(text), Some(reason)),
                            ModelRewrite::Refused(reason) => (None, Some(reason)),
                        };
                        used |= edit.is_some();
                        out = edit;
                        if let Some(reason) = reason {
                            rejected.get_or_insert((reason, reason.as_str_for_part()));
                        }
                    }
                    Err(why) => {
                        miss.get_or_insert(why.clone());
                    }
                }
            }
            match out {
                Some(edit) if self.split => text.push_str(&fit_between(&ask.rules, &edit)),
                Some(edit) => text.push_str(&edit),
                None => text.push_str(&ask.rules),
            }
            text.push_str(&ask.gap);
        }

        let (partly, why_not) = match (&rejected, &miss) {
            (Some((reason, part)), _) => (
                Some(*part),
                Some(format!("model output rejected ({reason:?})")),
            ),
            (None, Some(Miss::TooSlow)) => (
                Some("partly_too_slow"),
                Some("deadline exceeded".to_owned()),
            ),
            (None, Some(Miss::PasswordField)) => (
                Some("partly_password_field"),
                Some(PASSWORD_FIELD.to_owned()),
            ),
            (None, Some(Miss::Failed(error))) => (Some("partly_model_error"), Some(error.clone())),
            (None, None) => (None, None),
        };
        let outcome = match (rejected, miss) {
            _ if !asked => None,
            (None, None) => Some(RewriteOutcome::Used),
            _ if used => Some(RewriteOutcome::PartlyUsed),
            (_, Some(Miss::PasswordField)) => {
                Some(RewriteOutcome::Refused(PASSWORD_FIELD.to_owned()))
            }
            (Some((reason, _)), _) => Some(RewriteOutcome::Refused(reason.as_str().to_owned())),
            (None, Some(Miss::TooSlow)) => Some(RewriteOutcome::TooSlow),
            (None, Some(Miss::Failed(_))) => Some(RewriteOutcome::ModelError),
        };
        if used && self.prompt.is_none() && matches!(self.mode.kind, ModeKind::Prompt) {
            text = PromptDraft::new(&text, Formatting::Foreign).text();
        }
        let (text, hits) = if used || changed {
            let after = matcher.apply_with_hits(&text);
            let hits = merge_vocab_hits(&self.rules.matched_ids, &after.matched_ids);
            let text = match &self.letter {
                Some(letter) if self.split => letter.write(&after.text),
                Some(_) => lay_out_letter(&after.text, self.to_mail, self.own_name.as_ref()),
                None => after.text,
            };
            (text, hits)
        } else {
            (self.rules.text, self.rules.matched_ids)
        };
        Finished {
            text,
            hits,
            outcome,
            partly: partly.filter(|_| used),
            why_not,
            used,
        }
    }
}

/// The rewrite of the dictation under way.
pub(super) struct Rewriting {
    session: SessionId,
    provider: Arc<dyn LlmProvider>,
    by: By,
    /// What the model made of each text it was asked about.
    answers: HashMap<String, Answer>,
    /// What is still to be asked, in order.
    wanted: VecDeque<String>,
    running: Option<Running>,
    /// The newest text, whose pieces are being asked about.
    draft: Draft,
    /// Once the key is up.
    release: Option<Release>,
}

struct Running {
    id: u64,
    source: String,
    asked_at: Instant,
    cancel: LlmCancel,
}

#[derive(Clone, Copy)]
struct Release {
    started_at: Instant,
    deadline: Instant,
}

/// Reading the request takes about as long as writing this many words.
const WORDS_TO_READ: usize = 8;

fn words_to_write(source: &str) -> f32 {
    (source.split_whitespace().count() + WORDS_TO_READ) as f32
}

impl Running {
    fn ms_per_word(&self) -> f32 {
        self.asked_at.elapsed().as_secs_f32() * 1_000.0 / words_to_write(&self.source)
    }
}

impl Rewriting {
    /// A model made for dictation is asked about every piece. After release nobody waits for an
    /// answer that would come too late, so on a slow computer the rules' text goes out at once.
    fn leave_what_would_be_late(&mut self, ms_per_word: Option<f32>) {
        let (Some(release), Some(ms_per_word)) = (self.release, ms_per_word) else {
            return;
        };
        if self.draft.for_dictation.is_none() {
            return;
        }
        let left = release.deadline.saturating_duration_since(Instant::now());
        let mut left = left.as_secs_f32() * 1_000.0;
        if let Some(running) = &self.running {
            let needs = ms_per_word * words_to_write(&running.source);
            left -= (needs - running.asked_at.elapsed().as_secs_f32() * 1_000.0).max(0.0);
            if left < 0.0 {
                self.stop_running();
            }
        }
        self.wanted.retain(|source| {
            left -= ms_per_word * words_to_write(source);
            left > 0.0
        });
    }

    /// Ends the request under way, when there is one, and leaves the helper running.
    fn stop_running(&mut self) {
        if let Some(running) = self.running.take() {
            running.cancel.cancel();
            self.provider.cancel_in_flight();
        }
    }

    /// Lists what of the draft has no answer yet. A request about words that are no longer in it
    /// ends.
    fn look_what_is_missing(&mut self) {
        let asked = self.running.as_ref().map(|running| running.source.clone());
        if let Some(asked) = &asked
            && !self.draft.sources().any(|source| source == asked)
        {
            self.stop_running();
        }
        self.wanted.clear();
        for source in self.draft.sources() {
            let known = self.answers.contains_key(source) || asked.as_ref() == Some(source);
            if !known && !self.wanted.contains(source) {
                self.wanted.push_back(source.clone());
            }
        }
    }

    /// Nobody waits for a new first line when the one from the last pause still says what to do.
    fn keep_early_lead(&mut self) {
        let answers = &self.answers;
        if let Some(prompt) = &self.draft.prompt
            && prompt
                .early_lead(|source| answers.get(source)?.as_deref().ok())
                .is_some()
        {
            let ask = prompt.asks_for_lead();
            self.draft.asks.retain(|other| other.source != ask);
        }
    }

    /// Nobody waits for a few words: what the model has written of them, or is at work on, is
    /// all it is asked.
    fn ask_no_more_when_short(&mut self) {
        if self.by.local() && self.draft.is_a_short_prompt() {
            let (answers, running) = (&self.answers, &self.running);
            self.draft.asks.retain(|ask| {
                answers.contains_key(&ask.source)
                    || running.as_ref().is_some_and(|r| r.source == ask.source)
            });
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.release.map(|release| release.deadline)
    }
}

impl EngineActor {
    /// Who edits in `mode`. For `session`, a style a rule chose runs only on the built-in local
    /// kind, whatever the provider's id, so a rule never sends words off this computer; without
    /// one it is written by rules. A mode the user selected keeps the provider it names. Clean
    /// has only ever the built-in model, and so has a prompt that word rules write.
    fn writer(&mut self, session: Option<SessionId>, mode: &Mode) -> Writer {
        if let Some(provider) = self.apple_model_for(mode) {
            return Writer::Model {
                provider,
                by: By::Apple,
            };
        }
        let provider_id = match &mode.polish {
            PolishBackend::Llm(id) => id,
            PolishBackend::Rules if only_cuts(mode) => {
                return match self.local_llama_provider(mode) {
                    Some(provider) => Writer::Model {
                        provider,
                        by: By::Local,
                    },
                    None => Writer::Rules,
                };
            }
            PolishBackend::Rules => return Writer::Rules,
        };
        let chosen_by_rule = self.active_meta.as_ref().is_some_and(|m| {
            session.is_some_and(|s| m.session == s) && m.style.applied().is_some()
        });
        let is_local =
            |config: &ProviderConfig| matches!(config.kind, ProviderKind::LocalLlama { .. });
        let Some(config) = self
            .resolve_provider_config(provider_id, mode.needs_instructions_followed())
            .filter(|config| !chosen_by_rule || is_local(config))
        else {
            return Writer::Missing(RewriteOutcome::NoModel);
        };
        match self.get_or_build_llm(&config) {
            Ok(provider) => Writer::Model {
                provider,
                by: if is_local(&config) {
                    By::Local
                } else {
                    By::Service
                },
            },
            Err(_) => Writer::Missing(RewriteOutcome::ModelError),
        }
    }

    /// The built-in model for `mode`. One that another mode has loaded stays and does the work,
    /// unless only one of the two is made for dictation.
    fn local_llama_provider(&mut self, mode: &Mode) -> Option<Arc<dyn LlmProvider>> {
        let instructions = mode.needs_instructions_followed();
        let config = self
            .resolve_provider_config(&ProviderId::local(), instructions)
            .and_then(|config| match &config.kind {
                ProviderKind::LocalLlama { model } => {
                    let for_dictation = is_made_for_dictation(Path::new(model.as_str()));
                    Some((config, for_dictation))
                }
                _ => None,
            });
        let for_dictation = config.as_ref().is_some_and(|(_, it)| *it);
        if let Some((_, loaded)) = &self.cached_local_llm
            && loaded.is_made_for_dictation() == for_dictation
        {
            return Some(Arc::clone(loaded));
        }
        self.get_or_build_llm(&config?.0).ok()
    }

    /// Whether text decoded ahead may be edited ahead: the mode has the built-in model, or the
    /// app is still being read and a rule may pick a style that does.
    pub(super) fn may_rewrite_ahead(&self) -> bool {
        if self.is_talk() {
            return false;
        }
        if self
            .active_meta
            .as_ref()
            .is_some_and(|m| matches!(m.style, StyleState::Looking { .. }))
        {
            return true;
        }
        let mode = self.dictation_mode(None);
        match &mode.polish {
            // Whether a model is installed is looked up later: capture does not wait for it.
            PolishBackend::Rules => only_cuts(&mode),
            PolishBackend::Llm(_) if self.may_use_apple(&mode) => true,
            PolishBackend::Llm(id) => self
                .resolve_provider_config(id, mode.needs_instructions_followed())
                .is_some_and(|cfg| matches!(cfg.kind, ProviderKind::LocalLlama { .. })),
        }
    }

    /// Loads the built-in model while the user is still speaking, when the mode has it.
    pub(super) fn warm_local_llm_if_active(&mut self) {
        self.warm_local_llm_for(self.dictation_mode(None));
    }

    pub(super) fn warm_local_llm_for(&mut self, mode: Mode) {
        // Most prompts have nothing for the model. One in another language loads it by asking,
        // at the first pause.
        if matches!(mode.polish, PolishBackend::Rules) && !matches!(mode.kind, ModeKind::Clean) {
            return;
        }
        if let Writer::Model { provider, by } = self.writer(None, &mode)
            && by.local()
        {
            self.warm_writer(provider, by, mode);
        }
    }

    fn warm_writer(&mut self, provider: Arc<dyn LlmProvider>, by: By, mode: Mode) {
        // Clean works without the model. It does not load one that is to leave memory at once.
        if only_cuts(&mode) && self.settings.warm.unload_after_idle_secs == Some(0) {
            return;
        }
        let formatting = self.prompt_formatting();
        let tx = self.self_tx.clone();
        if let Ok(handle) = thread::Builder::new()
            .name("inflect-llm-warm".to_owned())
            .spawn(move || {
                let deadline = Instant::now() + LOCAL_LLM_WARM_TIMEOUT;
                if let Err(error) = provider.warm(deadline) {
                    if by == By::Apple && apple::is_missing(&error.to_string()) {
                        let _ = tx.send(EngineMsg::AppleModelMissing);
                    }
                    return;
                }
                let _ = tx.send(EngineMsg::WriterLoaded { by });
                // Every request for this mode opens with the same instructions, and the helper
                // keeps what it has read. Have it read them while the user is still speaking,
                // so the first piece starts at its own words. The prompt is built on this
                // thread to keep the key-down path free of it.
                let prompt = if matches!(mode.kind, ModeKind::Prompt) {
                    Ok(PromptPair {
                        system: prompt_instructions(by.leads()).to_owned(),
                        user: String::new(),
                    })
                } else if provider.is_made_for_dictation() {
                    Ok(build_dictation_prompt("", &[]))
                } else if in_pieces(&mode, true) {
                    build_piece_prompt(&mode, "", formatting)
                } else {
                    build_mode_prompt(&mode, &empty_transcript(), None, &[], formatting)
                };
                if let Ok(prompt) = prompt {
                    let _ = provider.prime(&LlmRequest {
                        system_prompt: prompt.system,
                        user_prompt: prompt.user,
                        max_tokens: 1,
                        temperature: 0.0,
                        deadline,
                    });
                }
            })
        {
            self.track_llm_thread(handle);
        }
    }

    /// The speaker paused: `text` is everything heard so far. The model starts on the pieces it
    /// has not seen, the last one included, in case the key goes up now.
    pub(super) fn handle_pump_ahead_text(&mut self, session: SessionId, text: Option<String>) {
        let recording =
            matches!(self.session, SessionState::Recording { session: s, .. } if s == session);
        // Speech that goes on changes nothing in the pieces before it.
        let Some(text) = text.filter(|text| recording && !text.trim().is_empty()) else {
            return;
        };
        if let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) {
            // The style decides the rewrite. Keep the text until the app has been read.
            if let StyleState::Looking { ahead } = &mut meta.style {
                *ahead = Some(text);
                return;
            }
            // The words may still go to another app, with another style.
            meta.heard = Some(text.clone());
        }
        let mode = self.dictation_mode(Some(session));
        // Never sends words to a service while recording.
        let Writer::Model { provider, by } = self.writer(Some(session), &mode) else {
            return;
        };
        if !by.local() {
            return;
        }
        let formatting = self.text_formatting(None);
        let prompt_formatting = self.prompt_formatting();
        let Ok(draft) = Draft::new(
            Spoken::Heard(&text),
            &mode,
            &self.matcher_for(session),
            formatting,
            prompt_formatting,
            by,
            self.about(session),
        ) else {
            return;
        };
        let draft = draft.for_provider(provider.as_ref(), || self.names_for_model(session));
        self.go_on_rewriting(session, draft, provider, by, None);
    }

    /// Starts the rewrite of `session`, or goes on with the one under way when it is by the same
    /// model in the same mode.
    fn go_on_rewriting(
        &mut self,
        session: SessionId,
        draft: Draft,
        provider: Arc<dyn LlmProvider>,
        by: By,
        release: Option<Release>,
    ) {
        let goes_on = self.rewriting.as_ref().is_some_and(|r| {
            r.session == session
                && r.draft.mode.id == draft.mode.id
                && Arc::ptr_eq(&r.provider, &provider)
        });
        if !goes_on {
            self.cancel_rewriting();
        }
        // Clean does not wait for a model that is still loading or at work elsewhere.
        let may_ask = release.is_none()
            || !only_cuts(&draft.mode)
            || self.rewriting.as_ref().is_some_and(|r| r.running.is_some())
            || provider.is_ready_now();
        let rewriting = match self.rewriting.as_mut() {
            Some(rewriting) => {
                rewriting.draft = draft;
                rewriting
            }
            None => self.rewriting.insert(Rewriting {
                session,
                provider,
                by,
                answers: HashMap::new(),
                wanted: VecDeque::new(),
                running: None,
                draft,
                release: None,
            }),
        };
        rewriting.release = release;
        if release.is_some() {
            rewriting.keep_early_lead();
            rewriting.ask_no_more_when_short();
        }
        rewriting.look_what_is_missing();
        if !may_ask {
            rewriting.wanted.clear();
        }
        rewriting.leave_what_would_be_late(self.writer_ms_per_word);
        self.ask_next();
    }

    /// Asks the model about the next piece, unless it is at work on one. After release the text
    /// goes out once there is nothing left to ask.
    fn ask_next(&mut self) {
        let Some(rewriting) = self.rewriting.as_mut().filter(|r| r.running.is_none()) else {
            return;
        };
        if rewriting.by == By::Apple
            && let Some(release) = rewriting.release
        {
            // Nobody waits for an answer that would come too late.
            let left = release.deadline.saturating_duration_since(Instant::now());
            let prompt = rewriting.draft.prompt.as_ref();
            rewriting
                .wanted
                .retain(|source| apple_answer(prompt, source) <= left);
        }
        rewriting.leave_what_would_be_late(self.writer_ms_per_word);
        let Some(source) = rewriting.wanted.pop_front() else {
            if rewriting.release.is_some() {
                self.finish_rewriting();
            }
            return;
        };
        let session = rewriting.session;
        let release = rewriting.release;
        let deadline = match release {
            Some(release) if !rewriting.by.local() => release.deadline,
            _ => Instant::now() + LOCAL_ANSWER_LIMIT,
        };
        let request = rewriting
            .draft
            .request(&source, &self.vocab_entries, deadline);
        let provider = Arc::clone(&rewriting.provider);
        let cancel = LlmCancel::new();
        let id = self.next_request_id;
        self.next_request_id = id.wrapping_add(1);
        rewriting.running = Some(Running {
            id,
            source,
            asked_at: Instant::now(),
            cancel: cancel.clone(),
        });

        if release.is_some() {
            self.look_at_field_on_release(session);
        }
        let into_the_field = self.words_go_into_the_field();
        let field = self.field_of(session);
        let front_app = self.front_app.clone();
        let dictation_cancelled = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .map(|m| m.cancel_flag.clone())
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let tx = self.self_tx.clone();
        let spawned = thread::Builder::new()
            .name("inflect-llm".to_owned())
            .spawn(move || {
                if cancel.is_cancelled() || dictation_cancelled.load(Ordering::SeqCst) {
                    return;
                }
                let secret = into_the_field
                    && field.as_ref().is_none_or(|field| match release {
                        Some(release) => field.secret_at_release(release.deadline),
                        None => field.look(front_app.as_ref()),
                    });
                let answer = if secret {
                    Err(Miss::PasswordField)
                } else {
                    let answer = request.and_then(|request| {
                        provider.complete_cancellable(&request, &cancel, &mut |_| {})
                    });
                    answer_of(answer, MAX_LLM_TOKENS)
                };
                if !cancel.is_cancelled() {
                    let _ = tx.send(EngineMsg::RewriteAnswer {
                        session,
                        id,
                        answer,
                    });
                }
            });
        if let Ok(handle) = spawned {
            self.track_llm_thread(handle);
        }
    }

    pub(super) fn handle_rewrite_answer(&mut self, session: SessionId, id: u64, answer: Answer) {
        let Some(rewriting) = self
            .rewriting
            .as_mut()
            .filter(|r| r.session == session && r.running.as_ref().is_some_and(|run| run.id == id))
        else {
            return;
        };
        let Some(running) = rewriting.running.take() else {
            return;
        };
        let released = rewriting.release.is_some();
        match answer {
            Ok(text) => {
                match rewriting.by {
                    By::Local if self.writer_loaded => {
                        self.writer_ms_per_word = Some(running.ms_per_word());
                    }
                    By::Local => self.writer_loaded = true,
                    By::Apple => self.apple.loaded = true,
                    By::Service => {}
                }
                rewriting.answers.insert(running.source, Ok(text));
            }
            Err(miss) => {
                if matches!(miss, Miss::PasswordField) {
                    rewriting.wanted.clear();
                }
                // Before release a request that failed is asked again later.
                if released {
                    rewriting.answers.insert(running.source, Err(miss));
                }
            }
        }
        self.ask_next();
    }

    pub(super) fn execute_polish(&mut self, session: SessionId, transcript: Transcript) {
        self.write_out(session, transcript, Instant::now());
    }

    /// [`Self::execute_polish`] for words that are worked on since `started_at`.
    pub(super) fn write_out(
        &mut self,
        session: SessionId,
        transcript: Transcript,
        started_at: Instant,
    ) {
        let now = Instant::now();
        // The look at key down has not answered, or not in full: what is known by now decides.
        if self
            .active_meta
            .as_ref()
            .is_some_and(|m| m.session == session && matches!(m.style, StyleState::Looking { .. }))
        {
            self.choose_style_now(session);
        }
        // A password field seen since key down switches the rule off, as one seen at key down.
        if self.found_a_password_field(session) {
            self.set_style_aside(session, SetAside::PasswordField);
        }
        let since = match self.active_meta.as_mut().filter(|m| m.session == session) {
            Some(meta) => {
                if meta.transcript.is_none() {
                    meta.transcript = Some(transcript.clone());
                }
                *meta.writing_since.get_or_insert(started_at)
            }
            None => started_at,
        };
        if self.waits_for_what_was_meant(session, &transcript, since) {
            return;
        }
        let meta = self.active_meta.as_ref().filter(|m| m.session == session);
        let meant = meta.and_then(|m| m.meant().map(str::to_owned));
        let said = meant
            .as_deref()
            .map_or(Spoken::Heard(&transcript.text), Spoken::Meant);
        let mode = self.dictation_mode(Some(session));
        let matcher = self.matcher_for(session);
        let formatting = self.text_formatting(transcript.language.as_deref());
        let prompt_formatting = self.prompt_formatting();
        // Beside a rule's style, the selected mode's text, which costs rules only: the paste
        // sends it instead when the rule no longer holds.
        if let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session)
            && meta.style.applied().is_some()
        {
            let about = About {
                to_mail: false,
                place: CodePlace::of(None, &meta.selected.kind),
                own_name: self.own_name.get().and_then(Option::as_ref),
                // It goes out over a password field, where no window is read.
                nearby: None,
            };
            meta.selected_text =
                written_by_rules(said, &meta.selected, &matcher, formatting, about)
                    .ok()
                    .map(|(selected, _)| selected.text);
        }

        // Most Clean dictations have nothing to ask about, and nothing then looks for a model.
        let cuts = only_cuts(&mode);
        let mut writer = if cuts {
            Writer::Rules
        } else {
            self.writer(Some(session), &mode)
        };
        let by = match writer {
            Writer::Model { by, .. } => by,
            Writer::Rules | Writer::Missing(_) if cuts => By::Local,
            Writer::Rules | Writer::Missing(_) => By::Service,
        };
        let mut draft = match Draft::new(
            said,
            &mode,
            &matcher,
            formatting,
            prompt_formatting,
            by,
            self.about(session),
        ) {
            Ok(draft) => draft,
            Err(error) => {
                self.cancel_rewriting();
                self.apply_session_event(SessionEvent::Failed { session, error });
                return;
            }
        };
        // A model made for dictation is asked about more than that. When it is to be used, it is
        // loaded by now.
        let for_dictation = matches!(mode.kind, ModeKind::Clean)
            && self
                .cached_local_llm
                .as_ref()
                .is_some_and(|(_, provider)| provider.is_made_for_dictation());
        if cuts && (for_dictation || draft.sources().next().is_some()) {
            writer = self.writer(Some(session), &mode);
        }
        if let Writer::Model { provider, .. } = &writer {
            draft = draft.for_provider(provider.as_ref(), || self.names_for_model(session));
        }
        let (provider, by) = match writer {
            Writer::Model { provider, by } => (provider, by),
            Writer::Rules => {
                self.cancel_rewriting();
                self.finish_polish(
                    session,
                    draft.rules.text,
                    draft.rules.matched_ids,
                    started_at,
                );
                return;
            }
            Writer::Missing(outcome) => {
                self.cancel_rewriting();
                self.rewrite_ended(session, &mode, outcome);
                self.finish_polish(
                    session,
                    draft.rules.text,
                    draft.rules.matched_ids,
                    started_at,
                );
                return;
            }
        };

        let mut wait_ms = self.settings.llm_timeout_ms.max(1);
        if cuts {
            wait_ms = wait_ms.min(CLEAN_WAIT_MS);
        } else if by.local() && draft.is_a_short_prompt() {
            wait_ms = wait_ms.min(SHORT_PROMPT_WAIT_MS);
        } else if matches!(mode.kind, ModeKind::Prompt) && by.local() {
            wait_ms = wait_ms.min(PROMPT_WAIT_MS);
        }
        // Words written again for another app keep the time limit they started with, and get at
        // least the short one.
        let limit = |from: Instant, ms: u32| from + Duration::from_millis(u64::from(ms));
        let release = Release {
            started_at,
            deadline: limit(since, wait_ms).max(limit(now, wait_ms.min(CLEAN_WAIT_MS))),
        };
        self.go_on_rewriting(session, draft, provider, by, Some(release));
    }

    /// Ends the polish step with what the model has answered so far.
    pub(super) fn finish_rewriting(&mut self) {
        let Some(mut rewriting) = self.rewriting.take() else {
            return;
        };
        let Some(release) = rewriting.release else {
            return;
        };
        let missing = |source| !rewriting.answers.contains_key(source);
        match (&rewriting.running, self.writer_ms_per_word) {
            // It was given up and may have needed far longer, so it counts as clearly slower. The
            // first request of a helper also waits for the model to load, which says nothing.
            (Some(running), known) if rewriting.by == By::Local && self.writer_loaded => {
                let at_least = running.ms_per_word() * 1.25;
                self.writer_ms_per_word = Some(known.unwrap_or(0.0).max(at_least));
            }
            // The computer may have been busy with something else then. After a while it is asked
            // again.
            (None, Some(known)) if rewriting.draft.sources().any(missing) => {
                self.writer_ms_per_word = Some(known * 0.95);
            }
            _ => {}
        }
        rewriting.stop_running();
        let session = rewriting.session;
        let mode = rewriting.draft.mode.clone();
        let rules_text = rewriting.draft.rules.text.clone();
        let mut finished = rewriting
            .draft
            .finish(&rewriting.answers, &self.vocab_matcher);
        let still_loading = match rewriting.by {
            By::Local => !self.writer_loaded,
            By::Apple => !self.apple.loaded,
            By::Service => false,
        };
        if finished.outcome == Some(RewriteOutcome::TooSlow) && still_loading {
            finished.outcome = Some(RewriteOutcome::StillLoading);
        }
        // This Mac said only now that it has no such model. The rules wrote the prompt, and the
        // next dictation gets the installed model.
        let no_such_model = |answer: &Answer| matches!(answer, Err(Miss::Failed(error)) if apple::is_missing(error));
        if rewriting.by == By::Apple && rewriting.answers.values().any(no_such_model) {
            finished.outcome = None;
            finished.partly = None;
            self.handle_apple_model_missing();
        }
        let password_field = matches!(
            &finished.outcome,
            Some(RewriteOutcome::Refused(reason)) if reason == PASSWORD_FIELD
        );
        match finished.outcome {
            Some(outcome) if !only_cuts(&mode) => self.rewrite_ended(session, &mode, outcome),
            Some(outcome) if finished.used && finished.text != rules_text => {
                self.rewrite_ended(session, &mode, outcome);
            }
            Some(outcome) => {
                if let Some(reason) = outcome.fell_back() {
                    self.log_fell_back(session, &mode, reason);
                }
            }
            None => {}
        }
        if let Some(reason) = finished.partly {
            self.log_fell_back(session, &mode, reason);
        }
        // A password field found while a rule's style was being written: the selected mode's
        // text goes out instead, as it would with styles off.
        let selected = if password_field {
            self.set_style_aside(session, SetAside::PasswordField)
        } else {
            None
        };
        let (text, hits) = match selected {
            Some(text) => (text, Vec::new()),
            None => (finished.text, finished.hits),
        };
        self.finish_polish(session, text, hits, release.started_at);
    }

    fn finish_polish(
        &mut self,
        session: SessionId,
        text: String,
        hits: Vec<VocabId>,
        started_at: Instant,
    ) {
        self.record_vocab_hits_later(hits);
        self.apply_session_event(SessionEvent::Polished {
            session,
            text,
            polish_ms: elapsed_ms(started_at),
        });
    }

    pub(super) fn cancel_rewriting(&mut self) {
        if let Some(mut rewriting) = self.rewriting.take() {
            rewriting.stop_running();
        }
    }

    /// Keeps how the rewrite of `session` in `mode` went for History, and logs why its text was
    /// not used. Reads nothing from the disk: the text has yet to go out.
    fn rewrite_ended(&mut self, session: SessionId, mode: &Mode, outcome: RewriteOutcome) {
        // Word rules write the built-in modes by themselves, so History misses no model there. A
        // service that was picked for one is missed.
        let picked_a_service =
            matches!(&mode.polish, PolishBackend::Llm(id) if *id != ProviderId::local());
        if outcome == RewriteOutcome::NoModel
            && !matches!(mode.kind, ModeKind::Custom { .. })
            && !picked_a_service
        {
            return;
        }
        if let Some(reason) = outcome.fell_back() {
            self.log_fell_back(session, mode, reason);
        }
        let service = outcome != RewriteOutcome::NoModel
            && matches!(&mode.polish, PolishBackend::Llm(id) if self.settings.providers.iter()
                .any(|p| &p.id == id && !matches!(p.kind, ProviderKind::LocalLlama { .. })));
        if let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) {
            meta.rewrite = Some(Rewrite { outcome, service });
        }
    }

    pub(super) fn log_fell_back(&mut self, session: SessionId, mode: &Mode, reason: &str) {
        self.log
            .emit(LogEvent::RewriteFellBack(Box::new(FallbackLogPayload {
                at_ms: epoch_ms(),
                session: session.0,
                mode: mode.id.to_string(),
                reason: reason.to_owned(),
            })));
    }

    /// The model for a text that is not a dictation under way, for `PolishJob::run`.
    pub(super) fn polish_job(&mut self, mode: Mode, timeout_ms: Option<u32>) -> PolishJob {
        let mut not_ready = false;
        let mut provider = match self.writer(None, &mode) {
            Writer::Model { provider, by } => Some((provider, by)),
            Writer::Rules | Writer::Missing(_) => None,
        };
        // Whether this Mac runs Apple's model shows only when it is asked.
        let instead = if matches!(provider, Some((_, By::Apple))) {
            self.local_llama_provider(&mode)
        } else {
            None
        };
        let mut wait_ms = timeout_ms.unwrap_or(self.settings.llm_timeout_ms).max(1);
        if only_cuts(&mode) && timeout_ms.is_none() {
            wait_ms = wait_ms.min(CLEAN_WAIT_MS);
            // As after a release: the next text finds the model loaded.
            if let Some((cold, _)) = provider.take_if(|(provider, _)| !provider.is_ready_now()) {
                not_ready = true;
                self.warm_writer(cold, By::Local, mode.clone());
            }
        }
        if provider.is_some() || not_ready {
            self.rearm_idle_unload();
        }
        PolishJob {
            mode,
            provider,
            instead,
            not_ready,
            wait_ms,
            vocab: self.vocab_entries.clone(),
            matcher: self.vocab_matcher.clone(),
            smart_formatting: self.settings.smart_formatting,
            app: None,
            own_name: self.own_name.clone(),
        }
    }

    /// The words that may be in `session` and that a model spells wrong when nobody tells it.
    fn names_for_model(&self, session: SessionId) -> Vec<String> {
        let mut names = taught(&self.vocab_entries);
        if let Some(nearby) = self.names_nearby(session) {
            names.extend(nearby.hints());
        }
        names
    }

    /// Where the words of `session` go, and who writes them.
    pub(super) fn about(&self, session: SessionId) -> About<'_> {
        let meta = self.active_meta.as_ref().filter(|m| m.session == session);
        About {
            to_mail: meta.is_some_and(|m| m.to_mail),
            place: meta.map_or(CodePlace::Prose, |m| {
                CodePlace::of(m.looked_at.as_ref(), &m.mode.kind)
            }),
            own_name: self.own_name.get().and_then(Option::as_ref),
            nearby: self.names_nearby(session),
        }
    }

    pub(super) fn spawn_polish_text(
        &mut self,
        text: String,
        mode_id: Option<ModeId>,
        timeout_ms: Option<u32>,
        app: Option<AppContext>,
        reply: Reply<Result<PolishRun>>,
    ) {
        let target_id = mode_id.unwrap_or_else(|| self.settings.mode.clone());
        let Some(mode) = self.settings.find_mode(&target_id) else {
            let _ = reply.send(Err(InflectError::Io(format!("unknown mode: {target_id}"))));
            return;
        };
        let job = self.polish_job(mode, timeout_ms).for_app(app);
        let self_tx = self.self_tx.clone();
        if let Ok(handle) = thread::Builder::new()
            .name("inflect-polish".to_owned())
            .spawn(move || {
                let transcript = Transcript {
                    text,
                    ..empty_transcript()
                };
                let result = job.run(&transcript).map(|(run, ids)| {
                    if !ids.is_empty() {
                        let _ = self_tx.send(EngineMsg::RecordVocabHits { ids });
                    }
                    run
                });
                let _ = reply.send(result);
            })
        {
            self.track_llm_thread(handle);
        }
    }

    /// The rules format a dictation when the setting is on and the recognizer did not report
    /// another language. The rules also check the text itself before they change it.
    pub(super) fn text_formatting(&self, language: Option<&str>) -> Formatting {
        Formatting::for_language(self.settings.smart_formatting, language)
    }

    /// The prompt depends on the setting alone, so the instructions primed at key down are the
    /// ones the request after release sends.
    fn prompt_formatting(&self) -> Formatting {
        Formatting::for_language(self.settings.smart_formatting, None)
    }
}

/// A text polished outside a dictation: from Settings, the command line, or an audio file. It
/// goes through the same pieces and the same checks, one request after another.
pub(super) struct PolishJob {
    mode: Mode,
    provider: Option<(Arc<dyn LlmProvider>, By)>,
    /// The installed model, for when Apple's turns out to be missing.
    instead: Option<Arc<dyn LlmProvider>>,
    /// Clean's model is still loading, so the rules write this text.
    not_ready: bool,
    wait_ms: u32,
    vocab: Vec<VocabEntry>,
    matcher: Arc<VocabMatcher>,
    smart_formatting: bool,
    /// The app the text is for, when the caller knows it.
    app: Option<AppContext>,
    own_name: Arc<OnceLock<Option<OwnName>>>,
}

impl PolishJob {
    pub(super) fn for_app(self, app: Option<AppContext>) -> Self {
        Self { app, ..self }
    }

    pub(super) fn run(mut self, transcript: &Transcript) -> Result<(PolishRun, Vec<VocabId>)> {
        let started = Instant::now();
        let warm_by = started + Duration::from_millis(u64::from(self.wait_ms));
        if let Some((apple, By::Apple)) = &self.provider
            && let Err(error) = apple.warm(warm_by)
            && apple::is_missing(&error.to_string())
        {
            self.provider = self.instead.take().map(|llama| (llama, By::Local));
        }
        let by = match &self.provider {
            Some((_, by)) => *by,
            None if only_cuts(&self.mode) => By::Local,
            None => By::Service,
        };
        let draft = Draft::new(
            Spoken::Heard(&transcript.text),
            &self.mode,
            &self.matcher,
            Formatting::for_language(self.smart_formatting, transcript.language.as_deref()),
            Formatting::for_language(self.smart_formatting, None),
            by,
            About {
                to_mail: self.app.as_ref().is_some_and(is_mail),
                place: CodePlace::of(self.app.as_ref(), &self.mode.kind),
                own_name: self.own_name.get().and_then(Option::as_ref),
                nearby: None,
            },
        )?;
        let draft = match &self.provider {
            Some((provider, _)) => draft.for_provider(provider.as_ref(), || taught(&self.vocab)),
            None => draft,
        };
        let rules_ms = elapsed_ms(started);
        let mut run = PolishRun {
            raw_text: transcript.text.clone(),
            final_text: String::new(),
            mode_id: self.mode.id.clone(),
            used_llm: false,
            fallback_reason: None,
            model_text: None,
            rules_ms,
            llm_ms: None,
            total_ms: 0,
        };
        let sources: Vec<String> = draft.sources().cloned().collect();
        let Some((provider, _)) = self.provider else {
            run.fallback_reason = match &self.mode.polish {
                // The rules lay a prompt out. Nothing is missing.
                PolishBackend::Llm(_) if draft.prompt.is_some() => None,
                PolishBackend::Llm(_) => Some("no language model for this mode".to_owned()),
                PolishBackend::Rules => (self.not_ready && !sources.is_empty())
                    .then(|| "local model not ready".to_owned()),
            };
            run.final_text = draft.rules.text;
            run.total_ms = elapsed_ms(started);
            return Ok((run, draft.rules.matched_ids));
        };

        // With nothing to ask the text still gets what every answer would have given, as a
        // dictation does.
        let asks = !sources.is_empty();
        let asked = Instant::now();
        let deadline = asked + Duration::from_millis(u64::from(self.wait_ms));
        let mut answers: HashMap<String, Answer> = HashMap::new();
        for source in sources {
            if answers.contains_key(&source) || Instant::now() >= deadline {
                continue;
            }
            let answer = match draft.request(&source, &self.vocab, deadline) {
                Ok(request) => ask_and_wait(&provider, request, by.local(), deadline),
                Err(error) => Err(Miss::Failed(error.to_string())),
            };
            answers.insert(source, answer);
        }
        let wrote: Vec<&str> = draft
            .sources()
            .filter_map(|source| answers.get(source)?.as_deref().ok())
            .collect();
        run.model_text = (!wrote.is_empty()).then(|| wrote.join("\n"));
        run.llm_ms = asks.then(|| elapsed_ms(asked));
        let finished = draft.finish(&answers, &self.matcher);
        run.used_llm = finished.used;
        run.fallback_reason = finished.why_not;
        run.final_text = finished.text;
        run.total_ms = elapsed_ms(started);
        Ok((run, finished.hits))
    }
}

fn taught(entries: &[VocabEntry]) -> Vec<String> {
    entries
        .iter()
        .filter(|entry| entry.enabled && entry.in_names.is_empty())
        .map(|entry| entry.term.clone())
        .collect()
}

/// One request, given up at `deadline` without ending the helper.
fn ask_and_wait(
    provider: &Arc<dyn LlmProvider>,
    mut request: LlmRequest,
    local: bool,
    deadline: Instant,
) -> Answer {
    if local {
        request.deadline = deadline + LOCAL_ANSWER_LIMIT;
    }
    let cancel = LlmCancel::new();
    let (tx, rx) = mpsc::channel();
    let asked = (Arc::clone(provider), cancel.clone());
    let spawned = thread::Builder::new()
        .name("inflect-llm-sync".to_owned())
        .spawn(move || {
            let (provider, cancel) = asked;
            let _ = tx.send(provider.complete_cancellable(&request, &cancel, &mut |_| {}));
        });
    if let Err(error) = spawned {
        return Err(Miss::Failed(format!("spawn rewrite: {error}")));
    }
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(result) => answer_of(result, MAX_LLM_TOKENS),
        Err(_) => {
            cancel.cancel();
            provider.cancel_in_flight();
            Err(Miss::TooSlow)
        }
    }
}

/// `most` is how many tokens the answer could have.
pub(super) fn answer_of(result: Result<LlmResponse>, most: u32) -> Answer {
    match result {
        // The model on this computer does not say that it stopped before the end.
        Ok(LlmResponse {
            completion_tokens: Some(wrote),
            ..
        }) if wrote >= most => Err(Miss::Failed("the answer was cut off".to_owned())),
        Ok(response) => Ok(response.text),
        // Every provider says so when its time is up.
        Err(InflectError::Network(message)) if message.contains("deadline expired") => {
            Err(Miss::TooSlow)
        }
        Err(error) => Err(Miss::Failed(error.to_string())),
    }
}

/// These keep the speaker's words; any sampling only invites rewording.
fn temperature_for(mode: &Mode) -> f32 {
    if matches!(
        mode.kind,
        ModeKind::Prompt | ModeKind::Clean | ModeKind::Professional
    ) {
        0.0
    } else {
        0.2
    }
}

fn merge_vocab_hits(pre: &[VocabId], post: &[VocabId]) -> Vec<VocabId> {
    let mut pre_counts: HashMap<&VocabId, usize> = HashMap::new();
    for id in pre {
        *pre_counts.entry(id).or_default() += 1;
    }
    let mut post_counts: HashMap<&VocabId, usize> = HashMap::new();
    for id in post {
        *post_counts.entry(id).or_default() += 1;
    }

    let mut out = Vec::with_capacity(pre.len().max(post.len()));
    let mut seen = HashMap::new();
    for id in pre.iter().chain(post.iter()) {
        if seen.insert(id, ()).is_some() {
            continue;
        }
        let count = pre_counts
            .get(id)
            .copied()
            .unwrap_or(0)
            .max(post_counts.get(id).copied().unwrap_or(0));
        for _ in 0..count {
            out.push(id.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_that_ran_into_the_limit_is_not_used() {
        let answer = |tokens| {
            let answer = LlmResponse {
                text: "Half of it".to_owned(),
                infer_ms: 1,
                prompt_tokens: None,
                completion_tokens: tokens,
            };
            answer_of(Ok(answer), MAX_LLM_TOKENS)
        };
        assert!(answer(Some(MAX_LLM_TOKENS)).is_err());
        assert!(answer(Some(MAX_LLM_TOKENS - 1)).is_ok());
        assert!(answer(None).is_ok());
    }
}
