//! Applying the slips a speaker announces ("oh fuck, I meant Wednesday"). When the user has picked
//! a connected service for it, the service reads a dictation in which a slip may be announced once,
//! after release, and says what was meant. Every other dictation stays here and waits for nobody. Then the text is written as ever, from those words. Without an answer in
//! time, or with one that cannot be what was meant, it is written from what was heard.
//!
//! Picking the service is the consent: this is the one case in which words leave the computer in
//! a style that an app rule chose. What keeps them here otherwise keeps them here too: a password
//! field, a cancel, and nothing is sent while the user is still speaking.

use super::rewrite::{Answer, Miss, PASSWORD_FIELD, answer_of, with_names_nearby};
use super::{ActiveSessionMeta, EngineActor, EngineMsg};
use inflect_core::{
    LlmCancel, LlmProvider, LlmRequest, ModeKind, Rewrite, RewriteOutcome, SessionId, SessionState,
    Transcript,
};
use inflect_text::{Formatting, announces_a_slip, build_correction_prompt, meant_by_model};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

/// The most an answer may have, in tokens. Some models think in tokens before they write.
const MOST_TOKENS: u32 = 4_096;

/// Where the correction of a dictation stands.
#[derive(Default)]
pub(crate) enum Correction {
    /// Nothing was sent, and with the setting off nothing will be.
    #[default]
    NotAsked,
    Asked(Asked),
    Done {
        /// The words that were meant, or `None` when what was heard counts.
        meant: Option<String>,
        rewrite: Rewrite,
    },
}

pub(crate) struct Asked {
    /// What was sent, which the answer is held against.
    heard: String,
    asked_at: Instant,
    deadline: Instant,
    provider: Arc<dyn LlmProvider>,
    cancel: LlmCancel,
}

impl Asked {
    fn stop(&self) {
        self.cancel.cancel();
        self.provider.cancel_in_flight();
    }
}

impl ActiveSessionMeta {
    /// The words a service said were meant.
    pub(super) fn meant(&self) -> Option<&str> {
        match &self.correction {
            Correction::Done { meant, .. } => meant.as_deref(),
            _ => None,
        }
    }

    /// How the models that worked on the words did, together, for History.
    pub(super) fn how_it_was_written(&self) -> Option<Rewrite> {
        let Correction::Done { rewrite: fixed, .. } = &self.correction else {
            return self.rewrite.clone();
        };
        let Some(styled) = &self.rewrite else {
            return Some(fixed.clone());
        };
        let worked = |rewrite: &Rewrite| rewrite.outcome.fell_back().is_none();
        Some(Rewrite {
            outcome: match (worked(fixed), worked(styled)) {
                (true, true) => styled.outcome.clone(),
                (false, false) => fixed.outcome.clone(),
                _ => RewriteOutcome::PartlyUsed,
            },
            service: fixed.service || styled.service,
        })
    }
}

impl EngineActor {
    /// Asks what was meant with `transcript`, once. Returns whether an answer is awaited, which
    /// goes on with `execute_polish`. The time limit runs from `since`.
    pub(super) fn waits_for_what_was_meant(
        &mut self,
        session: SessionId,
        transcript: &Transcript,
        since: Instant,
    ) -> bool {
        let Some(id) = self.settings.fix_slips.clone() else {
            return false;
        };
        match self.active_meta.as_ref().filter(|m| m.session == session) {
            Some(meta) => match meta.correction {
                Correction::NotAsked => {}
                Correction::Asked(_) => return true,
                Correction::Done { .. } => return false,
            },
            None => return false,
        }
        let mode = self.dictation_mode(Some(session));
        let formatting = self.text_formatting(transcript.language.as_deref());
        // Raw keeps every word. The announcements the check knows are English.
        if matches!(mode.kind, ModeKind::Raw)
            || formatting == Formatting::Foreign
            || !announces_a_slip(&transcript.text)
            || !self.settings.is_a_service(&id)
        {
            return false;
        }
        let provider = self
            .resolve_provider_config(&id, false)
            .and_then(|config| self.get_or_build_llm(&config).ok());
        let Some(provider) = provider else {
            self.correction_done(session, None, RewriteOutcome::ModelError);
            return false;
        };
        let heard = with_names_nearby(
            &transcript.text,
            &mode,
            &self.matcher_for(session),
            formatting,
            self.about(session),
        )
        .into_owned();
        let limit = Duration::from_millis(u64::from(self.settings.llm_timeout_ms.max(1)));
        let asked = Asked {
            heard,
            asked_at: since,
            deadline: since + limit,
            provider,
            cancel: LlmCancel::new(),
        };
        self.look_at_field_on_release(session);
        if !self.send_for_what_was_meant(session, &asked) {
            self.correction_done(session, None, RewriteOutcome::ModelError);
            return false;
        }
        if let Some(meta) = self.active_meta.as_mut() {
            meta.correction = Correction::Asked(asked);
        }
        true
    }

