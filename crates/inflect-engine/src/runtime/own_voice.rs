//! "Write only my voice": fetches the speaker model, and gives it to the speech helper while the
//! setting is on and the model is there. Without it every voice is written down, as before.
//! `inflect_core::own_voice` has the rules.

use super::EngineActor;
use inflect_core::{ModelId, SPEAKER_MODEL, SessionState};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct OwnVoice {
    /// The speaker model, while dictations are to use it.
    model: Option<PathBuf>,
    /// The speech helper died. It comes back without the speaker model, so that the words of
    /// this dictation are safe if that was why. The next dictation has it again.
    rests: bool,
}

impl OwnVoice {
    pub(super) fn model(&self) -> Option<PathBuf> {
        self.model.clone().filter(|_| !self.rests)
    }

    pub(super) fn bytes(&self) -> u64 {
        let model = self.model.as_deref().map(Path::metadata);
        model.and_then(Result::ok).map_or(0, |file| file.len())
    }

    pub(super) fn helper_died(&mut self) {
        self.rests = true;
    }

    pub(super) fn dictation_starts(&mut self) {
        self.rests = false;
    }
}

impl EngineActor {
    /// The setting changed, or the models did.
    pub(super) fn refresh_own_voice(&mut self) {
        let wanted = self.settings.own_voice;
        self.own_voice.model = wanted
            .then(|| self.models.find_installed(&ModelId::new(SPEAKER_MODEL)))
            .and_then(|found| found.ok().flatten())
            .map(|installed| installed.path);
        // Turned off, it leaves the memory now. During a dictation, or while the recognizer is at
        // work, the next one brings the change.
        if self.session == SessionState::Idle
            && let Ok(mut stt) = self.stt.try_lock()
        {
            stt.set_own_voice(self.own_voice.model().as_deref());
        }
    }

    /// The user turned the setting on or off, or chose another speech model.
    pub(super) fn own_voice_wanted(&mut self) {
        let id = ModelId::new(SPEAKER_MODEL);
        if !self.settings.own_voice {
            if let Some(download) = self.active_downloads.get(&id) {
                download.cancel();
            }
        } else if self.own_voice.model.is_none()
            && self.next_speech_model().is_some()
            && self.compute_speech_capabilities().can_leave_out_others()
        {
            let _ = self.start_model_download(id);
        }
    }
}
