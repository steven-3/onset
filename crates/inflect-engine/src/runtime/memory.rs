//! How long the models stay in memory between dictations, and when they are loaded before one.
//!
//! The setting is a number of idle seconds, "keep loaded", or automatic. Automatic keeps a model
//! on a computer that has room for it, while the system does not say that memory is short.
//! Anywhere else a model leaves after `WarmPolicy::IDLE_SECS`, and at once when the system asks
//! for memory between two dictations. A model that may stay is also loaded ahead: when the
//! shortcut starts to work, and when an app comes to the front whose style needs it. Then no
//! dictation waits for it. A dictation under way always keeps what it has.

use super::{EngineActor, EngineMsg};
use crate::log::ModelLoadKind;
use inflect_core::{
    ComputerMemory, MemoryPressure, Mode, ModeKind, PolishBackend, ProviderConfig, ProviderId,
    ProviderKind, SessionState, WarmPolicy,
};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The least memory a computer needs for models to stay: 16 GB, less what some keep to
/// themselves.
const ROOMY: u64 = 15 << 30;
/// The models may take one part in so many of all memory. With the speech model that leaves
/// 16 GB room for a language model of about 2 GB.
const SHARE: u64 = 6;
/// How long after the system said that memory is short nothing is loaded ahead and automatic
/// keeps nothing. Loading at once what was just given back would fill the memory again.
const SHORT_FOR: Duration = Duration::from_secs(600);
/// How soon an unload that found the recognizer busy is tried again.
const BUSY_RETRY: Duration = Duration::from_millis(50);

pub(super) struct Memory {
    total: Option<u64>,
    pressure: MemoryPressure,
    /// When the system last said that memory is short.
    short_at: Option<Instant>,
    /// Ends the system's calls when the engine goes.
    _watch: Option<Box<dyn Send>>,
}

impl Memory {
    pub(super) fn watch(computer: &dyn ComputerMemory, tx: mpsc::Sender<EngineMsg>) -> Self {
        Self {
            total: computer.total_bytes(),
            pressure: MemoryPressure::Normal,
            short_at: None,
            _watch: computer.watch(Box::new(move |pressure| {
                let _ = tx.send(EngineMsg::MemoryPressure(pressure));
            })),
        }
    }

    fn is_short(&self) -> bool {
        self.pressure != MemoryPressure::Normal
            || self.short_at.is_some_and(|at| at.elapsed() < SHORT_FOR)
    }

    /// Whether models of `bytes` together may stay.
    fn has_room_for(&self, bytes: u64) -> bool {
        self.total
            .is_some_and(|total| total >= ROOMY && bytes <= total / SHARE)
            && !self.is_short()
    }
}

/// How long a model stays once nothing needs it. `None` is for good.
type Stay = Option<Duration>;

impl EngineActor {
    /// The speech model, and the speaker model that comes and goes with it.
    fn speech_bytes(&self) -> u64 {
        let speech = self.next_speech_model().map_or(0, |model| model.size_bytes);
        speech + self.own_voice.bytes()
    }

    /// The size of the built-in language model that is loaded or that the next rewrite would use,
    /// whichever is larger: one mode may use another model than the last.
    fn writer_bytes(&self) -> u64 {
        let loaded = self.cached_local_llm.as_ref().map(|(config, _)| config);
        // The system holds Apple's model, for every app.
        let next = if loaded.is_none() && self.apple.is_in_use() {
            None
        } else {
            let instructions = self.expected_mode().needs_instructions_followed();
            self.resolve_provider_config(&ProviderId::local(), instructions)
        };
        let size = |config: &ProviderConfig| match &config.kind {
            ProviderKind::LocalLlama { model } => {
                std::fs::metadata(model.as_str()).map_or(0, |file| file.len())
            }
            _ => 0,
        };
        let configs = loaded.into_iter().chain(next.as_ref());
        configs.map(size).max().unwrap_or(0)
    }

    fn stay(&self, kind: ModelLoadKind) -> Stay {
        let secs = match self.settings.warm.unload_after_idle_secs {
            Some(WarmPolicy::AUTOMATIC) => {
                // The speech model comes first: every dictation needs it.
                let bytes = match kind {
                    ModelLoadKind::Speech => self.speech_bytes(),
                    ModelLoadKind::Llm => self.speech_bytes() + self.writer_bytes(),
                };
                (!self.memory.has_room_for(bytes)).then_some(WarmPolicy::IDLE_SECS)
            }
            chosen => chosen,
        };
        secs.map(|secs| Duration::from_secs(u64::from(secs)))
    }

    /// How long the models that are loaded stay: the speech model's time, then the language
    /// model's. `None` for one that is not loaded, or stays.
    fn loaded_that_leave(&self) -> (Stay, Stay) {
        (
            self.loaded_model
                .is_some()
                .then(|| self.stay(ModelLoadKind::Speech))
                .flatten(),
            self.has_a_writer()
                .then(|| self.stay(ModelLoadKind::Llm))
                .flatten(),
        )
    }

    /// A language model on this computer is in use.
    pub(super) fn has_a_writer(&self) -> bool {
        self.cached_local_llm.is_some() || self.apple.is_in_use()
    }

