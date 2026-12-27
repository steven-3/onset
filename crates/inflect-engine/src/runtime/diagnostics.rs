use super::{EngineActor, EngineMsg, epoch_ms};
use crate::log::{
    ArmStateLogPayload, FailedDictationLogPayload, HotkeyLogAction, LogEvent, MadeLogPayload,
    ModelLoadFailedLogPayload, ModelLoadKind, ModelLoadedLogPayload, ModelUnloadedLogPayload,
    ReasonLogPayload, TapCreatedLogPayload, UpdateLogPayload, UpdateStep,
};
use inflect_core::{
    Activation, CancelReason, DiagnosticsSnapshot, DictationOutcome, FailureReason, HotkeyArmState,
    HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyState, HotkeyTapCheck, HotkeyTapHooks,
    HotkeyTapKind, InflectError, LastDelivery, LastDictation, PermissionKind, PermissionState,
    PermissionStates, ReadinessSnapshot, RecordingTrigger, Result, SessionEvent, SessionId,
    SessionPhase, SessionState, checked_latency_ms,
};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// A dictation this short when a double tap ends is the first of the two taps.
const DOUBLE_TAP_MS: u64 = 1_000;

pub(super) struct FailedStageContext {
    pub stage: &'static str,
    pub audio_ms: u32,
    pub stt_ms: Option<u32>,
    pub polish_ms: Option<u32>,
    pub deliver_ms: Option<u32>,
    pub char_count: u32,
}

impl EngineActor {
    pub(super) fn failure_reason_from_error(&self, err: &InflectError) -> FailureReason {
        FailureReason::from_error_with_homes(
            err,
            &[self.home_root.as_path(), self.local_root.as_path()],
        )
    }

    pub(super) fn log_observer_error(&self, err: &InflectError) {
        self.log
            .emit(LogEvent::ObserverError(Box::new(ReasonLogPayload {
                at_ms: epoch_ms(),
                reason: self.failure_reason_from_error(err),
            })));
    }

    /// Each question can take macOS 10 ms, so one read asks every one of them once.
    fn read_readiness(&self) -> (PermissionStates, ReadinessSnapshot) {
        let states = PermissionStates {
            microphone: self.permissions.check(PermissionKind::Microphone),
            accessibility: self.permissions.check(PermissionKind::Accessibility),
            input_monitoring: self.permissions.check(PermissionKind::InputMonitoring),
        };
        let readiness = ReadinessSnapshot {
            microphone: states.microphone,
            accessibility_trusted: states.accessibility == PermissionState::Granted,
            listen_event_access: states.input_monitoring == PermissionState::Granted,
            post_event_access: self.permissions.can_post_events(),
            secure_keyboard_input: self.permissions.is_secure_keyboard_input_enabled(),
        };
        (states, readiness)
    }

    pub(super) fn emit_launch_readiness(&mut self) {
        let (_, readiness) = self.read_readiness();
        self.last_readiness = Some(readiness);
        self.log.emit(LogEvent::Readiness {
            at_ms: epoch_ms(),
            trigger: "launch",
            readiness,
        });
    }

    pub(super) fn maybe_log_readiness_change(&mut self) -> (PermissionStates, ReadinessSnapshot) {
        let (states, readiness) = self.read_readiness();
        if self.last_readiness != Some(readiness) {
            self.last_readiness = Some(readiness);
            self.log.emit(LogEvent::Readiness {
                at_ms: epoch_ms(),
                trigger: "changed",
                readiness,
            });
        }
        (states, readiness)
    }

