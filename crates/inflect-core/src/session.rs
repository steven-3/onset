use crate::error::{InflectError, PermissionKind};
use crate::history::{HistoryStatus, NotPastedReason, Timings, checked_latency_ms};
use crate::ids::{ModelId, SessionId};
use crate::settings::Activation;
use crate::transcript::Transcript;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RecordingTrigger {
    Hold,
    HandsFree,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum SessionState {
    #[default]
    Idle,
    Recording {
        session: SessionId,
        trigger: RecordingTrigger,
        started_at_ms: u64,
        first_sample_at_ms: Option<u64>,
    },
    Transcribing {
        session: SessionId,
        started_at_ms: u64,
        first_sample_at_ms: Option<u64>,
        released_at_ms: u64,
    },
    Polishing {
        session: SessionId,
        transcript: Transcript,
        started_at_ms: u64,
        first_sample_at_ms: Option<u64>,
        released_at_ms: u64,
    },
    Delivering {
        session: SessionId,
        raw_text: String,
        final_text: String,
        audio_ms: u32,
        stt_ms: u32,
        polish_ms: u32,
        started_at_ms: u64,
        first_sample_at_ms: Option<u64>,
        released_at_ms: u64,
    },
}

impl SessionState {
    pub fn phase(&self) -> SessionPhase {
        match self {
            Self::Idle => SessionPhase::Idle,
            Self::Recording { trigger, .. } => SessionPhase::Recording { trigger: *trigger },
            Self::Transcribing { .. } => SessionPhase::Transcribing,
            Self::Polishing { .. } => SessionPhase::Polishing,
            Self::Delivering { .. } => SessionPhase::Delivering,
        }
    }

    pub fn session_id(&self) -> Option<SessionId> {
        match self {
            Self::Idle => None,
            Self::Recording { session, .. }
            | Self::Transcribing { session, .. }
            | Self::Polishing { session, .. }
            | Self::Delivering { session, .. } => Some(*session),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SessionEvent {
    HotkeyDown {
        session: SessionId,
        at_ms: u64,
        activation: Activation,
    },
    HotkeyUp {
        at_ms: u64,
    },
    HotkeyDoubleTap {
        session: SessionId,
        at_ms: u64,
        activation: Activation,
    },
    FirstAudioSample {
        session: SessionId,
        at_ms: u64,
    },
    /// The user cancelled. `keep` is whether History is on, so that what the dictation
    /// produced goes there.
    Cancel {
        keep: bool,
    },
    TranscriptReady {
        session: SessionId,
        transcript: Transcript,
    },
    Polished {
        session: SessionId,
        text: String,
        polish_ms: u32,
    },
    /// The style a rule chose was set aside at the paste: `text`, written in the selected mode,
    /// is what goes out and what History keeps.
    Restyled {
        session: SessionId,
        text: String,
    },
    /// The words go to another app than the one they were written for, and nothing was pasted
    /// yet. They are written once more, for that app.
    WriteAgain {
        session: SessionId,
        transcript: Transcript,
    },
    Delivered {
        session: SessionId,
        at_ms: u64,
        deliver_ms: u32,
    },
    Failed {
        session: SessionId,
        error: InflectError,
    },
    /// The text was ready and delivery did not get it into the app.
    NotDelivered {
        session: SessionId,
        reason: NotPastedReason,
        error: InflectError,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CancelReason {
    UserCancelled,
    NoAudio,
    EmptyTranscript,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionPhase {
    Idle,
    Recording { trigger: RecordingTrigger },
    Transcribing,
    Polishing,
    Delivering,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionNotification {
    PhaseChanged(SessionPhase),
    Completed {
        session: SessionId,
        text: String,
        timings: Timings,
    },
    Cancelled {
        session: SessionId,
        reason: CancelReason,
    },
    Failed {
        session: SessionId,
        error: InflectError,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingHistory {
    pub session: SessionId,
    pub raw_text: String,
    pub final_text: String,
    pub audio_ms: u32,
    pub timings: Timings,
    pub status: HistoryStatus,
}

/// A cancelled dictation on its way to History, with how far it got.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CancelledDictation {
    pub session: SessionId,
    pub stage: CancelledStage,
    /// What was measured before the cancel.
    pub timings: Timings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CancelledStage {
    /// Its text is still to come from the audio that the `StopCapture` before this kept.
    Recording,
    /// Its text is still to come from the transcription already running.
    Transcribing,
    /// The transcript was ready. The rewrite, if any, was not.
    Polishing { transcript: Transcript },
    /// The text was about to be pasted.
    Delivering {
        raw_text: String,
        final_text: String,
        audio_ms: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Effect {
    StartCapture {
        session: SessionId,
    },
    StopCapture {
        session: SessionId,
        discard: bool,
    },
    WarmModel,
    Transcribe {
        session: SessionId,
    },
    Polish {
        session: SessionId,
        transcript: Transcript,
    },
    Deliver {
        session: SessionId,
        text: String,
    },
    RecordHistory(PendingHistory),
    KeepCancelled(CancelledDictation),
    Notify(SessionNotification),
}

pub type Effects = Vec<Effect>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineStatus {
    NeedsPermission(PermissionKind),
    NoModel,
    LoadingModel(ModelId),
    Ready,
    Recording { trigger: RecordingTrigger },
    Transcribing,
    Polishing,
    Delivering,
}

pub fn transition(state: &SessionState, event: SessionEvent) -> (SessionState, Effects) {
    match (state, event) {
        (
            SessionState::Idle,
            SessionEvent::HotkeyDown {
                session,
                at_ms,
                activation,
            },
        ) => {
            let trigger = match activation {
                Activation::Toggle => RecordingTrigger::HandsFree,
                Activation::Hold | Activation::HoldAndDoubleTap => RecordingTrigger::Hold,
            };
            start_recording(session, trigger, at_ms)
        }
        (
            SessionState::Idle,
            SessionEvent::HotkeyDoubleTap {
                session,
                at_ms,
                activation,
            },
        ) => {
            let trigger = match activation {
                Activation::Hold => RecordingTrigger::Hold,
                Activation::Toggle | Activation::HoldAndDoubleTap => RecordingTrigger::HandsFree,
            };
            start_recording(session, trigger, at_ms)
        }
        (
            SessionState::Recording {
                session,
                trigger,
                started_at_ms,
                first_sample_at_ms,
            },
            SessionEvent::FirstAudioSample {
                session: ev_session,
                at_ms,
            },
        ) if ev_session == *session && first_sample_at_ms.is_none() => (
            SessionState::Recording {
                session: *session,
                trigger: *trigger,
                started_at_ms: *started_at_ms,
                first_sample_at_ms: Some(at_ms),
            },
            Vec::new(),
        ),
        (
            SessionState::Recording {
                session,
                trigger: RecordingTrigger::Hold,
                started_at_ms,
                first_sample_at_ms,
            },
            SessionEvent::HotkeyUp { at_ms },
        ) => finish_recording(*session, *started_at_ms, *first_sample_at_ms, at_ms),
        (
            SessionState::Recording {
                session,
                trigger: RecordingTrigger::HandsFree,
                started_at_ms,
                first_sample_at_ms,
            },
            SessionEvent::HotkeyDown { at_ms, .. } | SessionEvent::HotkeyDoubleTap { at_ms, .. },
        ) => finish_recording(*session, *started_at_ms, *first_sample_at_ms, at_ms),
        (
            SessionState::Recording {
                session,
                trigger: RecordingTrigger::Hold,
                started_at_ms,
                first_sample_at_ms,
            },
            SessionEvent::HotkeyDoubleTap { activation, .. },
        ) if activation != Activation::Hold => (
            SessionState::Recording {
                session: *session,
                trigger: RecordingTrigger::HandsFree,
                started_at_ms: *started_at_ms,
                first_sample_at_ms: *first_sample_at_ms,
            },
            vec![Effect::Notify(SessionNotification::PhaseChanged(
                SessionPhase::Recording {
                    trigger: RecordingTrigger::HandsFree,
                },
            ))],
        ),
        (
            SessionState::Recording {
                session,
                started_at_ms,
                first_sample_at_ms,
                ..
            },
            SessionEvent::Cancel { keep },
        ) => {
            // What the microphone hands over when it stops can hold speech even before the
            // first audio arrived. The engine keeps the recording only if it does.
            let mut effects = vec![Effect::StopCapture {
                session: *session,
                discard: !keep,
            }];
            if keep {
                effects.push(Effect::KeepCancelled(CancelledDictation {
                    session: *session,
                    stage: CancelledStage::Recording,
                    timings: measured_before(*started_at_ms, *first_sample_at_ms, None, None),
                }));
            }
            effects.extend(cancelled_notifications(
                *session,
                CancelReason::UserCancelled,
            ));
            (SessionState::Idle, effects)
        }
        (
            SessionState::Recording { session, .. },
            SessionEvent::Failed {
                session: ev_session,
                error,
            },
        ) if ev_session == *session => (
            SessionState::Idle,
            vec![
                Effect::StopCapture {
                    session: *session,
                    discard: true,
                },
                Effect::Notify(SessionNotification::Failed {
                    session: *session,
                    error,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ],
        ),
        (
            SessionState::Transcribing {
                session,
                started_at_ms,
                first_sample_at_ms,
                released_at_ms,
            },
            SessionEvent::TranscriptReady {
                session: ev_session,
                transcript,
            },
        ) if ev_session == *session => {
            if transcript.text.trim().is_empty() {
                cancel_session(*session, CancelReason::EmptyTranscript)
            } else {
                (
                    SessionState::Polishing {
                        session: *session,
                        transcript: transcript.clone(),
                        started_at_ms: *started_at_ms,
                        first_sample_at_ms: *first_sample_at_ms,
                        released_at_ms: *released_at_ms,
                    },
                    vec![
                        Effect::Polish {
                            session: *session,
                            transcript,
                        },
                        Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Polishing)),
                    ],
                )
            }
        }
        (
            SessionState::Polishing {
                session,
                transcript,
                started_at_ms,
                first_sample_at_ms,
                released_at_ms,
            },
            SessionEvent::Polished {
                session: ev_session,
                text,
                polish_ms,
            },
        ) if ev_session == *session => {
            if text.trim().is_empty() {
                cancel_session(*session, CancelReason::EmptyTranscript)
            } else {
                (
                    SessionState::Delivering {
                        session: *session,
                        raw_text: transcript.text.clone(),
                        final_text: text.clone(),
                        audio_ms: transcript.audio_ms,
                        stt_ms: transcript.infer_ms,
                        polish_ms,
                        started_at_ms: *started_at_ms,
                        first_sample_at_ms: *first_sample_at_ms,
                        released_at_ms: *released_at_ms,
                    },
                    vec![
                        Effect::Deliver {
                            session: *session,
                            text,
                        },
                        Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Delivering)),
                    ],
                )
            }
        }
        (
            SessionState::Delivering {
                session,
                raw_text,
                final_text,
                audio_ms,
                stt_ms,
                polish_ms,
                started_at_ms,
                first_sample_at_ms,
                released_at_ms,
            },
            SessionEvent::Delivered {
                session: ev_session,
                at_ms,
                deliver_ms,
            },
        ) if ev_session == *session => {
            let timings = Timings {
                key_down_to_first_sample_ms: first_sample_at_ms
                    .and_then(|first| checked_latency_ms(first, *started_at_ms)),
                stt_ms: Some(*stt_ms),
                polish_ms: Some(*polish_ms),
                deliver_ms: Some(deliver_ms),
                release_to_insert_ms: checked_latency_ms(at_ms, *released_at_ms),
            };
            (
                SessionState::Idle,
                vec![
                    Effect::RecordHistory(PendingHistory {
                        session: *session,
                        raw_text: raw_text.clone(),
                        final_text: final_text.clone(),
                        audio_ms: *audio_ms,
                        timings,
                        status: HistoryStatus::Delivered,
                    }),
                    Effect::Notify(SessionNotification::Completed {
                        session: *session,
                        text: final_text.clone(),
                        timings,
                    }),
                    Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
                ],
            )
        }
        (
            SessionState::Delivering {
                session,
                raw_text,
                final_text,
                audio_ms,
                stt_ms,
                polish_ms,
                started_at_ms,
                first_sample_at_ms,
                ..
            },
            SessionEvent::NotDelivered {
                session: ev_session,
                reason,
                error,
            },
        ) if ev_session == *session => (
            SessionState::Idle,
            vec![
                Effect::Notify(SessionNotification::Failed {
                    session: *session,
                    error,
                }),
                Effect::RecordHistory(PendingHistory {
                    session: *session,
                    raw_text: raw_text.clone(),
                    final_text: final_text.clone(),
                    audio_ms: *audio_ms,
                    timings: Timings {
                        key_down_to_first_sample_ms: first_sample_at_ms
                            .and_then(|first| checked_latency_ms(first, *started_at_ms)),
                        stt_ms: Some(*stt_ms),
                        polish_ms: Some(*polish_ms),
                        deliver_ms: None,
                        release_to_insert_ms: None,
                    },
                    status: HistoryStatus::NotPasted(reason),
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ],
        ),
        (
            SessionState::Transcribing { session, .. }
            | SessionState::Polishing { session, .. }
            | SessionState::Delivering { session, .. },
            SessionEvent::Cancel { keep: false },
        ) => cancel_session(*session, CancelReason::UserCancelled),
        (
            SessionState::Transcribing {
                session,
                started_at_ms,
                first_sample_at_ms,
                ..
            },
            SessionEvent::Cancel { keep: true },
        ) => keep_cancelled(CancelledDictation {
            session: *session,
            stage: CancelledStage::Transcribing,
            timings: measured_before(*started_at_ms, *first_sample_at_ms, None, None),
        }),
        (
            SessionState::Polishing {
                session,
                transcript,
                started_at_ms,
                first_sample_at_ms,
                ..
            },
            SessionEvent::Cancel { keep: true },
        ) => keep_cancelled(CancelledDictation {
            session: *session,
            stage: CancelledStage::Polishing {
                transcript: transcript.clone(),
            },
            timings: measured_before(
                *started_at_ms,
                *first_sample_at_ms,
                Some(transcript.infer_ms),
                None,
            ),
        }),
        (
            SessionState::Delivering {
                session,
                raw_text,
                final_text,
                audio_ms,
                stt_ms,
                polish_ms,
                started_at_ms,
                first_sample_at_ms,
                ..
            },
            SessionEvent::Cancel { keep: true },
        ) => keep_cancelled(CancelledDictation {
            session: *session,
            stage: CancelledStage::Delivering {
                raw_text: raw_text.clone(),
                final_text: final_text.clone(),
                audio_ms: *audio_ms,
            },
            timings: measured_before(
                *started_at_ms,
                *first_sample_at_ms,
                Some(*stt_ms),
                Some(*polish_ms),
            ),
        }),
        (
            SessionState::Transcribing { session, .. }
            | SessionState::Polishing { session, .. }
            | SessionState::Delivering { session, .. },
            SessionEvent::Failed {
                session: ev_session,
                error,
            },
        ) if ev_session == *session => (
            SessionState::Idle,
            vec![
                Effect::Notify(SessionNotification::Failed {
                    session: *session,
                    error,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ],
        ),
        (
            SessionState::Delivering { session, .. },
            SessionEvent::Restyled {
                session: ev_session,
                text,
            },
        ) if ev_session == *session => {
            let mut next = state.clone();
            if let SessionState::Delivering { final_text, .. } = &mut next {
                *final_text = text;
            }
            (next, Vec::new())
        }
        (
            SessionState::Delivering {
                session,
                started_at_ms,
                first_sample_at_ms,
                released_at_ms,
                ..
            }
            | SessionState::Polishing {
                session,
                started_at_ms,
                first_sample_at_ms,
                released_at_ms,
                ..
            },
            SessionEvent::WriteAgain {
                session: ev_session,
                transcript,
            },
        ) if ev_session == *session => (
            SessionState::Polishing {
                session: *session,
                transcript: transcript.clone(),
                started_at_ms: *started_at_ms,
                first_sample_at_ms: *first_sample_at_ms,
                released_at_ms: *released_at_ms,
            },
            vec![
                Effect::Polish {
                    session: *session,
                    transcript,
                },
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Polishing)),
            ],
        ),
        _ => (state.clone(), Vec::new()),
    }
}

fn start_recording(
    session: SessionId,
    trigger: RecordingTrigger,
    started_at_ms: u64,
) -> (SessionState, Effects) {
    (
        SessionState::Recording {
            session,
            trigger,
            started_at_ms,
            first_sample_at_ms: None,
        },
        vec![
            Effect::WarmModel,
            Effect::StartCapture { session },
            Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Recording {
                trigger,
            })),
        ],
    )
}

fn finish_recording(
    session: SessionId,
    started_at_ms: u64,
    first_sample_at_ms: Option<u64>,
    released_at_ms: u64,
) -> (SessionState, Effects) {
    if first_sample_at_ms.is_none() {
        return (
            SessionState::Idle,
            vec![
                Effect::StopCapture {
                    session,
                    discard: true,
                },
                Effect::Notify(SessionNotification::Cancelled {
                    session,
                    reason: CancelReason::NoAudio,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ],
        );
    }

    (
        SessionState::Transcribing {
            session,
            started_at_ms,
            first_sample_at_ms,
            released_at_ms,
        },
        vec![
            Effect::StopCapture {
                session,
                discard: false,
            },
            Effect::Transcribe { session },
            Effect::Notify(SessionNotification::PhaseChanged(
                SessionPhase::Transcribing,
            )),
        ],
    )
}

fn cancel_session(session: SessionId, reason: CancelReason) -> (SessionState, Effects) {
    (
        SessionState::Idle,
        cancelled_notifications(session, reason).into(),
    )
}

fn keep_cancelled(cancelled: CancelledDictation) -> (SessionState, Effects) {
    let session = cancelled.session;
    let mut effects = vec![Effect::KeepCancelled(cancelled)];
    effects.extend(cancelled_notifications(
        session,
        CancelReason::UserCancelled,
    ));
    (SessionState::Idle, effects)
}

fn cancelled_notifications(session: SessionId, reason: CancelReason) -> [Effect; 2] {
    [
        Effect::Notify(SessionNotification::Cancelled { session, reason }),
        Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
    ]
}

fn measured_before(
    started_at_ms: u64,
    first_sample_at_ms: Option<u64>,
    stt_ms: Option<u32>,
    polish_ms: Option<u32>,
) -> Timings {
    Timings {
        key_down_to_first_sample_ms: first_sample_at_ms
            .and_then(|first| checked_latency_ms(first, started_at_ms)),
        stt_ms,
        polish_ms,
        deliver_ms: None,
        release_to_insert_ms: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::Segment;

    fn sample_transcript(text: &str, audio_ms: u32, infer_ms: u32) -> Transcript {
        Transcript {
            text: text.to_owned(),
            segments: vec![Segment {
                text: text.to_owned(),
                start_ms: 0,
                end_ms: audio_ms,
                confidence: Some(0.95),
            }],
            language: Some("en".to_owned()),
            audio_ms,
            infer_ms,
        }
    }

    fn recording_with_audio(session: SessionId, trigger: RecordingTrigger) -> SessionState {
        SessionState::Recording {
            session,
            trigger,
            started_at_ms: 100,
            first_sample_at_ms: Some(125),
        }
    }

    fn transcribing(session: SessionId) -> SessionState {
        SessionState::Transcribing {
            session,
            started_at_ms: 100,
            first_sample_at_ms: Some(125),
            released_at_ms: 1_100,
        }
    }

    fn polishing(session: SessionId) -> SessionState {
        SessionState::Polishing {
            session,
            transcript: sample_transcript("um hello world", 975, 67),
            started_at_ms: 100,
            first_sample_at_ms: Some(125),
            released_at_ms: 1_100,
        }
    }

    fn delivering(session: SessionId) -> SessionState {
        SessionState::Delivering {
            session,
            raw_text: "um hello world".to_owned(),
            final_text: "Hello world.".to_owned(),
            audio_ms: 975,
            stt_ms: 67,
            polish_ms: 4,
            started_at_ms: 100,
            first_sample_at_ms: Some(125),
            released_at_ms: 1_100,
        }
    }

    #[test]
    fn hold_happy_path_records_timings_and_history() {
        let s1 = SessionId(1);

        let (state, effects) = transition(
            &SessionState::Idle,
            SessionEvent::HotkeyDown {
                session: s1,
                at_ms: 100,
                activation: Activation::HoldAndDoubleTap,
            },
        );
        assert_eq!(
            state,
            SessionState::Recording {
                session: s1,
                trigger: RecordingTrigger::Hold,
                started_at_ms: 100,
                first_sample_at_ms: None,
            }
        );
        assert_eq!(
            effects,
            vec![
                Effect::WarmModel,
                Effect::StartCapture { session: s1 },
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Recording {
                    trigger: RecordingTrigger::Hold,
                })),
            ]
        );

        let (state, effects) = transition(
            &state,
            SessionEvent::FirstAudioSample {
                session: s1,
                at_ms: 125,
            },
        );
        assert_eq!(state, recording_with_audio(s1, RecordingTrigger::Hold));
        assert!(effects.is_empty());

        let (state, effects) = transition(&state, SessionEvent::HotkeyUp { at_ms: 1_100 });
        assert_eq!(state, transcribing(s1));
        assert_eq!(
            effects,
            vec![
                Effect::StopCapture {
                    session: s1,
                    discard: false,
                },
                Effect::Transcribe { session: s1 },
                Effect::Notify(SessionNotification::PhaseChanged(
                    SessionPhase::Transcribing
                )),
            ]
        );

        let transcript = sample_transcript("um hello world", 975, 67);
        let (state, effects) = transition(
            &state,
            SessionEvent::TranscriptReady {
                session: s1,
                transcript: transcript.clone(),
            },
        );
        assert_eq!(state, polishing(s1));
        assert_eq!(
            effects,
            vec![
                Effect::Polish {
                    session: s1,
                    transcript,
                },
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Polishing)),
            ]
        );

        let (state, effects) = transition(
            &state,
            SessionEvent::Polished {
                session: s1,
                text: "Hello world.".to_owned(),
                polish_ms: 4,
            },
        );
        assert_eq!(state, delivering(s1));
        assert_eq!(
            effects,
            vec![
                Effect::Deliver {
                    session: s1,
                    text: "Hello world.".to_owned(),
                },
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Delivering)),
            ]
        );

        let (state, effects) = transition(
            &state,
            SessionEvent::Delivered {
                session: s1,
                at_ms: 1_190,
                deliver_ms: 15,
            },
        );
        let expected_timings = Timings {
            key_down_to_first_sample_ms: Some(25),
            stt_ms: Some(67),
            polish_ms: Some(4),
            deliver_ms: Some(15),
            release_to_insert_ms: Some(90),
        };
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::RecordHistory(PendingHistory {
                    session: s1,
                    raw_text: "um hello world".to_owned(),
                    final_text: "Hello world.".to_owned(),
                    audio_ms: 975,
                    timings: expected_timings,
                    status: HistoryStatus::Delivered,
                }),
                Effect::Notify(SessionNotification::Completed {
                    session: s1,
                    text: "Hello world.".to_owned(),
                    timings: expected_timings,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );
    }

    #[test]
    fn a_restyled_text_is_the_one_delivery_records_and_reports() {
        let session = SessionId(7);
        let (state, effects) = transition(
            &delivering(session),
            SessionEvent::Restyled {
                session,
                text: "Hello, world.".to_owned(),
            },
        );
        assert!(effects.is_empty());
        let (_, effects) = transition(
            &state,
            SessionEvent::Delivered {
                session,
                at_ms: 1_300,
                deliver_ms: 5,
            },
        );
        let recorded = effects.iter().find_map(|effect| match effect {
            Effect::RecordHistory(pending) => Some(pending.final_text.as_str()),
            _ => None,
        });
        assert_eq!(recorded, Some("Hello, world."));
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::Notify(SessionNotification::Completed { text, .. }) if text == "Hello, world."
        )));
        // Only the dictation being delivered is restyled.
        let other = SessionEvent::Restyled {
            session: SessionId(8),
            text: "Other.".to_owned(),
        };
        assert_eq!(
            transition(&delivering(session), other).0,
            delivering(session)
        );
    }

    /// The words went to another app than the one they were written for: the same words are
    /// written once more, and the times of the dictation stay.
    #[test]
    fn words_for_another_app_are_written_again_before_they_go_out() {
        let session = SessionId(7);
        let transcript = Transcript {
            text: "hello world".to_owned(),
            segments: Vec::new(),
            language: None,
            audio_ms: 500,
            infer_ms: 20,
        };
        let again = |session| SessionEvent::WriteAgain {
            session,
            transcript: transcript.clone(),
        };
        let (state, effects) = transition(&delivering(session), again(session));
        assert!(
            matches!(&state, SessionState::Polishing { transcript, .. } if transcript.text == "hello world")
        );
        assert!(
            matches!(&effects[0], Effect::Polish { transcript, .. } if transcript.text == "hello world")
        );
        // While it is being written it can start over too.
        assert_eq!(transition(&state, again(session)), (state.clone(), effects));
        for other in [
            transition(&delivering(session), again(SessionId(8))),
            transition(&SessionState::Idle, again(session)),
        ] {
            assert!(other.1.is_empty());
        }
    }

    #[test]
    fn release_before_any_audio_discards_capture_without_transcribing() {
        let s1 = SessionId(1);
        let (recording, _) = transition(
            &SessionState::Idle,
            SessionEvent::HotkeyDown {
                session: s1,
                at_ms: 100,
                activation: Activation::Hold,
            },
        );

        let (next, effects) = transition(&recording, SessionEvent::HotkeyUp { at_ms: 130 });
        assert_eq!(next, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::StopCapture {
                    session: s1,
                    discard: true,
                },
                Effect::Notify(SessionNotification::Cancelled {
                    session: s1,
                    reason: CancelReason::NoAudio,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );
    }

    #[test]
    fn cancel_mid_transcribe_returns_to_idle_and_ignores_stale_transcript() {
        let s1 = SessionId(1);
        let s2 = SessionId(2);

        let (state, effects) = transition(&transcribing(s1), SessionEvent::Cancel { keep: false });
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::Notify(SessionNotification::Cancelled {
                    session: s1,
                    reason: CancelReason::UserCancelled,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );

        let late_transcript = SessionEvent::TranscriptReady {
            session: s1,
            transcript: sample_transcript("late result", 500, 40),
        };
        let (after_idle, idle_effects) = transition(&state, late_transcript.clone());
        assert_eq!(after_idle, SessionState::Idle);
        assert!(idle_effects.is_empty());

        let (recording_s2, _) = transition(
            &SessionState::Idle,
            SessionEvent::HotkeyDown {
                session: s2,
                at_ms: 2_000,
                activation: Activation::Hold,
            },
        );
        let (after_s2, s2_effects) = transition(&recording_s2, late_transcript);
        assert_eq!(after_s2, recording_s2);
        assert!(s2_effects.is_empty());
    }

    #[test]
    fn cancel_while_recording_stops_and_discards_capture() {
        let s1 = SessionId(1);
        let (state, effects) = transition(
            &recording_with_audio(s1, RecordingTrigger::Hold),
            SessionEvent::Cancel { keep: false },
        );
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::StopCapture {
                    session: s1,
                    discard: true,
                },
                Effect::Notify(SessionNotification::Cancelled {
                    session: s1,
                    reason: CancelReason::UserCancelled,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );
    }

    #[test]
    fn cancel_with_history_on_keeps_how_far_the_dictation_got() {
        let s1 = SessionId(1);
        let keep = SessionEvent::Cancel { keep: true };
        let notifications = [
            Effect::Notify(SessionNotification::Cancelled {
                session: s1,
                reason: CancelReason::UserCancelled,
            }),
            Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
        ];
        let before = |stt_ms, polish_ms| Timings {
            key_down_to_first_sample_ms: Some(25),
            stt_ms,
            polish_ms,
            deliver_ms: None,
            release_to_insert_ms: None,
        };

        // Recording: the capture is kept for transcription, not discarded.
        let (state, effects) = transition(
            &recording_with_audio(s1, RecordingTrigger::Hold),
            keep.clone(),
        );
        assert_eq!(state, SessionState::Idle);
        let mut expected = vec![
            Effect::StopCapture {
                session: s1,
                discard: false,
            },
            Effect::KeepCancelled(CancelledDictation {
                session: s1,
                stage: CancelledStage::Recording,
                timings: before(None, None),
            }),
        ];
        expected.extend(notifications.clone());
        assert_eq!(effects, expected);

        // Recording before the first audio arrived: what the microphone hands over when it
        // stops may still hold speech, so the capture is kept and the engine looks.
        let (_, effects) = transition(
            &SessionState::Recording {
                session: s1,
                trigger: RecordingTrigger::Hold,
                started_at_ms: 100,
                first_sample_at_ms: None,
            },
            keep.clone(),
        );
        let mut expected = vec![
            Effect::StopCapture {
                session: s1,
                discard: false,
            },
            Effect::KeepCancelled(CancelledDictation {
                session: s1,
                stage: CancelledStage::Recording,
                timings: Timings::default(),
            }),
        ];
        expected.extend(notifications.clone());
        assert_eq!(effects, expected);

        let stages = [
            (
                transcribing(s1),
                CancelledStage::Transcribing,
                before(None, None),
            ),
            (
                polishing(s1),
                CancelledStage::Polishing {
                    transcript: sample_transcript("um hello world", 975, 67),
                },
                before(Some(67), None),
            ),
            (
                delivering(s1),
                CancelledStage::Delivering {
                    raw_text: "um hello world".to_owned(),
                    final_text: "Hello world.".to_owned(),
                    audio_ms: 975,
                },
                before(Some(67), Some(4)),
            ),
        ];
        for (state, stage, timings) in stages {
            let (next, effects) = transition(&state, keep.clone());
            assert_eq!(next, SessionState::Idle);
            let mut expected = vec![Effect::KeepCancelled(CancelledDictation {
                session: s1,
                stage,
                timings,
            })];
            expected.extend(notifications.clone());
            assert_eq!(effects, expected);
        }

        let (state, effects) = transition(&SessionState::Idle, keep);
        assert_eq!(state, SessionState::Idle);
        assert!(effects.is_empty());
    }

    #[test]
    fn cancel_in_polish_deliver_and_idle_handles_late_events() {
        let s1 = SessionId(1);

        let (state, effects) = transition(&polishing(s1), SessionEvent::Cancel { keep: false });
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::Notify(SessionNotification::Cancelled {
                    session: s1,
                    reason: CancelReason::UserCancelled,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );
        let (_, late_polish) = transition(
            &state,
            SessionEvent::Polished {
                session: s1,
                text: "late".to_owned(),
                polish_ms: 3,
            },
        );
        assert!(late_polish.is_empty());

        let (state, effects) = transition(&delivering(s1), SessionEvent::Cancel { keep: false });
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::Notify(SessionNotification::Cancelled {
                    session: s1,
                    reason: CancelReason::UserCancelled,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );
        let (_, late_deliver) = transition(
            &state,
            SessionEvent::Delivered {
                session: s1,
                at_ms: 2_000,
                deliver_ms: 10,
            },
        );
        assert!(late_deliver.is_empty());

        let (idle_state, idle_effects) =
            transition(&SessionState::Idle, SessionEvent::Cancel { keep: false });
        assert_eq!(idle_state, SessionState::Idle);
        assert!(idle_effects.is_empty());
    }

    #[test]
    fn second_key_down_while_delivering_transcribing_or_polishing_is_ignored() {
        let s1 = SessionId(1);
        let s2 = SessionId(2);
        let down = SessionEvent::HotkeyDown {
            session: s2,
            at_ms: 2_000,
            activation: Activation::HoldAndDoubleTap,
        };
        let double_tap = SessionEvent::HotkeyDoubleTap {
            session: s2,
            at_ms: 2_050,
            activation: Activation::HoldAndDoubleTap,
        };

        for busy in [delivering(s1), transcribing(s1), polishing(s1)] {
            let (next, effects) = transition(&busy, down.clone());
            assert_eq!(next, busy);
            assert!(effects.is_empty());

            let (next, effects) = transition(&busy, double_tap.clone());
            assert_eq!(next, busy);
            assert!(effects.is_empty());
        }
    }

    #[test]
    fn double_tap_then_hold_stops_hands_free_and_ignores_trailing_key_up() {
        let s1 = SessionId(1);
        let s2 = SessionId(2);

        let (state, effects) = transition(
            &SessionState::Idle,
            SessionEvent::HotkeyDoubleTap {
                session: s1,
                at_ms: 100,
                activation: Activation::HoldAndDoubleTap,
            },
        );
        assert_eq!(
            state,
            SessionState::Recording {
                session: s1,
                trigger: RecordingTrigger::HandsFree,
                started_at_ms: 100,
                first_sample_at_ms: None,
            }
        );
        assert_eq!(
            effects,
            vec![
                Effect::WarmModel,
                Effect::StartCapture { session: s1 },
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Recording {
                    trigger: RecordingTrigger::HandsFree,
                })),
            ]
        );

        let (state, effects) = transition(&state, SessionEvent::HotkeyUp { at_ms: 140 });
        assert_eq!(
            state.phase(),
            SessionPhase::Recording {
                trigger: RecordingTrigger::HandsFree
            }
        );
        assert!(effects.is_empty());

        let (state, _) = transition(
            &state,
            SessionEvent::FirstAudioSample {
                session: s1,
                at_ms: 180,
            },
        );

        let (state, effects) = transition(
            &state,
            SessionEvent::HotkeyDown {
                session: s2,
                at_ms: 1_500,
                activation: Activation::HoldAndDoubleTap,
            },
        );
        assert_eq!(
            state,
            SessionState::Transcribing {
                session: s1,
                started_at_ms: 100,
                first_sample_at_ms: Some(180),
                released_at_ms: 1_500,
            }
        );
        assert_eq!(
            effects,
            vec![
                Effect::StopCapture {
                    session: s1,
                    discard: false,
                },
                Effect::Transcribe { session: s1 },
                Effect::Notify(SessionNotification::PhaseChanged(
                    SessionPhase::Transcribing
                )),
            ]
        );

        let (state, effects) = transition(&state, SessionEvent::HotkeyUp { at_ms: 2_100 });
        assert_eq!(state.phase(), SessionPhase::Transcribing);
        assert!(effects.is_empty());
    }

    #[test]
    fn double_tap_while_holding_upgrades_in_place_only_when_enabled() {
        let s1 = SessionId(1);
        let s2 = SessionId(2);
        let holding = recording_with_audio(s1, RecordingTrigger::Hold);

        let (upgraded, effects) = transition(
            &holding,
            SessionEvent::HotkeyDoubleTap {
                session: s2,
                at_ms: 200,
                activation: Activation::HoldAndDoubleTap,
            },
        );
        assert_eq!(
            upgraded,
            recording_with_audio(s1, RecordingTrigger::HandsFree)
        );
        assert_eq!(
            effects,
            vec![Effect::Notify(SessionNotification::PhaseChanged(
                SessionPhase::Recording {
                    trigger: RecordingTrigger::HandsFree,
                }
            ))]
        );

        let (still_hold, hold_effects) = transition(
            &holding,
            SessionEvent::HotkeyDoubleTap {
                session: s2,
                at_ms: 200,
                activation: Activation::Hold,
            },
        );
        assert_eq!(still_hold, holding);
        assert!(hold_effects.is_empty());
    }

    #[test]
    fn toggle_activation_starts_hands_free_and_discards_without_audio() {
        let s1 = SessionId(1);
        let s2 = SessionId(2);

        let (state, _) = transition(
            &SessionState::Idle,
            SessionEvent::HotkeyDown {
                session: s1,
                at_ms: 100,
                activation: Activation::Toggle,
            },
        );
        assert_eq!(
            state.phase(),
            SessionPhase::Recording {
                trigger: RecordingTrigger::HandsFree
            }
        );

        let (state, up_effects) = transition(&state, SessionEvent::HotkeyUp { at_ms: 150 });
        assert!(up_effects.is_empty());
        assert_eq!(
            state.phase(),
            SessionPhase::Recording {
                trigger: RecordingTrigger::HandsFree
            }
        );

        let (state, stop_effects) = transition(
            &state,
            SessionEvent::HotkeyDown {
                session: s2,
                at_ms: 500,
                activation: Activation::Toggle,
            },
        );
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            stop_effects,
            vec![
                Effect::StopCapture {
                    session: s1,
                    discard: true,
                },
                Effect::Notify(SessionNotification::Cancelled {
                    session: s1,
                    reason: CancelReason::NoAudio,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );
    }

    #[test]
    fn key_repeat_down_while_holding_is_ignored() {
        let s1 = SessionId(1);
        let s2 = SessionId(2);
        let holding = recording_with_audio(s1, RecordingTrigger::Hold);

        let (state, effects) = transition(
            &holding,
            SessionEvent::HotkeyDown {
                session: s2,
                at_ms: 300,
                activation: Activation::Hold,
            },
        );
        assert_eq!(state, holding);
        assert!(effects.is_empty());
    }

    #[test]
    fn text_that_was_not_delivered_is_recorded_with_the_reason() {
        let s1 = SessionId(1);
        for reason in [
            NotPastedReason::DeliveryFailed,
            NotPastedReason::SecureField,
        ] {
            let error = InflectError::Deliver("not pasted".to_owned());
            let (state, effects) = transition(
                &delivering(s1),
                SessionEvent::NotDelivered {
                    session: s1,
                    reason,
                    error: error.clone(),
                },
            );
            assert_eq!(state, SessionState::Idle);
            assert_eq!(
                effects,
                vec![
                    Effect::Notify(SessionNotification::Failed { session: s1, error }),
                    Effect::RecordHistory(PendingHistory {
                        session: s1,
                        raw_text: "um hello world".to_owned(),
                        final_text: "Hello world.".to_owned(),
                        audio_ms: 975,
                        timings: Timings {
                            key_down_to_first_sample_ms: Some(25),
                            stt_ms: Some(67),
                            polish_ms: Some(4),
                            deliver_ms: None,
                            release_to_insert_ms: None,
                        },
                        status: HistoryStatus::NotPasted(reason),
                    }),
                    Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
                ]
            );
        }

        let stale = SessionEvent::NotDelivered {
            session: SessionId(2),
            reason: NotPastedReason::DeliveryFailed,
            error: InflectError::Deliver("late".to_owned()),
        };
        let (state, effects) = transition(&delivering(s1), stale.clone());
        assert_eq!(state, delivering(s1));
        assert!(effects.is_empty());
        let (state, effects) = transition(&SessionState::Idle, stale);
        assert_eq!(state, SessionState::Idle);
        assert!(effects.is_empty());
    }

    #[test]
    fn failure_in_each_stage_resets_to_idle_and_stops_capture_if_recording() {
        let s1 = SessionId(1);
        let s2 = SessionId(2);

        let audio_err = InflectError::Audio("device lost".to_owned());
        let (state, effects) = transition(
            &recording_with_audio(s1, RecordingTrigger::Hold),
            SessionEvent::Failed {
                session: s1,
                error: audio_err.clone(),
            },
        );
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::StopCapture {
                    session: s1,
                    discard: true,
                },
                Effect::Notify(SessionNotification::Failed {
                    session: s1,
                    error: audio_err,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );

        let cases = [
            (
                transcribing(s1),
                InflectError::Stt("decode error".to_owned()),
            ),
            (
                polishing(s1),
                InflectError::Llm("deadline exceeded".to_owned()),
            ),
            (
                delivering(s1),
                InflectError::Deliver("paste rejected".to_owned()),
            ),
        ];

        for (stage, error) in cases {
            let (next, stage_effects) = transition(
                &stage,
                SessionEvent::Failed {
                    session: s1,
                    error: error.clone(),
                },
            );
            assert_eq!(next, SessionState::Idle);
            assert_eq!(
                stage_effects,
                vec![
                    Effect::Notify(SessionNotification::Failed {
                        session: s1,
                        error: error.clone(),
                    }),
                    Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
                ]
            );

            let (stale_next, stale_effects) =
                transition(&stage, SessionEvent::Failed { session: s2, error });
            assert_eq!(stale_next, stage);
            assert!(stale_effects.is_empty());
        }

        let (idle_next, idle_effects) = transition(
            &SessionState::Idle,
            SessionEvent::Failed {
                session: s1,
                error: InflectError::NoModel,
            },
        );
        assert_eq!(idle_next, SessionState::Idle);
        assert!(idle_effects.is_empty());
    }

    #[test]
    fn empty_transcript_or_empty_polished_text_cancels_without_delivering() {
        let s1 = SessionId(1);

        let (state, effects) = transition(
            &transcribing(s1),
            SessionEvent::TranscriptReady {
                session: s1,
                transcript: sample_transcript("   \n ", 400, 20),
            },
        );
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::Notify(SessionNotification::Cancelled {
                    session: s1,
                    reason: CancelReason::EmptyTranscript,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );

        let (state, effects) = transition(
            &polishing(s1),
            SessionEvent::Polished {
                session: s1,
                text: " \t ".to_owned(),
                polish_ms: 2,
            },
        );
        assert_eq!(state, SessionState::Idle);
        assert_eq!(
            effects,
            vec![
                Effect::Notify(SessionNotification::Cancelled {
                    session: s1,
                    reason: CancelReason::EmptyTranscript,
                }),
                Effect::Notify(SessionNotification::PhaseChanged(SessionPhase::Idle)),
            ]
        );
    }
}
