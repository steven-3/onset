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
    /// The start has looked for a download that Onset quit in the middle of. It looks once: with
    /// no network the next try is the user's, or the next start's.
    looked: bool,
    /// The download under way was begun by the start. When it fails, the setting shows it and no
    /// message comes up, as nobody asked for anything just now.
    begun_by_start: bool,
}

impl OwnVoice {
    pub(super) fn model(&self) -> Option<PathBuf> {
        self.model.clone().filter(|_| !self.rests)
    }

    /// The download has ended. Says whether the start had begun it.
    pub(super) fn ends_quietly(&mut self) -> bool {
        std::mem::take(&mut self.begun_by_start)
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

    /// Onset has started, and may have quit before the speaker model was there.
    pub(super) fn go_on_with_own_voice(&mut self) {
        if std::mem::replace(&mut self.own_voice.looked, true) {
            return;
        }
        let id = ModelId::new(SPEAKER_MODEL);
        let under_way = self.active_downloads.contains_key(&id);
        self.own_voice_wanted();
        self.own_voice.begun_by_start = !under_way && self.active_downloads.contains_key(&id);
    }

    /// The user turned the setting on or off, or chose another speech model.
    pub(super) fn own_voice_wanted(&mut self) {
        let id = ModelId::new(SPEAKER_MODEL);
        if !self.settings.own_voice {
            if let Some(download) = self.active_downloads.get(&id) {
                download.cancel.cancel();
            }
        } else if self.own_voice.model.is_none()
            && self.next_speech_model().is_some()
            && self.compute_speech_capabilities().can_leave_out_others()
        {
            let _ = self.start_model_download(id);
        }
    }
}
