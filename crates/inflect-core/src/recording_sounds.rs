//! When a recording's start and stop sounds play. The app says what the engine's observer
//! reported and when, and plays the cue it gets back.

use crate::session::EngineStatus;
use std::time::Duration;

/// A recording shorter than this is a tap. The first tap of a double-tap is one.
const TAP: Duration = Duration::from_millis(350);
/// A recording that starts this soon after a tap continues it.
const REJOIN: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingCue {
    /// The microphone is open and delivering.
    Start,
    /// The microphone closed, whatever happens to the words.
    Stop,
}

/// What an `EngineObserver` learns that the sounds depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingSoundEvent {
    /// `on_status_changed` with a recording status.
    Recording,
    /// `on_audio_level`. The pump sends levels only after the first sample, even on a silent input.
    AudioLevel,
    /// `on_status_changed` with any other status.
    NotRecording,
}

impl From<&EngineStatus> for RecordingSoundEvent {
    fn from(status: &EngineStatus) -> Self {
        match status {
            EngineStatus::Recording { .. } => Self::Recording,
            _ => Self::NotRecording,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    WaitingForAudio,
    Recording {
        since: Duration,
    },
}

#[derive(Debug, Clone, Default)]
pub struct RecordingSounds {
    phase: Phase,
    tap_ended: Option<Duration>,
}

impl RecordingSounds {
    /// The cue to play now, if any. `at` is the time since any fixed moment. `enabled` is
    /// `Settings::sounds` now: turning it off or on in the middle of a recording counts at once.
    pub fn receive(
        &mut self,
        event: RecordingSoundEvent,
        at: Duration,
        enabled: bool,
    ) -> Option<RecordingCue> {
        let cue = match (event, self.phase) {
            (RecordingSoundEvent::Recording, Phase::Idle) => {
                self.phase = Phase::WaitingForAudio;
                None
            }
            (RecordingSoundEvent::AudioLevel, Phase::WaitingForAudio) => {
                self.phase = Phase::Recording { since: at };
                // Double-tap to lock is a tap and then a recording. It gets one start and one
                // stop, not start, stop, start on top of each other.
                let continued = self
                    .tap_ended
                    .take()
                    .is_some_and(|ended| at.saturating_sub(ended) < REJOIN);
                (!continued).then_some(RecordingCue::Start)
            }
            (RecordingSoundEvent::NotRecording, Phase::Recording { since }) => {
                self.phase = Phase::Idle;
                let tap = at.saturating_sub(since) < TAP;
                self.tap_ended = tap.then_some(at);
                (!tap).then_some(RecordingCue::Stop)
            }
            (RecordingSoundEvent::NotRecording, Phase::WaitingForAudio) => {
                // An attempt came between, so the next recording does not continue the tap.
                self.phase = Phase::Idle;
                self.tap_ended = None;
                None
            }
            _ => None,
        };
        cue.filter(|_| enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::PermissionKind;
    use crate::session::RecordingTrigger;
    use RecordingCue::{Start, Stop};

    // Failure modes covered:
    // 1. Start plays before the first audio, or again on a hands-free upgrade or a later level.
    // 2. Stop is missing after a release or a cancel, or plays twice while the words are worked on.
    // 3. The switch is ignored, or counts only from the next recording.
    // 4. A start that failed before any audio plays something, or a late level brings a Start.
    // 5. A double-tap plays start, stop, start; or a threshold is off by one.
    // 6. An attempt without audio leaves an earlier tap pending, so the next recording is silent.

    const HOLD: EngineStatus = EngineStatus::Recording {
        trigger: RecordingTrigger::Hold,
    };
    const HANDS_FREE: EngineStatus = EngineStatus::Recording {
        trigger: RecordingTrigger::HandsFree,
    };

    struct Recorder {
        sounds: RecordingSounds,
        at: Duration,
        enabled: bool,
        cues: Vec<RecordingCue>,
    }

    impl Recorder {
        fn new() -> Self {
            Self {
                sounds: RecordingSounds::default(),
                at: Duration::from_secs(100),
                enabled: true,
                cues: Vec::new(),
            }
        }

        fn receive(&mut self, event: RecordingSoundEvent) {
            self.cues
                .extend(self.sounds.receive(event, self.at, self.enabled));
        }

        fn status(&mut self, status: EngineStatus) {
            self.receive(RecordingSoundEvent::from(&status));
        }

        fn level(&mut self) {
            self.receive(RecordingSoundEvent::AudioLevel);
        }

        fn wait(&mut self, ms: u64) {
            self.at += Duration::from_millis(ms);
        }

        /// A recording with audio that lasts `ms` and ends in `end`.
        fn record(&mut self, ms: u64, end: EngineStatus) {
            self.status(HOLD);
            self.level();
            self.wait(ms);
            self.status(end);
            self.status(EngineStatus::Ready);
        }

        fn take(&mut self) -> Vec<RecordingCue> {
            std::mem::take(&mut self.cues)
        }
    }

    #[test]
    fn a_recording_plays_start_at_its_first_audio_and_stop_when_it_ends() {
        let mut r = Recorder::new();
        r.status(HOLD);
        assert_eq!(r.take(), []);
        r.level();
        assert_eq!(r.take(), [Start]);
        r.status(HANDS_FREE);
        r.level();
        r.wait(2000);
        assert_eq!(r.take(), []);
        r.status(EngineStatus::Transcribing);
        assert_eq!(r.take(), [Stop]);
        r.status(EngineStatus::Polishing);
        r.status(EngineStatus::Delivering);
        r.status(EngineStatus::Ready);
        assert_eq!(r.take(), []);
    }

    #[test]
    fn a_cancel_plays_stop_too() {
        let mut r = Recorder::new();
        for end in [
            EngineStatus::Ready,
            EngineStatus::NoModel,
            EngineStatus::NeedsPermission(PermissionKind::Microphone),
        ] {
            r.record(2000, end.clone());
            assert_eq!(r.take(), [Start, Stop], "{end:?}");
            r.wait(100);
        }
    }

    #[test]
    fn the_switch_counts_at_once() {
        let mut r = Recorder::new();
        r.enabled = false;
        r.record(2000, EngineStatus::Transcribing);
        assert_eq!(r.take(), []);

        r.wait(2000);
        r.enabled = true;
        r.status(HOLD);
        r.level();
        r.enabled = false;
        r.wait(2000);
        r.status(EngineStatus::Transcribing);
        assert_eq!(r.take(), [Start]);

        r.wait(2000);
        r.status(HOLD);
        r.level();
        r.enabled = true;
        r.wait(2000);
        r.status(EngineStatus::Transcribing);
        assert_eq!(r.take(), [Stop]);
    }

    #[test]
    fn a_start_that_failed_before_audio_plays_nothing() {
        let mut r = Recorder::new();
        r.status(HOLD);
        r.status(EngineStatus::NeedsPermission(PermissionKind::Microphone));
        r.level();
        assert_eq!(r.take(), []);

        // The next one plays both, and a cancel ends it.
        r.status(HANDS_FREE);
        assert_eq!(r.take(), []);
        r.level();
        assert_eq!(r.take(), [Start]);
        r.wait(2000);
        r.status(EngineStatus::Ready);
        assert_eq!(r.take(), [Stop]);
    }

    #[test]
    fn a_double_tap_plays_one_start_and_one_stop() {
        let mut r = Recorder::new();
        r.record(150, EngineStatus::Transcribing);
        r.wait(150);
        r.status(HANDS_FREE);
        r.level();
        r.wait(3000);
        r.status(EngineStatus::Transcribing);
        assert_eq!(r.take(), [Start, Stop]);
    }

    #[test]
    fn a_tap_is_under_350_ms_however_it_ends_and_is_rejoined_for_under_600_ms() {
        for end in [EngineStatus::Transcribing, EngineStatus::Ready] {
            let mut r = Recorder::new();
            r.record(349, end.clone());
            assert_eq!(r.take(), [Start], "{end:?}: a tap has no stop");
            r.wait(599);
            r.record(350, end.clone());
            assert_eq!(r.take(), [Stop], "{end:?}: rejoined, and long enough");

            r.wait(2000);
            r.record(349, end.clone());
            assert_eq!(r.take(), [Start]);
            r.wait(600);
            r.record(350, end.clone());
            assert_eq!(r.take(), [Start, Stop], "{end:?}: too late to rejoin");
        }
    }

    #[test]
    fn an_attempt_without_audio_ends_a_pending_tap() {
        let mut r = Recorder::new();
        r.record(150, EngineStatus::Transcribing);
        assert_eq!(r.take(), [Start]);
        r.wait(100);
        r.status(HOLD);
        r.status(EngineStatus::Ready);
        r.wait(100);
        r.record(2000, EngineStatus::Transcribing);
        assert_eq!(r.take(), [Start, Stop]);
    }
}