    pub(crate) fn compute_diagnostics(&mut self) -> DiagnosticsSnapshot {
        let (_, readiness) = self.maybe_log_readiness_change();
        let stats = self.hotkey.tap_stats();
        let hotkey = if self.hotkey_started {
            let tap_kind = stats.tap_kind.unwrap_or(match self.hotkey_state {
                HotkeyState::Active { tap_kind } => tap_kind,
                _ => HotkeyTapKind::ListenOnly,
            });
            HotkeyState::Active { tap_kind }
        } else {
            self.hotkey_state.clone()
        };
        let speech_model = self
            .settings
            .speech_model
            .clone()
            .or_else(|| self.loaded_model.clone())
            .or_else(|| {
                self.resolve_speech_model()
                    .ok()
                    .flatten()
                    .map(|m| m.spec.id)
            });

        DiagnosticsSnapshot::from_readiness(
            self.process,
            readiness,
            hotkey,
            stats.received_event,
            stats.reenable_count,
            speech_model,
            self.loaded_model.is_some(),
            self.last_dictation.clone(),
        )
    }

    pub(super) fn install_hotkey_hooks(&mut self) {
        self.hotkey_first_event_logged
            .store(false, Ordering::Release);
        let first_log = self.log.clone();
        let first_seen = Arc::clone(&self.hotkey_first_event_logged);
        let reenable_log = self.log.clone();
        self.hotkey.set_tap_hooks(HotkeyTapHooks {
            on_first_event: Some(Arc::new(move |tap_kind, timestamp_unit| {
                if !first_seen.swap(true, Ordering::AcqRel) {
                    first_log.emit(LogEvent::HotkeyFirstEvent {
                        at_ms: epoch_ms(),
                        tap_kind,
                        timestamp_unit,
                    });
                }
            })),
            on_reenable: Some(Arc::new(move |tap_reenable_count| {
                reenable_log.emit(LogEvent::HotkeyReenabled {
                    at_ms: epoch_ms(),
                    tap_reenable_count,
                });
            })),
        });
    }

    fn record_hotkey_tap_failure(&mut self, err: &InflectError) {
        let reason = self.failure_reason_from_error(err);
        let changed =
            !matches!(&self.hotkey_state, HotkeyState::Failed { reason: prev } if prev == &reason);
        self.hotkey_started = false;
        self.hotkey_generation = self.hotkey_generation.wrapping_add(1);
        self.hotkey_state = HotkeyState::Failed {
            reason: reason.clone(),
        };
        if changed {
            self.log_hotkey_tap_failed(reason);
        }
        if matches!(
            self.session,
            SessionState::Recording {
                trigger: RecordingTrigger::Hold,
                ..
            }
        ) {
            self.apply_session_event(SessionEvent::HotkeyUp { at_ms: epoch_ms() });
        }
    }

    pub(super) fn start_hotkey(&mut self) -> Result<()> {
        self.maybe_log_readiness_change();
        if self.hotkey_started {
            return Ok(());
        }
        self.install_hotkey_hooks();
        // Hold to talk works without it.
        if let Err(err) = self
            .hotkey
            .set_paste_last(self.settings.paste_last_shortcut())
        {
            self.log_observer_error(&err);
        }
        if let Err(err) = self.hotkey.set_talk(self.settings.talk_shortcut()) {
            self.log_observer_error(&err);
        }
        let generation = self.hotkey_generation.wrapping_add(1);
        self.hotkey_generation = generation;
        let tx = self.self_tx.clone();
        match self.hotkey.start(
            &self.settings.hotkey,
            Box::new(move |event| {
                let _ = tx.send(EngineMsg::Hotkey { generation, event });
            }),
        ) {
            Ok(()) => {
                self.hotkey_started = true;
                let tap_kind = self
                    .hotkey
                    .tap_stats()
                    .tap_kind
                    .unwrap_or(HotkeyTapKind::ListenOnly);
                self.hotkey_state = HotkeyState::Active { tap_kind };
                self.log_hotkey_tap_created(tap_kind, &self.settings.hotkey);
                Ok(())
            }
            Err(err) => {
                self.record_hotkey_tap_failure(&err);
                Err(err)
            }
        }
    }

