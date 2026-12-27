//! The shortcut that talks to Onset itself. It records and recognizes like a dictation, and then
//! the words go to the shell (`EngineObserver::on_talk`) and nowhere else: they are not rewritten,
//! not pasted, not in History and not in the log, also when it fails or is cancelled. The app in
//! front is not looked at. What the words mean is decided in `helper::ask`.
//!
//! A question goes to a service only here, and only to the one the user picked for it.

use super::rewrite::{Miss, answer_of};
use super::{EngineActor, ObserverEvent, Reply, StyleState};
use inflect_core::{
    Activation, InflectError, LlmProvider, LlmRequest, SessionEvent, SessionState, Transcript,
};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// How long a modifier alone has to be held. A shortcut such as Right Command and C is over by
/// then, so it opens no microphone.
const HELD: Duration = Duration::from_millis(200);
/// Nobody looks at the bar for longer than this.
const ANSWER_LIMIT: Duration = Duration::from_secs(8);
/// Some models think in tokens before they write.
const MOST_TOKENS: u32 = 2_048;

/// Why there is no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAnswer {
    /// No service may answer.
    Off,
    TooSlow,
    Offline,
    /// The service refused, or wrote nothing.
    Failed,
}

/// The key went down, and is not held for long enough yet.
pub(super) struct Pressed {
    until: Instant,
    at_ms: u64,
}

impl EngineActor {
    pub(super) fn talk_pressed(&mut self, at_ms: u64) {
        let Some(shortcut) = self.settings.talk_shortcut() else {
            return;
        };
        if self.session != SessionState::Idle {
            return;
        }
        if shortcut.is_modifier_only() {
            let until = Instant::now() + HELD;
            self.talk_pressed = Some(Pressed { until, at_ms });
        } else {
            self.start_talk(at_ms);
        }
    }

    pub(super) fn talk_deadline(&self) -> Option<Instant> {
        self.talk_pressed.as_ref().map(|pressed| pressed.until)
    }

    pub(super) fn talk_is_held(&mut self) {
        if let Some(pressed) = self.talk_pressed.take() {
            self.start_talk(pressed.at_ms);
        }
    }

    fn start_talk(&mut self, at_ms: u64) {
        if self.session != SessionState::Idle || !self.settings.helper.talk {
            return;
        }
        let model = match self.preflight_for_dictation() {
            Ok(model) => model,
            Err(error) => {
                self.emit_observer(ObserverEvent::Error(error));
                self.emit_status_if_changed();
                return;
            }
        };
        let session = self.allocate_session_id();
        self.begin_session_meta(session, model);
        if let Some(meta) = &mut self.active_meta {
            meta.talk = true;
            meta.auto = false;
            meta.style = StyleState::Decided(None);
        }
        self.tell(ObserverEvent::TalkStarted);
        self.apply_session_event(SessionEvent::HotkeyDown {
            session,
            at_ms,
            activation: Activation::Hold,
        });
    }

    /// What is recorded now is for Onset, and not a dictation.
    pub(super) fn is_talk(&self) -> bool {
        self.active_meta.as_ref().is_some_and(|meta| meta.talk)
    }

    /// Ends it as a cancel that keeps nothing does, and hands over the words.
    pub(super) fn talk_heard(&mut self, transcript: Transcript) {
        self.apply_session_event(SessionEvent::Cancel { keep: false });
        let words = transcript.text.trim();
        if !words.is_empty() {
            self.tell(ObserverEvent::Talk(words.to_owned()));
        }
    }

    pub(super) fn escape_in_idle(&self) {
        if self.settings.helper.talk {
            self.tell(ObserverEvent::Escape);
        }
    }

    /// Asks the service that may answer questions. It gets these two texts and nothing else.
    pub(super) fn answer(
        &mut self,
        system: String,
        user: String,
        reply: Reply<std::result::Result<String, NoAnswer>>,
    ) {
        let Some(provider) = self.answering_service() else {
            let _ = reply.send(Err(NoAnswer::Off));
            return;
        };
        let request = LlmRequest {
            system_prompt: system,
            user_prompt: user,
            max_tokens: MOST_TOKENS,
            temperature: 0.2,
            deadline: Instant::now() + ANSWER_LIMIT,
        };
        // Quitting does not wait for it: nothing is lost with an answer.
        let _ = thread::Builder::new()
            .name("inflect-answer".to_owned())
            .spawn(move || {
                let _ = reply.send(ask(provider.as_ref(), &request));
            });
    }

    fn answering_service(&mut self) -> Option<Arc<dyn LlmProvider>> {
        let id = self.settings.helper.answers.clone()?;
        if !self.settings.helper.talk || !self.settings.is_a_service(&id) {
            return None;
        }
        let config = self.resolve_provider_config(&id, false)?;
        self.get_or_build_llm(&config).ok()
    }
}

fn ask(provider: &dyn LlmProvider, request: &LlmRequest) -> std::result::Result<String, NoAnswer> {
    let answer = provider.complete(request, &mut |_| {});
    // The service was not reached, unlike one that answered with an error.
    let unreached = matches!(&answer, Err(InflectError::Network(why))
        if !why.contains("deadline expired") && !why.contains("(HTTP "));
    match answer_of(answer, request.max_tokens) {
        Ok(text) if text.trim().is_empty() => Err(NoAnswer::Failed),
        Ok(text) => Ok(text),
        Err(Miss::TooSlow) => Err(NoAnswer::TooSlow),
        Err(_) if unreached => Err(NoAnswer::Offline),
        Err(_) => Err(NoAnswer::Failed),
    }
}
