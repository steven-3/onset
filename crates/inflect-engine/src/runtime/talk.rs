//! The shortcut that talks to Onset itself. It records and recognizes like a dictation, and then
//! the words go to the shell (`EngineObserver::on_talk`) and nowhere else: no model rewrites them, and
//! they are not pasted, not in History and not in the log, also when it fails or is cancelled. The app in
//! front is not looked at. What the words mean is decided in `helper::ask`.
//!
//! A question goes to a service only here, and only to the one the user picked for it.

use super::rewrite::{About, Miss, answer_of, written_by_rules};
use super::{EngineActor, EngineMsg, ObserverEvent, Reply, StyleState};
use crate::engine::Engine;
use inflect_core::{
    Activation, CodePlace, InflectError, LlmProvider, LlmRequest, Mode, SessionEvent, SessionState,
    Transcript,
};
use inflect_text::Spoken;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// How long a modifier alone has to be held. A shortcut such as Right Command and C is over by
/// then, so it opens no microphone.
const HELD: Duration = Duration::from_millis(200);
/// Nobody looks at the bar for longer than this.
const ANSWER_LIMIT: Duration = Duration::from_secs(20);
/// Between two parts of an answer. Nobody sees more of them than 20 in a second.
const PART_PAUSE: Duration = Duration::from_millis(50);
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

/// What comes back of a question.
pub(super) enum Said {
    /// The next words.
    More(String),
    /// The whole answer, or why there is none, also after some of its words.
    Done(std::result::Result<String, NoAnswer>),
}

impl Engine {
    /// Asks the service the user picked for questions, and waits for the answer. The shell gives
    /// what `HelperDesk::talked` made for it, and `on_part` gets the text so far while it comes.
    pub fn answer(
        &self,
        system: &str,
        user: &str,
        on_part: &mut dyn FnMut(&str),
    ) -> std::result::Result<String, NoAnswer> {
        let (system, user) = (system.to_owned(), user.to_owned());
        let (reply, said) = mpsc::channel();
        self.send(EngineMsg::Request(Box::new(move |engine| {
            engine.answer(system, user, reply);
        })));
        listen(&said, on_part)
    }
}

/// Hands on the text so far: the first words at once, and what follows after a pause each time.
fn listen(
    said: &Receiver<Said>,
    on_part: &mut dyn FnMut(&str),
) -> std::result::Result<String, NoAnswer> {
    let mut text = String::new();
    let mut told = 0;
    let mut next = Instant::now();
    loop {
        let news = if text.len() > told {
            said.recv_timeout(next.saturating_duration_since(Instant::now()))
        } else {
            said.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match news {
            Ok(Said::More(words)) => text.push_str(&words),
            Ok(Said::Done(answer)) => return answer,
            Err(RecvTimeoutError::Timeout) => {}
            // The engine is shut down.
            Err(RecvTimeoutError::Disconnected) => return Err(NoAnswer::Failed),
        }
        if text.len() > told && Instant::now() >= next {
            on_part(&text);
            told = text.len();
            next = Instant::now() + PART_PAUSE;
        }
    }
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

    /// What Clean writes by its rules: with the words of the vocabulary and without filler. No model
    /// is asked, so an answer waits for nothing. Words that are all filler stay.
    fn talk_text(&self, transcript: &Transcript) -> String {
        let mode = Mode::clean();
        let about = About {
            to_mail: false,
            place: CodePlace::of(None, &mode.kind),
            own_name: self.own_name.get().and_then(Option::as_ref),
            nearby: None,
        };
        written_by_rules(
            Spoken::Heard(&transcript.text),
            &mode,
            &self.vocab_matcher,
            self.text_formatting(transcript.language.as_deref()),
            about,
        )
        .ok()
        .map(|(written, _)| written.text)
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| transcript.text.clone())
    }

    /// Ends it as a cancel that keeps nothing does, and hands over the words.
    pub(super) fn talk_heard(&mut self, transcript: Transcript) {
        let text = self.talk_text(&transcript);
        self.apply_session_event(SessionEvent::Cancel { keep: false });
        let words = text.trim();
        if !words.is_empty() {
            self.tell(ObserverEvent::Talk(words.to_owned()));
        }
    }

    pub(super) fn escape_in_idle(&self) {
        if self.settings.helper.talk {
            self.tell(ObserverEvent::Escape);
        }
    }

    /// While the user talks: a question then finds an open connection. Whether there will be one is
    /// not known yet, and the service hears nothing of it.
    pub(super) fn connect_for_a_question(&mut self) {
        let Some(provider) = self.answering_service() else {
            return;
        };
        let _ = thread::Builder::new()
            .name("inflect-answer-connect".to_owned())
            .spawn(move || {
                let _ = provider.warm(Instant::now() + ANSWER_LIMIT);
            });
    }

    /// Asks the service that may answer questions. It gets these two texts and nothing else.
    fn answer(&mut self, system: String, user: String, reply: Reply<Said>) {
        let Some(provider) = self.answering_service() else {
            let _ = reply.send(Said::Done(Err(NoAnswer::Off)));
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
                let answer = ask(provider.as_ref(), &request, &reply);
                let _ = reply.send(Said::Done(answer));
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

fn ask(
    provider: &dyn LlmProvider,
    request: &LlmRequest,
    reply: &Reply<Said>,
) -> std::result::Result<String, NoAnswer> {
    let mut began = false;
    let answer = provider.complete(request, &mut |words| {
        began = true;
        let _ = reply.send(Said::More(words.to_owned()));
    });
    // The service was not reached, unlike one that answered with an error or stopped in the middle.
    let unreached = !began
        && matches!(&answer, Err(InflectError::Network(why))
        if !why.contains("deadline expired") && !why.contains("(HTTP "));
    match answer_of(answer, request.max_tokens) {
        Ok(text) if text.trim().is_empty() => Err(NoAnswer::Failed),
        Ok(text) => Ok(text),
        Err(Miss::TooSlow) => Err(NoAnswer::TooSlow),
        Err(_) if unreached => Err(NoAnswer::Offline),
        Err(_) => Err(NoAnswer::Failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fast_answer_is_told_in_few_parts_and_a_slow_one_leaves_no_word_behind() {
        let (reply, said) = mpsc::channel();
        let began = Instant::now();
        let service = thread::spawn(move || {
            for _ in 0..200 {
                reply.send(Said::More("word ".to_owned())).unwrap();
                thread::sleep(Duration::from_millis(1));
            }
            // The last words are shown although nothing follows for a while.
            thread::sleep(Duration::from_millis(500));
            reply.send(Said::Done(Ok("whole".to_owned()))).unwrap();
        });
        let mut parts: Vec<(Duration, String)> = Vec::new();
        let answer = listen(&said, &mut |text| {
            parts.push((began.elapsed(), text.to_owned()));
        });
        service.join().unwrap();
        assert_eq!(answer.as_deref(), Ok("whole"));
        assert_eq!(parts.last().unwrap().1, "word ".repeat(200));
        for two in parts.windows(2) {
            assert!(two[1].0 - two[0].0 >= PART_PAUSE, "{parts:?}");
            assert!(two[1].1.starts_with(&two[0].1), "{parts:?}");
        }
    }

    #[test]
    fn an_engine_that_is_gone_leaves_nobody_waiting() {
        let (reply, said) = mpsc::channel();
        reply.send(Said::More("Half an".to_owned())).unwrap();
        drop(reply);
        assert_eq!(listen(&said, &mut |_| {}), Err(NoAnswer::Failed));
    }
}