    pub(super) fn stop_hotkey_and_cancel(&mut self) -> Result<()> {
        self.learning.stop();
        self.talk_pressed = None;
        if self.cancel_active_session_internal() {
            self.apply_session_event(self.cancel_event());
        }
        if self.hotkey_started {
            self.hotkey.stop()?;
            self.hotkey_started = false;
            self.hotkey_generation = self.hotkey_generation.wrapping_add(1);
            self.hotkey_state = HotkeyState::NotStarted;
            self.log
                .emit(LogEvent::HotkeyTapStopped { at_ms: epoch_ms() });
        }
        Ok(())
    }

    pub(super) fn stop_if_nothing_waits(&mut self) -> Result<bool> {
        if self.session != SessionState::Idle
            || self.active_capture.is_some()
            || !self.cancelled_in_flight.is_empty()
            || self.kept.has_unsaved()
            || self.history.has_unsaved()
        {
            return Ok(false);
        }
        self.stop_hotkey_and_cancel()?;
        Ok(true)
    }

    pub(super) fn ensure_hotkey_active(&mut self) -> Result<()> {
        self.maybe_log_readiness_change();
        if !self.hotkey_started {
            return Ok(());
        }
        match self.hotkey.ensure_active() {
            Ok(HotkeyTapCheck::AlreadyEnabled) | Ok(HotkeyTapCheck::Reenabled { .. }) => Ok(()),
            Ok(HotkeyTapCheck::Recreated { tap_kind }) => {
                self.hotkey_first_event_logged
                    .store(false, Ordering::Release);
                self.hotkey_state = HotkeyState::Active { tap_kind };
                self.log_hotkey_tap_created(tap_kind, &self.settings.hotkey);
                Ok(())
            }
            Ok(HotkeyTapCheck::NotRunning) => {
                self.hotkey_started = false;
                self.start_hotkey()
            }
            Err(err) => {
                self.record_hotkey_tap_failure(&err);
                Err(err)
            }
        }
    }

    pub(super) fn handle_hotkey_event(&mut self, generation: u64, event: HotkeyEvent) {
        if !self.hotkey_started || generation != self.hotkey_generation {
            return;
        }
        // Another key, a release or hold to talk came before it was held for long enough.
        if self.talk_pressed.take().is_some()
            && matches!(event.kind, HotkeyEventKind::Up | HotkeyEventKind::Cancel)
        {
            return;
        }
        match event.kind {
            HotkeyEventKind::Down => {
                self.log.emit(LogEvent::HotkeyAction {
                    at_ms: epoch_ms(),
                    action: HotkeyLogAction::Down,
                });
                if self.session == SessionState::Idle {
                    match self.preflight_for_dictation() {
                        Ok(model_id) => {
                            let session = self.allocate_session_id();
                            self.begin_session_meta(session, model_id);
                            self.apply_session_event(SessionEvent::HotkeyDown {
                                session,
                                at_ms: event.at_ms,
                                activation: self.settings.activation,
                            });
                        }
                        Err(err) => {
                            self.emit_observer(super::ObserverEvent::Error(err));
                            self.emit_status_if_changed();
                        }
                    }
                } else {
                    let session = self.allocate_session_id();
                    self.apply_session_event(SessionEvent::HotkeyDown {
                        session,
                        at_ms: event.at_ms,
                        activation: self.settings.activation,
                    });
                }
            }
            HotkeyEventKind::DoubleTap => {
                self.log.emit(LogEvent::HotkeyAction {
                    at_ms: epoch_ms(),
                    action: HotkeyLogAction::DoubleTap,
                });
                self.give_up_first_tap(event.at_ms);
                if self.session == SessionState::Idle {
                    match self.preflight_for_dictation() {
                        Ok(model_id) => {
                            let session = self.allocate_session_id();
                            self.begin_session_meta(session, model_id);
                            self.apply_session_event(SessionEvent::HotkeyDoubleTap {
                                session,
                                at_ms: event.at_ms,
                                activation: self.settings.activation,
                            });
                        }
                        Err(err) => {
                            self.emit_observer(super::ObserverEvent::Error(err));
                            self.emit_status_if_changed();
                        }
                    }
                } else {
                    let session = self.allocate_session_id();
                    self.apply_session_event(SessionEvent::HotkeyDoubleTap {
                        session,
                        at_ms: event.at_ms,
                        activation: self.settings.activation,
                    });
                }
            }
            HotkeyEventKind::Up => {
                self.log.emit(LogEvent::HotkeyAction {
                    at_ms: epoch_ms(),
                    action: HotkeyLogAction::Up,
                });
                self.apply_session_event(SessionEvent::HotkeyUp { at_ms: event.at_ms });
            }
            HotkeyEventKind::PasteLast => {
                self.log.emit(LogEvent::HotkeyAction {
                    at_ms: epoch_ms(),
                    action: HotkeyLogAction::PasteLast,
                });
                self.paste_last_pressed();
            }
            HotkeyEventKind::TalkDown => {
                self.log.emit(LogEvent::HotkeyAction {
                    at_ms: epoch_ms(),
                    action: HotkeyLogAction::Talk,
                });
                self.talk_pressed(event.at_ms);
            }
            HotkeyEventKind::Cancel => {
                if self.session == SessionState::Idle {
                    self.escape_in_idle();
                } else if self.cancel_active_session_internal() {
                    self.log.emit(LogEvent::HotkeyAction {
                        at_ms: epoch_ms(),
                        action: HotkeyLogAction::Cancel,
                    });
                    self.end_cancelled_dictation();
                }
            }
        }
    }

