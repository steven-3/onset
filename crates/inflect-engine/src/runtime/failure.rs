//! What a dictation that fails leaves behind.
//!
//! The speech helper can time out or die, a model may not load, and a microphone can be pulled
//! out in the middle of a sentence. The recording is still there, so it goes the way of a
//! cancelled dictation's: into History, never into whatever is focused by then. The user reads
//! plain words about it, and the log has the reason.

use super::EngineActor;
use super::Reply;
use super::kept::KeptText;
use inflect_core::{
    HistoryStatus, InflectError, InstalledModel, ModelId, NotPastedReason, Result, SessionEvent,
    SessionId, SessionState, Timings, copy,
};

/// Speech model loads that may fail in a row before the audio that waits for one is left until
/// a dictation or a model pick starts the next.
const MAX_FAILED_LOADS: u8 = 2;

/// What a dictation failed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    /// The speech model did not load.
    Load,
    /// The model was loaded, and gave no transcript.
    Recognizer,
    /// The recording could not start or go on.
    Capture,
}

/// Speech model loads, for the audio that waits for one.
#[derive(Default)]
pub(super) struct SpeechLoads {
    failed_in_a_row: u8,
    /// The load in flight was started for that audio alone. Nobody waits for it, so nobody is
    /// told when it fails.
    pub(super) for_kept: bool,
    /// The model the last load failed on.
    broken: Option<ModelId>,
    /// Who waits for the load in flight.
    waiting: Vec<Reply<Result<()>>>,
}

impl SpeechLoads {
    pub(super) fn succeeded(&mut self) {
        for waiting in std::mem::take(self).waiting {
            let _ = waiting.send(Ok(()));
        }
    }

    /// Whether the user has to be told.
    pub(super) fn failed(&mut self, model: &ModelId, error: &InflectError) -> bool {
        self.broken = Some(model.clone());
        let mut asked = false;
        for waiting in std::mem::take(&mut self.waiting) {
            asked = true;
            let _ = waiting.send(Err(error.clone()));
        }
        let for_kept = std::mem::take(&mut self.for_kept);
        self.failed_in_a_row = if for_kept {
            self.failed_in_a_row.saturating_add(1)
        } else {
            1
        };
        !for_kept && !asked
    }

    pub(super) fn may_try_for_kept(&self) -> bool {
        self.failed_in_a_row < MAX_FAILED_LOADS
    }
}

impl EngineActor {
    /// Ends `session` because of `error`. What it recorded goes to History when History is on:
    /// `heard`, or what the capture or a transcription that waits for the model still holds.
    pub(super) fn fail_dictation(
        &mut self,
        session: SessionId,
        fault: Fault,
        error: InflectError,
        heard: Option<Vec<f32>>,
    ) {
        if self.session.session_id() != Some(session) {
            return;
        }
        let keep = self.keeps_dictation();
        let heard = heard.or_else(|| self.take_recording(session, keep));
        self.forget_dead_recognizer();
        let kept = match heard {
            Some(samples) if keep => {
                let mut context = self.kept_context(session, Timings::default());
                context.status = HistoryStatus::NotPasted(NotPastedReason::DeliveryFailed);
                self.kept.keep(context, KeptText::Audio(samples));
                true
            }
            _ => false,
        };
        let told = match fault {
            Fault::Recognizer if self.is_talk() => {
                InflectError::Stt(copy::ASK_NOT_HEARD.to_owned())
            }
            _ => plain_words(fault, &error, kept, keep),
        };
        self.told_on_failure = Some(told);
        self.apply_session_event(SessionEvent::Failed { session, error });
        self.told_on_failure = None;
    }

    /// The speech model the next dictation would use, when it is installed.
    pub(super) fn next_speech_model(&self) -> Option<InstalledModel> {
        match &self.settings.speech_model {
            Some(id) => self.models.find_installed(id).ok().flatten(),
            None => self.resolve_speech_model().ok().flatten(),
        }
    }

    pub(super) fn speech_model_failed(&self) -> bool {
        self.speech_loads.broken.is_some()
            && self.next_speech_model().map(|model| model.spec.id) == self.speech_loads.broken
    }

    pub(super) fn load_speech_model_for(&mut self, reply: Reply<Result<()>>) {
        self.forget_dead_recognizer();
        let Some(model) = self.next_speech_model() else {
            let _ = reply.send(Err(InflectError::NoModel));
            return;
        };
        if self.model_load_in_flight.is_none() {
            // A dictation that runs has it, or fails without it.
            if self.loaded_model.as_ref() == Some(&model.spec.id)
                || self.session != SessionState::Idle
            {
                let _ = reply.send(Ok(()));
                return;
            }
            self.start_model_load(model.spec.id, model.path);
        }
        self.speech_loads.waiting.push(reply);
    }

    /// The speech `session` recorded, if any. Ends the capture when it still runs.
    fn take_recording(&mut self, session: SessionId, keep: bool) -> Option<Vec<f32>> {
        if matches!(self.session, SessionState::Recording { .. }) {
            // No look at release will come.
            if !self.is_talk() {
                self.look_at_field(session, super::field::Moment::Release);
            }
            self.execute_stop_capture(session, !keep);
        }
        let waiting = self.pending_transcribe.take().map(|p| p.captured);
        let captured = waiting.or_else(|| {
            self.captured_for_transcribe
                .take()
                .map(|(_, captured)| captured)
        })?;
        captured.speech.map(|_| captured.samples)
    }

    /// A helper that timed out or died took its model with it. Known at once, the audio that
    /// waits does not lose a try on it, and the next key press loads the model.
    pub(super) fn forget_dead_recognizer(&mut self) {
        let dead =
            self.loaded_model.is_some() && self.stt.try_lock().is_ok_and(|stt| !stt.is_loaded());
        if dead {
            self.loaded_model = None;
            self.loaded_capabilities = None;
            self.kept.set_model(None);
            self.own_voice.helper_died();
        }
    }
}

/// What the user reads instead of `error`.
fn plain_words(fault: Fault, error: &InflectError, kept: bool, history: bool) -> InflectError {
    let words = match (fault, error) {
        (Fault::Load, InflectError::NoModel) => return error.clone(),
        (Fault::Capture, InflectError::Audio(shown)) if kept => {
            return InflectError::Audio(format!("{shown} {}", copy::MIC_WORDS_KEPT));
        }
        (Fault::Capture, _) => return error.clone(),
        (Fault::Load, _) if kept => copy::SPEECH_MODEL_NOT_LOADED_KEPT,
        (Fault::Load, _) => copy::SPEECH_MODEL_NOT_LOADED,
        (Fault::Recognizer, _) if kept => copy::DICTATION_KEPT,
        (Fault::Recognizer, _) if history => copy::DICTATION_LOST,
        (Fault::Recognizer, _) => copy::DICTATION_LOST_HISTORY_OFF,
    };
    InflectError::Stt(words.to_owned())
}