    fn may_unload(&self) -> bool {
        self.session == SessionState::Idle
            && self.model_load_in_flight.is_none()
            && !self.kept.is_busy()
    }

    /// Counts the idle time from now.
    pub(super) fn rearm_idle_unload(&mut self) {
        self.idle_unload_at = None;
        if !self.may_unload() {
            return;
        }
        let (speech, writer) = self.loaded_that_leave();
        let Some(first) = speech.into_iter().chain(writer).min() else {
            return;
        };
        if first.is_zero() {
            self.unload_idle_models("idle");
        } else {
            self.idle_unload_at = Some(Instant::now() + first);
        }
    }

    /// The idle time is up.
    pub(super) fn idle_time_is_up(&mut self) {
        self.idle_unload_at = None;
        if self.may_unload() {
            self.unload_idle_models("idle");
        }
    }

    /// Unloads the models that do not stay.
    fn unload_idle_models(&mut self, reason: &'static str) {
        let (speech, writer) = self.loaded_that_leave();
        // Without a speech model nothing is dictated, and the microphone rests.
        if (speech.is_some() || self.loaded_model.is_none()) && !self.unload_speech(reason) {
            self.idle_unload_at = Some(Instant::now() + BUSY_RETRY);
            return;
        }
        if writer.is_some() {
            self.unload_cached_llm(reason);
        }
        self.emit_status_if_changed();
    }

    /// `false` when the recognizer is at work.
    fn unload_speech(&mut self, reason: &'static str) -> bool {
        if self.loaded_model.is_some() {
            let Ok(mut stt) = self.stt.try_lock() else {
                return false;
            };
            stt.unload();
        }
        if let Some(id) = self.loaded_model.take() {
            self.log_model_unloaded(ModelLoadKind::Speech, Some(id.to_string()), reason);
        }
        self.kept.set_model(None);
        self.loaded_capabilities = None;
        if let Some(audio) = self.audio.as_mut() {
            audio.disarm();
        }
        true
    }

    /// The system says how much memory is left. With the setting on automatic, the language
    /// model goes at once when it is short, and the speech model too when it is critical.
    pub(super) fn memory_pressure_changed(&mut self, pressure: MemoryPressure) {
        self.memory.pressure = pressure;
        if pressure == MemoryPressure::Normal {
            return;
        }
        self.memory.short_at = Some(Instant::now());
        if self.settings.warm.unload_after_idle_secs != Some(WarmPolicy::AUTOMATIC)
            || !self.may_unload()
        {
            return;
        }
        if self.has_a_writer() {
            self.unload_cached_llm("memory_short");
        }
        if pressure == MemoryPressure::Critical {
            self.unload_speech("memory_short");
        }
        self.rearm_idle_unload();
        self.emit_status_if_changed();
    }

    /// Between dictations: loads the models the next one needs, those that may stay.
    pub(super) fn load_ahead(&mut self) {
        // A computer nobody knows the memory of loads nothing before it is asked to.
        if !self.hotkey_started || self.session != SessionState::Idle || self.memory.total.is_none()
        {
            return;
        }
        if self.loaded_model.is_none()
            && self.model_load_in_flight.is_none()
            && !self.speech_model_failed()
            && self.stay(ModelLoadKind::Speech).is_none()
            && let Some(model) = self.next_speech_model()
        {
            self.start_model_load(model.spec.id, model.path);
            self.emit_status_if_changed();
        }
        let mode = self.expected_mode();
        if needs_the_built_in_model(&mode) && self.stay(ModelLoadKind::Llm).is_none() {
            self.warm_local_llm_for(mode);
        }
    }
}

/// Clean runs without it, and takes filler out with it.
fn needs_the_built_in_model(mode: &Mode) -> bool {
    match &mode.polish {
        PolishBackend::Llm(_) => true,
        PolishBackend::Rules => matches!(mode.kind, ModeKind::Clean),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;
    const MB: u64 = 1 << 20;

    fn memory(total: Option<u64>) -> Memory {
        Memory {
            total,
            pressure: MemoryPressure::Normal,
            short_at: None,
            _watch: None,
        }
    }

    #[test]
    fn models_stay_where_there_is_room_for_them() {
        let (speech, small, large) = (503 * MB, 1_066 * MB, 2_614 * MB);
        for (what, total, bytes, stays) in [
            ("nobody knows", None, speech, false),
            ("8 GB", Some(8 * GB), speech, false),
            ("16 GB, both", Some(16 * GB), speech + small, true),
            ("16 GB, a 4B model", Some(16 * GB), speech + large, false),
            ("48 GB, a 4B model", Some(48 * GB), speech + large, true),
        ] {
            assert_eq!(memory(total).has_room_for(bytes), stays, "{what}");
        }
    }

    #[test]
    fn nothing_stays_while_memory_is_short_and_for_a_while_after() {
        let mut memory = memory(Some(48 * GB));
        memory.pressure = MemoryPressure::Short;
        assert!(!memory.has_room_for(GB));
        memory.pressure = MemoryPressure::Normal;
        memory.short_at = Some(Instant::now());
        assert!(!memory.has_room_for(GB));
        memory.short_at = Instant::now().checked_sub(SHORT_FOR);
        assert!(memory.has_room_for(GB));
    }
}