    /// The first tap of a double tap is a short dictation of its own, over in no time. While the
    /// speech model loads it would hold the key, so the hands-free dictation takes its place.
    fn give_up_first_tap(&mut self, at_ms: u64) {
        if let SessionState::Transcribing { started_at_ms, .. } = self.session
            && self.pending_transcribe.is_some()
            && self.settings.activation == Activation::HoldAndDoubleTap
            && at_ms.saturating_sub(started_at_ms) < DOUBLE_TAP_MS
            && self.cancel_active_session_internal()
        {
            self.end_cancelled_dictation();
        }
    }

    pub(super) fn log_hotkey_tap_created(&self, tap_kind: HotkeyTapKind, binding: &HotkeyBinding) {
        self.log
            .emit(LogEvent::HotkeyTapCreated(Box::new(TapCreatedLogPayload {
                at_ms: epoch_ms(),
                tap_kind,
                binding: binding.to_string(),
            })));
    }

    pub(super) fn log_hotkey_tap_failed(&self, reason: FailureReason) {
        self.log
            .emit(LogEvent::HotkeyTapFailed(Box::new(ReasonLogPayload {
                at_ms: epoch_ms(),
                reason,
            })));
    }

    pub(super) fn log_hotkey_arm_state(
        &self,
        state: HotkeyArmState,
        reason: Option<FailureReason>,
    ) {
        self.log.emit(LogEvent::HotkeyArmTransition(Box::new(
            ArmStateLogPayload {
                at_ms: epoch_ms(),
                state,
                reason,
            },
        )));
    }

    pub(super) fn log_update(
        &self,
        step: UpdateStep,
        version: Option<String>,
        reason: Option<FailureReason>,
    ) {
        self.log.emit(LogEvent::Update(Box::new(UpdateLogPayload {
            at_ms: epoch_ms(),
            step,
            version,
            reason,
        })));
    }

    pub(super) fn log_model_loaded(
        &self,
        kind: ModelLoadKind,
        model_id: Option<String>,
        load_ms: Option<u32>,
    ) {
        self.log
            .emit(LogEvent::ModelLoaded(Box::new(ModelLoadedLogPayload {
                at_ms: epoch_ms(),
                kind,
                model_id,
                load_ms,
            })));
    }

    pub(super) fn log_model_load_failed(
        &self,
        kind: ModelLoadKind,
        model_id: Option<String>,
        reason: FailureReason,
    ) {
        self.log.emit(LogEvent::ModelLoadFailed(Box::new(
            ModelLoadFailedLogPayload {
                at_ms: epoch_ms(),
                kind,
                model_id,
                reason,
            },
        )));
    }