    fn send_for_what_was_meant(&mut self, session: SessionId, asked: &Asked) -> bool {
        let prompt = build_correction_prompt(&asked.heard);
        let words = u32::try_from(asked.heard.split_whitespace().count()).unwrap_or(u32::MAX);
        let most = words.saturating_mul(3).saturating_add(1_024);
        let request = LlmRequest {
            system_prompt: prompt.system,
            user_prompt: prompt.user,
            max_tokens: most.min(MOST_TOKENS),
            temperature: 0.0,
            deadline: asked.deadline,
        };
        let into_the_field = self.words_go_into_the_field();
        let field = self.field_of(session);
        let dictation_cancelled = self.active_meta.as_ref().map(|m| m.cancel_flag.clone());
        let (provider, cancel) = (Arc::clone(&asked.provider), asked.cancel.clone());
        let tx = self.self_tx.clone();
        let spawned = thread::Builder::new()
            .name("inflect-fix-slips".to_owned())
            .spawn(move || {
                let secret = into_the_field
                    && field
                        .as_ref()
                        .is_none_or(|field| field.secret_at_release(request.deadline));
                let cancelled = || {
                    cancel.is_cancelled()
                        || dictation_cancelled
                            .as_ref()
                            .is_some_and(|flag| flag.load(Ordering::SeqCst))
                };
                if cancelled() {
                    return;
                }
                let answer = if secret {
                    Err(Miss::PasswordField)
                } else {
                    let answer = provider.complete_cancellable(&request, &cancel, &mut |_| {});
                    answer_of(answer, request.max_tokens)
                };
                if !cancelled() {
                    let _ = tx.send(EngineMsg::Meant { session, answer });
                }
            });
        match spawned {
            Ok(handle) => {
                self.track_llm_thread(handle);
                true
            }
            Err(_) => false,
        }
    }

    /// The service answered, or cannot.
    pub(super) fn handle_meant(&mut self, session: SessionId, answer: Answer) {
        let Some(asked) = self.take_asked(session) else {
            return;
        };
        let (meant, outcome) = match answer {
            Ok(wrote) => match meant_by_model(&asked.heard, &wrote) {
                Ok(meant) => (Some(meant), RewriteOutcome::Used),
                Err(reason) => (None, RewriteOutcome::Refused(reason.as_str().to_owned())),
            },
            Err(Miss::PasswordField) => (None, RewriteOutcome::Refused(PASSWORD_FIELD.to_owned())),
            Err(Miss::TooSlow) => (None, RewriteOutcome::TooSlow),
            Err(Miss::Failed(_)) => (None, RewriteOutcome::ModelError),
        };
        self.go_on_with(session, &asked, meant, outcome);
    }

    pub(super) fn correction_deadline(&self) -> Option<Instant> {
        match &self.active_meta.as_ref()?.correction {
            Correction::Asked(asked) => Some(asked.deadline),
            _ => None,
        }
    }

    /// Nobody waits any longer for what was meant.
    pub(super) fn correction_time_is_up(&mut self) {
        let Some(session) = self.active_meta.as_ref().map(|m| m.session) else {
            return;
        };
        if let Some(asked) = self.take_asked(session) {
            asked.stop();
            self.go_on_with(session, &asked, None, RewriteOutcome::TooSlow);
        }
    }

    /// The dictation is over, or was cancelled.
    pub(super) fn cancel_correction(&mut self) {
        let session = self.active_meta.as_ref().map(|m| m.session);
        if let Some(asked) = session.and_then(|session| self.take_asked(session)) {
            asked.stop();
        }
    }

    fn take_asked(&mut self, session: SessionId) -> Option<Asked> {
        let meta = self.active_meta.as_mut().filter(|m| m.session == session)?;
        match std::mem::take(&mut meta.correction) {
            Correction::Asked(asked) => Some(asked),
            other => {
                meta.correction = other;
                None
            }
        }
    }

    fn go_on_with(
        &mut self,
        session: SessionId,
        asked: &Asked,
        meant: Option<String>,
        outcome: RewriteOutcome,
    ) {
        self.correction_done(session, meant, outcome);
        let SessionState::Polishing { transcript, .. } = &self.session else {
            return;
        };
        let transcript = transcript.clone();
        self.write_out(session, transcript, asked.asked_at);
    }

    fn correction_done(
        &mut self,
        session: SessionId,
        meant: Option<String>,
        outcome: RewriteOutcome,
    ) {
        if let Some(reason) = outcome.fell_back() {
            let mode = self.dictation_mode(Some(session));
            self.log_fell_back(session, &mode, &format!("fix_slips_{reason}"));
        }
        // A password field was seen before anything went out.
        let service = outcome != RewriteOutcome::Refused(PASSWORD_FIELD.to_owned());
        if let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) {
            meta.correction = Correction::Done {
                meant,
                rewrite: Rewrite { outcome, service },
            };
        }
    }
}
