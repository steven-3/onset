//! What a dictation that fails leaves behind.
//!
//! The speech helper can time out or die, a model may not load, and a microphone can be pulled
//! out in the middle of a sentence. The recording is still there, so it goes the way of a
//! cancelled dictation's: into History, never into whatever is focused by then. The user reads
//! plain words about it, and the log has the reason.

use super::EngineActor;
use super::kept::KeptText;
use inflect_core::{
    HistoryStatus, InflectError, NotPastedReason, SessionEvent, SessionId, SessionState, Timings,
    copy,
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
}

impl SpeechLoads {
    pub(super) fn succeeded(&mut self) {
        *self = Self::default();
    }

    /// Whether the user has to be told.
    pub(super) fn failed(&mut self) -> bool {
        let for_kept = std::mem::take(&mut self.for_kept);
        self.failed_in_a_row = if for_kept {
            self.failed_in_a_row.saturating_add(1)
        } else {
            1
        };
        !for_kept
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
        let keep = self.settings.history.enabled;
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
        self.told_on_failure = Some(plain_words(fault, &error, kept, keep));
        self.apply_session_event(SessionEvent::Failed { session, error });
        self.told_on_failure = None;
    }

    /// The speech `session` recorded, if any. Ends the capture when it still runs.
    fn take_recording(&mut self, session: SessionId, keep: bool) -> Option<Vec<f32>> {
        if matches!(self.session, SessionState::Recording { .. }) {
            // No look at release will come.
            self.look_at_field(session);
            self.execute_stop_capture(session, !keep);
        }
        let waiting = self.pending_transcribe.take().map(|p| p.captured);
        let captured = waiting.or_else(|| {
            self.captured_for_transcribe
                .take()
                .map(|(_, captured)| captured)
        })?;
        captured.had_speech.then_some(captured.samples)
    }

    /// A helper that timed out or died took its model with it. Known at once, the audio that
    /// waits does not lose a try on it, and the next key press loads the model.
    fn forget_dead_recognizer(&mut self) {
        let dead =
            self.loaded_model.is_some() && self.stt.try_lock().is_ok_and(|stt| !stt.is_loaded());
        if dead {
            self.loaded_model = None;
            self.loaded_capabilities = None;
            self.kept.set_model(None);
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