    pub(super) fn log_speech_load_error(
        &self,
        model_id: &inflect_core::ModelId,
        err: &InflectError,
    ) {
        let reason = self.failure_reason_from_error(err);
        self.log_model_load_failed(ModelLoadKind::Speech, Some(model_id.to_string()), reason);
    }

    pub(super) fn log_model_unloaded(
        &self,
        kind: ModelLoadKind,
        model_id: Option<String>,
        reason: &'static str,
    ) {
        self.log
            .emit(LogEvent::ModelUnloaded(Box::new(ModelUnloadedLogPayload {
                at_ms: epoch_ms(),
                kind,
                model_id,
                reason,
            })));
    }

    pub(super) fn log_session_event_before(
        &mut self,
        event: &SessionEvent,
    ) -> Option<FailedStageContext> {
        match (&self.session, event) {
            (
                SessionState::Recording {
                    session,
                    started_at_ms,
                    first_sample_at_ms: None,
                    ..
                },
                SessionEvent::FirstAudioSample {
                    session: ev_session,
                    at_ms,
                },
            ) if ev_session == session => {
                let delta = checked_latency_ms(*at_ms, *started_at_ms);
                self.log.emit(LogEvent::DictationFirstAudio {
                    at_ms: *at_ms,
                    session: session.0,
                    key_down_to_first_sample_ms: delta,
                });
                None
            }
            (
                SessionState::Transcribing { session, .. },
                SessionEvent::TranscriptReady {
                    session: ev_session,
                    transcript,
                },
            ) if ev_session == session => {
                let char_count = transcript.text.chars().count().min(u32::MAX as usize) as u32;
                self.log.emit(LogEvent::DictationTranscribed {
                    at_ms: epoch_ms(),
                    session: session.0,
                    audio_ms: transcript.audio_ms,
                    stt_ms: transcript.infer_ms,
                    char_count,
                });
                let mut made = self.made(*session);
                made.language.clone_from(&transcript.language);
                self.log
                    .emit(LogEvent::DictationMade(Box::new(MadeLogPayload {
                        at_ms: epoch_ms(),
                        session: session.0,
                        model: self
                            .active_meta
                            .as_ref()
                            .map(|m| m.model.to_string())
                            .unwrap_or_default(),
                        made,
                    })));
                None
            }
            (
                SessionState::Polishing { session, .. },
                SessionEvent::Polished {
                    session: ev_session,
                    text,
                    polish_ms,
                },
            ) if ev_session == session => {
                let char_count = text.chars().count().min(u32::MAX as usize) as u32;
                self.log.emit(LogEvent::DictationPolished {
                    at_ms: epoch_ms(),
                    session: session.0,
                    polish_ms: *polish_ms,
                    char_count,
                });
                None
            }
            (
                state,
                SessionEvent::Failed { session, .. } | SessionEvent::NotDelivered { session, .. },
            ) if state.session_id() == Some(*session) => {
                Some(extract_failed_stage(state, self.active_meta.as_ref()))
            }
            _ => None,
        }
    }

    pub(super) fn log_session_transition_after(
        &self,
        prev_phase: SessionPhase,
        next: &SessionState,
    ) {
        match (prev_phase, next) {
            (
                SessionPhase::Idle,
                SessionState::Recording {
                    session,
                    trigger,
                    started_at_ms,
                    ..
                },
            ) => {
                self.log.emit(LogEvent::DictationStarted {
                    at_ms: *started_at_ms,
                    session: session.0,
                    trigger: *trigger,
                });
            }
            (
                SessionPhase::Recording { .. },
                SessionState::Transcribing {
                    session,
                    released_at_ms,
                    ..
                },
            ) => {
                self.log.emit(LogEvent::DictationReleased {
                    at_ms: *released_at_ms,
                    session: session.0,
                });
            }
            _ => {}
        }
    }

    pub(super) fn record_dictation_cancelled(&mut self, session: SessionId, reason: CancelReason) {
        if self.is_talk() {
            return;
        }
        let outcome = match reason {
            CancelReason::UserCancelled => DictationOutcome::Cancelled,
            CancelReason::NoAudio | CancelReason::EmptyTranscript => DictationOutcome::Empty,
        };
        let at_ms = epoch_ms();
        self.last_dictation = Some(LastDictation {
            at_ms,
            outcome,
            audio_ms: 0,
            stt_ms: None,
            polish_ms: None,
            deliver_ms: None,
            release_to_insert_ms: None,
            char_count: 0,
            delivery: LastDelivery::None,
            error_reason: None,
        });
        self.log.emit(LogEvent::DictationCancelled {
            at_ms,
            session: session.0,
            outcome,
            reason,
        });
    }

    pub(super) fn record_dictation_failed(
        &mut self,
        session: SessionId,
        error: &InflectError,
        stage_ctx: Option<FailedStageContext>,
    ) {
        let at_ms = epoch_ms();
        let reason = self.failure_reason_from_error(error);
        let delivery = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .and_then(|m| m.last_delivery.clone())
            .unwrap_or_else(|| {
                if stage_ctx.as_ref().is_some_and(|c| c.stage == "delivering") {
                    LastDelivery::Failed {
                        reason: reason.clone(),
                    }
                } else {
                    LastDelivery::None
                }
            });
        let (stage, audio_ms, stt_ms, polish_ms, deliver_ms, char_count) = match stage_ctx {
            Some(ctx) => (
                ctx.stage,
                ctx.audio_ms,
                ctx.stt_ms,
                ctx.polish_ms,
                ctx.deliver_ms,
                ctx.char_count,
            ),
            None => ("unknown", 0, None, None, None, 0),
        };
        self.last_dictation = Some(LastDictation {
            at_ms,
            outcome: DictationOutcome::Failed,
            audio_ms,
            stt_ms,
            polish_ms,
            deliver_ms,
            release_to_insert_ms: None,
            char_count,
            delivery: delivery.clone(),
            error_reason: Some(reason.clone()),
        });
        self.log.emit(LogEvent::DictationFailed(Box::new(
            FailedDictationLogPayload {
                at_ms,
                session: session.0,
                stage,
                audio_ms,
                delivery,
                reason,
            },
        )));
    }
}

fn extract_failed_stage(
    state: &SessionState,
    meta: Option<&super::ActiveSessionMeta>,
) -> FailedStageContext {
    let deliver_ms = meta.and_then(|m| m.last_deliver_ms);
    match state {
        SessionState::Idle => FailedStageContext {
            stage: "idle",
            audio_ms: 0,
            stt_ms: None,
            polish_ms: None,
            deliver_ms: None,
            char_count: 0,
        },
        SessionState::Recording { .. } => FailedStageContext {
            stage: "recording",
            audio_ms: 0,
            stt_ms: None,
            polish_ms: None,
            deliver_ms: None,
            char_count: 0,
        },
        SessionState::Transcribing { .. } => FailedStageContext {
            stage: "transcribing",
            audio_ms: 0,
            stt_ms: None,
            polish_ms: None,
            deliver_ms: None,
            char_count: 0,
        },
        SessionState::Polishing { transcript, .. } => FailedStageContext {
            stage: "polishing",
            audio_ms: transcript.audio_ms,
            stt_ms: Some(transcript.infer_ms),
            polish_ms: None,
            deliver_ms: None,
            char_count: transcript.text.chars().count().min(u32::MAX as usize) as u32,
        },
        SessionState::Delivering {
            final_text,
            audio_ms,
            stt_ms,
            polish_ms,
            ..
        } => FailedStageContext {
            stage: "delivering",
            audio_ms: *audio_ms,
            stt_ms: Some(*stt_ms),
            polish_ms: Some(*polish_ms),
            deliver_ms,
            char_count: final_text.chars().count().min(u32::MAX as usize) as u32,
        },
    }
}
