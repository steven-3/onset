use crate::level::LevelRateLimiter;
use crate::settings_menu::MenuSettings;
use crate::tray_model::{
    TrayConfirmation, TraySnapshot, TrayStatusContext, build_tray_snapshot, settings_editable,
};
use crate::{BarState, Levels, Stage};
use inflect_core::{EngineStatus, HistoryEntry, InflectError, PermissionKind, RecordingTrigger};
use std::time::Duration;

/// Wait before switching from Recording to a Working banner so sub-150 ms decode-ahead
/// dictations transition straight to Inserted/Copied without a single-frame flash.
pub const PROCESSING_DELAY: Duration = Duration::from_millis(150);

/// How long the Inserted / Copied confirmation stays visible (matches macOS RecordingPill).
pub const CONFIRMATION_DURATION: Duration = Duration::from_millis(900);

/// How long error, no-model, permission, and hint notices stay visible on the bar.
/// The Windows bar is click-through with no dismiss button, so notices hide after this delay.
/// No-model and permission states stay in the tray until resolved. The last error is kept until
/// the next recording starts or a dictation finishes. The tray shows it whenever nothing more
/// pressing (paused, shortcut unavailable, starting, a paste confirmation) has the status line.
pub const NOTICE_DURATION: Duration = Duration::from_secs(4);

/// Poll interval for updating the mm:ss recording timer while actively recording.
/// Only redraws when the whole-second count changes, and is cancelled immediately on leaving
/// recording so idle performs zero timer wakeups.
pub const RECORDING_TICK_INTERVAL: Duration = Duration::from_millis(500);

/// Bounded one-shot retry delays after a failed shortcut arm. Once these are exhausted
/// or arming succeeds, no timer remains active while idle.
pub const HOTKEY_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
];

/// Unique identifier for an armed presenter timer.
/// Monotonic IDs prevent a delayed or re-queued `WM_TIMER` callback from matching a newer
/// timer of the same kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimerId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTimer {
    ProcessingDelay,
    Dismiss,
    RecordingTick,
    HotkeyRetry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerAction {
    Set {
        id: TimerId,
        kind: AppTimer,
        delay: Duration,
        repeating: bool,
    },
    Cancel(TimerId),
}

#[derive(Debug, Clone, PartialEq)]
pub enum BarAction {
    Unchanged,
    Show(BarState),
    Hide,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresenterEffects {
    pub bar: BarAction,
    pub timers: Vec<TimerAction>,
    pub tray_changed: bool,
    pub retry_hotkey_arm: bool,
    /// History may hold a dictation the recent list does not show yet.
    pub refresh_recent: bool,
}

impl PresenterEffects {
    fn unchanged() -> Self {
        Self {
            bar: BarAction::Unchanged,
            timers: Vec::new(),
            tray_changed: false,
            retry_hotkey_arm: false,
            refresh_recent: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    EngineReady {
        paste_at_cursor: bool,
        hotkey_label: String,
    },
    StartupError(String),
    HotkeyArmSucceeded,
    HotkeyArmFailed(String),
    HotkeyArmRetryFailed(String),
    StatusChanged(EngineStatus),
    AudioLevel {
        rms: f32,
    },
    DictationFinished(Box<HistoryEntry>),
    /// History kept a dictation that was not delivered: it was cancelled or not pasted.
    DictationSaved,
    EngineError(InflectError),
    Paused,
    Resumed {
        status: EngineStatus,
        paste_at_cursor: bool,
    },
    ActionError(String),
    BarFailed(String),
    BarRecovered,
    ShowExistingInstance,
    /// The engine's settings at start-up, as the menu opens, or after a change made there.
    MenuSettingsRead {
        menu: MenuSettings,
        paste_at_cursor: bool,
    },
    /// "Restart to update" was chosen.
    UpdateInstalling,
    /// Onset still runs. The shortcut may be off.
    UpdateNotInstalled,
    TimerFired(TimerId),
    TimerSetupFailed(TimerId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeliveryTrack {
    Pending,
    Delivering,
    Fallback,
}

/// Extract a clean user-facing message from an [`InflectError`], mirroring macOS `userMessage`.
pub fn user_error_message(error: &InflectError) -> String {
    match error {
        InflectError::NoModel => "No speech model selected".to_owned(),
        InflectError::Permission(kind) => match kind {
            PermissionKind::Microphone => "Microphone access is off".to_owned(),
            PermissionKind::Accessibility => "Accessibility is off".to_owned(),
            PermissionKind::InputMonitoring => "Input monitoring is off".to_owned(),
        },
        InflectError::Audio(msg)
        | InflectError::Stt(msg)
        | InflectError::Llm(msg)
        | InflectError::Deliver(msg)
        | InflectError::Io(msg)
        | InflectError::Network(msg)
        | InflectError::NotImplemented(msg) => {
            let trimmed = msg.trim();
            if trimmed.is_empty() {
                error.to_string()
            } else {
                trimmed.to_owned()
            }
        }
    }
}

/// Extract the target app name for the "Inserted in <App>" confirmation, mirroring macOS
/// `HistoryEntry.destinationName`.
pub fn destination_name(entry: &HistoryEntry) -> Option<String> {
    let app = entry.app.as_ref()?;
    if app.is_secure_field {
        return None;
    }
    let trimmed = app.app_name.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Pure UI state machine turning engine status, observer events, user actions, and timer expirations
/// into recording-bar commands, timer schedules, and tray snapshots.
pub struct AppPresenter {
    engine_available: bool,
    logs_available: bool,
    starting: bool,
    paused: bool,
    hotkey_armed: bool,
    engine_status: Option<EngineStatus>,
    paste_at_cursor: bool,
    hotkey_label: String,
    startup_error: Option<String>,
    hotkey_error: Option<String>,
    last_error: Option<String>,
    delivery_warning: Option<String>,
    bar_error: Option<String>,
    installing: bool,
    /// Latest mode list and active mode for the tray menu.
    menu_settings: MenuSettings,

    visible_bar: Option<BarState>,
    recording_trigger: Option<RecordingTrigger>,
    recording_started: Option<Duration>,
    recording_seconds: u32,
    level_limiter: LevelRateLimiter,
    delivery: DeliveryTrack,

    next_timer_id: usize,
    pending_stage: Option<Stage>,
    processing_timer: Option<TimerId>,
    dismiss_timer: Option<TimerId>,
    /// The dismiss timer of the notice shown for a failed shortcut arm, while that notice may
    /// still be the visible one. Lets a later success take down its own notice and no other.
    arm_failure_notice: Option<TimerId>,
    recording_tick_timer: Option<TimerId>,
    hotkey_retry_timer: Option<TimerId>,
    hotkey_retry_attempt: usize,

    last_tray: TraySnapshot,
    #[cfg(test)]
    tray_rebuilds: usize,
}

impl AppPresenter {
    pub fn new(logs_available: bool) -> Self {
        let initial_ctx = TrayStatusContext {
            engine_available: false,
            logs_available,
            starting: true,
            paused: false,
            hotkey_armed: false,
            engine_status: None,
            paste_at_cursor: true,
            active_confirmation: None,
            startup_error: None,
            hotkey_error: None,
            last_error: None,
            bar_error: None,
            session_in_progress: false,
            installing: false,
            menu_settings: MenuSettings::default(),
        };
        let last_tray = build_tray_snapshot(&initial_ctx);
        Self {
            engine_available: false,
            logs_available,
            starting: true,
            paused: false,
            hotkey_armed: false,
            engine_status: None,
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
            startup_error: None,
            hotkey_error: None,
            last_error: None,
            delivery_warning: None,
            bar_error: None,
            installing: false,
            menu_settings: MenuSettings::default(),
            visible_bar: None,
            recording_trigger: None,
            recording_started: None,
            recording_seconds: 0,
            level_limiter: LevelRateLimiter::new(),
            delivery: DeliveryTrack::Pending,
            next_timer_id: 1,
            pending_stage: None,
            processing_timer: None,
            dismiss_timer: None,
            arm_failure_notice: None,
            recording_tick_timer: None,
            hotkey_retry_timer: None,
            hotkey_retry_attempt: 0,
            last_tray,
            #[cfg(test)]
            tray_rebuilds: 0,
        }
    }

    pub fn visible_bar(&self) -> Option<&BarState> {
        self.visible_bar.as_ref()
    }

    pub fn tray_snapshot(&self) -> &TraySnapshot {
        &self.last_tray
    }

    pub fn menu_settings(&self) -> &MenuSettings {
        &self.menu_settings
    }

    /// Whether the menu may change the engine's settings now.
    pub fn settings_editable(&self) -> bool {
        settings_editable(&self.tray_context())
    }

    /// Whether setup is being started.
    pub fn is_installing(&self) -> bool {
        self.installing
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_hotkey_armed(&self) -> bool {
        self.hotkey_armed
    }

    pub fn is_engine_available(&self) -> bool {
        self.engine_available
    }

    #[cfg(test)]
    pub(crate) fn tray_rebuild_count(&self) -> usize {
        self.tray_rebuilds
    }

    /// Active Win32 timer IDs currently armed (empty whenever idle).
    pub fn active_timer_ids(&self) -> Vec<TimerId> {
        [
            self.processing_timer,
            self.dismiss_timer,
            self.recording_tick_timer,
            self.hotkey_retry_timer,
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Whether the shortcut is armed and the user has not paused Onset.
    pub fn is_listening(&self) -> bool {
        self.hotkey_armed && !self.paused
    }

    /// Advance the presenter with one event at monotonic timestamp `now`.
    pub fn handle(&mut self, event: AppEvent, now: Duration) -> PresenterEffects {
        let mut effects = PresenterEffects::unchanged();

        match event {
            AppEvent::EngineReady {
                paste_at_cursor,
                hotkey_label,
            } => {
                self.engine_available = true;
                self.startup_error = None;
                self.paste_at_cursor = paste_at_cursor;
                if !hotkey_label.trim().is_empty() {
                    self.hotkey_label = hotkey_label;
                }
            }
            AppEvent::StartupError(message) => {
                self.engine_available = false;
                self.starting = false;
                self.hotkey_armed = false;
                self.cancel_hotkey_retry(&mut effects);
                self.startup_error = Some(message.clone());
                self.show_timed(BarState::Error(message), NOTICE_DURATION, &mut effects);
            }
            AppEvent::HotkeyArmSucceeded => {
                self.starting = false;
                self.hotkey_armed = true;
                self.hotkey_error = None;
                self.paused = false;
                self.hotkey_retry_attempt = 0;
                self.cancel_hotkey_retry(&mut effects);
                self.take_down_arm_failure_notice(&mut effects);
            }
            AppEvent::HotkeyArmFailed(message) => {
                self.starting = false;
                self.hotkey_armed = false;
                self.hotkey_error = Some(message.clone());
                // Every arm attempt is one the user asked for, at launch or with Resume, so a
                // failure is never a pause: it must show and it must be retried.
                self.paused = false;
                self.hotkey_retry_attempt = 0;
                self.schedule_next_hotkey_retry(&mut effects);
                if !self.is_session_in_progress() {
                    self.show_timed(BarState::Error(message), NOTICE_DURATION, &mut effects);
                    self.arm_failure_notice = self.dismiss_timer;
                }
            }
            AppEvent::HotkeyArmRetryFailed(message) => {
                self.starting = false;
                self.hotkey_armed = false;
                self.hotkey_error = Some(message);
                self.schedule_next_hotkey_retry(&mut effects);
            }
            AppEvent::StatusChanged(status) => {
                self.handle_status_changed(status, now, &mut effects);
            }
            AppEvent::AudioLevel { rms } => {
                self.handle_audio_level(rms, now, &mut effects);
                // Live levels never change the tray status, tooltip, or menu.
                return effects;
            }
            AppEvent::DictationFinished(entry) => {
                effects.refresh_recent = true;
                self.handle_dictation_finished(&entry, &mut effects);
            }
            AppEvent::DictationSaved => {
                // The bar and the tray already said what became of the dictation.
                effects.refresh_recent = true;
                return effects;
            }
            AppEvent::EngineError(err) => {
                self.handle_engine_error(err, &mut effects);
            }
            AppEvent::Paused => {
                self.starting = false;
                self.paused = true;
                self.hotkey_armed = false;
                self.hotkey_error = None;
                self.delivery = DeliveryTrack::Pending;
                self.delivery_warning = None;
                self.hotkey_retry_attempt = 0;
                self.cancel_hotkey_retry(&mut effects);
                self.hide_bar(&mut effects);
            }
            AppEvent::Resumed {
                status,
                paste_at_cursor,
            } => {
                self.starting = false;
                self.paused = false;
                self.hotkey_armed = true;
                self.hotkey_error = None;
                self.hotkey_retry_attempt = 0;
                self.cancel_hotkey_retry(&mut effects);
                self.take_down_arm_failure_notice(&mut effects);
                self.paste_at_cursor = paste_at_cursor;
                self.engine_status = Some(status.clone());
                match status {
                    EngineStatus::NoModel => {
                        self.show_timed(BarState::NoModel, NOTICE_DURATION, &mut effects);
                    }
                    EngineStatus::NeedsPermission(kind) => {
                        self.show_timed(BarState::Permission(kind), NOTICE_DURATION, &mut effects);
                    }
                    _ => {}
                }
            }
            AppEvent::ActionError(message) => {
                self.last_error = Some(message.clone());
                if !self.is_session_in_progress() {
                    self.show_timed(BarState::Error(message), NOTICE_DURATION, &mut effects);
                }
            }
            AppEvent::BarFailed(message) => {
                self.bar_error = Some(message);
            }
            AppEvent::BarRecovered => {
                self.bar_error = None;
            }
            AppEvent::ShowExistingInstance => {
                self.handle_show_existing(&mut effects);
            }
            AppEvent::MenuSettingsRead {
                menu,
                paste_at_cursor,
            } => {
                self.menu_settings = menu;
                self.paste_at_cursor = paste_at_cursor;
            }
            AppEvent::UpdateInstalling => {
                self.installing = true;
                // Nothing may turn the shortcut on again behind setup.
                self.cancel_hotkey_retry(&mut effects);
            }
            AppEvent::UpdateNotInstalled => {
                self.installing = false;
                self.hotkey_retry_attempt = 0;
                effects.retry_hotkey_arm = !self.paused;
            }
            AppEvent::TimerFired(id) => {
                let may_affect_tray = self.handle_timer(id, now, &mut effects);
                if !may_affect_tray {
                    return effects;
                }
            }
            AppEvent::TimerSetupFailed(id) => {
                self.handle_timer_setup_failed(id, &mut effects);
            }
        }

        self.refresh_tray(&mut effects);
        effects
    }

    fn refresh_tray(&mut self, effects: &mut PresenterEffects) {
        #[cfg(test)]
        {
            self.tray_rebuilds += 1;
        }
        let next_tray = build_tray_snapshot(&self.tray_context());
        if next_tray != self.last_tray {
            self.last_tray = next_tray;
            effects.tray_changed = true;
        }
    }

    fn alloc_timer_id(&mut self) -> TimerId {
        let id = self.next_timer_id;
        self.next_timer_id = self.next_timer_id.wrapping_add(1).max(1);
        TimerId(id)
    }

    fn tray_context(&self) -> TrayStatusContext {
        let active_confirmation = match &self.visible_bar {
            Some(BarState::Inserted(app)) => Some(TrayConfirmation::Inserted(app.clone())),
            Some(BarState::Copied) => Some(TrayConfirmation::Copied),
            _ => None,
        };
        TrayStatusContext {
            engine_available: self.engine_available,
            logs_available: self.logs_available,
            starting: self.starting,
            paused: self.paused,
            hotkey_armed: self.hotkey_armed,
            engine_status: self.engine_status.clone(),
            paste_at_cursor: self.paste_at_cursor,
            active_confirmation,
            startup_error: self.startup_error.clone(),
            hotkey_error: self.hotkey_error.clone(),
            last_error: self.last_error.clone(),
            bar_error: self.bar_error.clone(),
            session_in_progress: self.is_session_in_progress(),
            installing: self.installing,
            menu_settings: self.menu_settings.clone(),
        }
    }

    fn is_completed_bar(&self) -> bool {
        matches!(
            self.visible_bar,
            Some(BarState::Inserted(_) | BarState::Copied)
        )
    }

    fn is_actively_recording(&self) -> bool {
        self.recording_trigger.is_some()
            && self.pending_stage.is_none()
            && matches!(self.visible_bar, Some(BarState::Recording { .. }))
    }

    /// A dictation is recording, being worked on or being delivered. Its paste uses the clipboard.
    pub fn is_session_in_progress(&self) -> bool {
        self.is_actively_recording()
            || self.pending_stage.is_some()
            || matches!(
                self.engine_status,
                Some(
                    EngineStatus::Recording { .. }
                        | EngineStatus::Transcribing
                        | EngineStatus::Polishing
                        | EngineStatus::Delivering
                )
            )
    }

    fn handle_status_changed(
        &mut self,
        status: EngineStatus,
        now: Duration,
        effects: &mut PresenterEffects,
    ) {
        self.engine_status = Some(status.clone());
        match status {
            EngineStatus::Recording { trigger } => {
                if self.pending_stage.is_none()
                    && let Some(BarState::Recording {
                        trigger: current_trigger,
                        seconds,
                        levels,
                    }) = &mut self.visible_bar
                {
                    if *current_trigger == trigger {
                        return;
                    }
                    *current_trigger = trigger;
                    self.recording_trigger = Some(trigger);
                    effects.bar = BarAction::Show(BarState::Recording {
                        trigger,
                        seconds: *seconds,
                        levels: levels.clone(),
                    });
                    return;
                }
                self.last_error = None;
                self.delivery_warning = None;
                self.cancel_processing_delay(effects);
                self.cancel_dismiss(effects);
                self.recording_trigger = Some(trigger);
                self.recording_started = Some(now);
                self.recording_seconds = 0;
                self.level_limiter.reset();
                self.delivery = DeliveryTrack::Pending;
                self.set_recording_tick(effects);
                self.visible_bar = Some(BarState::Recording {
                    trigger,
                    seconds: 0,
                    levels: Levels::default(),
                });
                effects.bar = BarAction::Show(BarState::Recording {
                    trigger,
                    seconds: 0,
                    levels: Levels::default(),
                });
            }
            EngineStatus::Transcribing => {
                self.enter_processing(Stage::Transcribing, effects);
            }
            EngineStatus::Polishing => {
                self.enter_processing(Stage::Rewriting, effects);
            }
            EngineStatus::Delivering => {
                self.delivery = DeliveryTrack::Delivering;
                self.delivery_warning = None;
                let stage = if self.paste_at_cursor {
                    Stage::Inserting
                } else {
                    Stage::Copying
                };
                self.enter_processing(stage, effects);
            }
            EngineStatus::Ready | EngineStatus::LoadingModel(_) => {
                if self.delivery == DeliveryTrack::Delivering {
                    self.delivery = DeliveryTrack::Pending;
                    self.delivery_warning = None;
                }
                self.cancel_processing_delay(effects);
                self.cancel_recording_tick(effects);
                self.recording_trigger = None;
                self.recording_started = None;
                if let Some(
                    BarState::Recording { .. }
                    | BarState::Working(_)
                    | BarState::Permission(_)
                    | BarState::NoModel,
                ) = self.visible_bar
                {
                    self.hide_bar(effects);
                }
            }
            EngineStatus::NeedsPermission(kind) => {
                if !self.is_completed_bar() && self.delivery != DeliveryTrack::Delivering {
                    self.show_timed(BarState::Permission(kind), NOTICE_DURATION, effects);
                }
            }
            EngineStatus::NoModel => {
                self.show_timed(BarState::NoModel, NOTICE_DURATION, effects);
            }
        }
    }

    fn enter_processing(&mut self, stage: Stage, effects: &mut PresenterEffects) {
        self.cancel_recording_tick(effects);
        self.pending_stage = Some(stage);
        if matches!(self.visible_bar, Some(BarState::Working(_))) {
            self.cancel_processing_delay(effects);
            self.pending_stage = Some(stage);
            self.show_bar(BarState::Working(stage), effects);
            return;
        }
        if self.processing_timer.is_none() {
            let id = self.alloc_timer_id();
            self.processing_timer = Some(id);
            effects.timers.push(TimerAction::Set {
                id,
                kind: AppTimer::ProcessingDelay,
                delay: PROCESSING_DELAY,
                repeating: false,
            });
        }
    }

    fn handle_audio_level(&mut self, rms: f32, now: Duration, effects: &mut PresenterEffects) {
        if !self.is_actively_recording() {
            return;
        }
        let Some(level) = self.level_limiter.accept_normalized(now, rms) else {
            return;
        };
        if let Some(started) = self.recording_started {
            self.recording_seconds = now
                .saturating_sub(started)
                .as_secs()
                .min(u64::from(u32::MAX)) as u32;
        }
        if let Some(BarState::Recording {
            trigger,
            seconds,
            levels,
        }) = &mut self.visible_bar
        {
            levels.push(level);
            *seconds = self.recording_seconds;
            effects.bar = BarAction::Show(BarState::Recording {
                trigger: *trigger,
                seconds: *seconds,
                levels: levels.clone(),
            });
        }
    }

    fn handle_dictation_finished(&mut self, entry: &HistoryEntry, effects: &mut PresenterEffects) {
        let pasted = self.paste_at_cursor && self.delivery != DeliveryTrack::Fallback;
        self.delivery = DeliveryTrack::Pending;
        self.last_error = self.delivery_warning.take();
        self.recording_trigger = None;
        self.recording_started = None;
        self.recording_seconds = 0;
        let state = if pasted {
            BarState::Inserted(destination_name(entry))
        } else {
            BarState::Copied
        };
        self.show_timed(state, CONFIRMATION_DURATION, effects);
    }

    fn handle_engine_error(&mut self, error: InflectError, effects: &mut PresenterEffects) {
        match error {
            InflectError::NoModel => {
                self.engine_status = Some(EngineStatus::NoModel);
                self.show_timed(BarState::NoModel, NOTICE_DURATION, effects);
            }
            InflectError::Permission(kind) => {
                self.engine_status = Some(EngineStatus::NeedsPermission(kind));
                if !self.is_completed_bar() && self.delivery != DeliveryTrack::Delivering {
                    self.show_timed(BarState::Permission(kind), NOTICE_DURATION, effects);
                }
            }
            InflectError::Deliver(_) if self.delivery == DeliveryTrack::Delivering => {
                let message = user_error_message(&error);
                self.delivery = DeliveryTrack::Fallback;
                self.last_error = Some(message.clone());
                self.show_timed(BarState::Error(message), NOTICE_DURATION, effects);
            }
            other if self.delivery == DeliveryTrack::Delivering => {
                // Non-delivery error during Delivering (for example a history write I/O error):
                // keep the paste result separate and surface this warning in the tray.
                let message = user_error_message(&other);
                self.last_error = Some(message.clone());
                self.delivery_warning = Some(message);
            }
            other => {
                let message = user_error_message(&other);
                self.last_error = Some(message.clone());
                self.show_timed(BarState::Error(message), NOTICE_DURATION, effects);
            }
        }
    }

    fn handle_show_existing(&mut self, effects: &mut PresenterEffects) {
        // While paused the shortcut does nothing, so the hint would be a false promise. The
        // tray already says "Paused".
        if self.is_session_in_progress() || self.paused {
            return;
        }
        let shows_arm_failure = self.startup_error.is_none() && self.hotkey_error.is_some();
        let state = if let Some(err) = self.startup_error.clone() {
            BarState::Error(err)
        } else if let Some(err) = self.hotkey_error.clone() {
            BarState::Error(err)
        } else if matches!(self.engine_status, Some(EngineStatus::NoModel)) {
            BarState::NoModel
        } else if let Some(EngineStatus::NeedsPermission(kind)) = self.engine_status {
            BarState::Permission(kind)
        } else {
            BarState::Hint(self.hotkey_label.clone())
        };
        self.show_timed(state, NOTICE_DURATION, effects);
        if shows_arm_failure {
            self.arm_failure_notice = self.dismiss_timer;
        }
    }

    /// Hides the shortcut failure notice if it is still the one on screen. Called on every path
    /// that arms the shortcut. A newer notice has its own dismiss timer and is left alone.
    fn take_down_arm_failure_notice(&mut self, effects: &mut PresenterEffects) {
        let notice = self.arm_failure_notice.take();
        if notice.is_some() && notice == self.dismiss_timer {
            self.hide_bar(effects);
        }
    }

    /// Returns true if handling this timer may change the tray snapshot.
    fn handle_timer(&mut self, id: TimerId, now: Duration, effects: &mut PresenterEffects) -> bool {
        if self.processing_timer == Some(id) {
            self.processing_timer = None;
            effects.timers.push(TimerAction::Cancel(id));
            if let Some(stage) = self.pending_stage {
                self.show_bar(BarState::Working(stage), effects);
            }
            true
        } else if self.dismiss_timer == Some(id) {
            self.hide_bar(effects);
            true
        } else if self.recording_tick_timer == Some(id) {
            if !self.is_actively_recording() {
                self.cancel_recording_tick(effects);
                return false;
            }
            let Some(started) = self.recording_started else {
                return false;
            };
            let next_seconds = now
                .saturating_sub(started)
                .as_secs()
                .min(u64::from(u32::MAX)) as u32;
            if next_seconds != self.recording_seconds {
                self.recording_seconds = next_seconds;
                if let Some(BarState::Recording {
                    trigger,
                    seconds,
                    levels,
                }) = &mut self.visible_bar
                {
                    *seconds = next_seconds;
                    effects.bar = BarAction::Show(BarState::Recording {
                        trigger: *trigger,
                        seconds: *seconds,
                        levels: levels.clone(),
                    });
                }
            }
            false
        } else if self.hotkey_retry_timer == Some(id) {
            self.hotkey_retry_timer = None;
            effects.timers.push(TimerAction::Cancel(id));
            if self.engine_available && !self.paused && !self.hotkey_armed {
                effects.retry_hotkey_arm = true;
            }
            false
        } else {
            // Stale timer callback: kill defensively and ignore.
            effects.timers.push(TimerAction::Cancel(id));
            false
        }
    }

    fn handle_timer_setup_failed(&mut self, id: TimerId, effects: &mut PresenterEffects) {
        if self.processing_timer == Some(id) {
            self.processing_timer = None;
            if let Some(stage) = self.pending_stage {
                self.show_bar(BarState::Working(stage), effects);
            }
        } else if self.dismiss_timer == Some(id) {
            self.dismiss_timer = None;
            self.hide_bar(effects);
        } else if self.recording_tick_timer == Some(id) {
            self.recording_tick_timer = None;
        } else if self.hotkey_retry_timer == Some(id) {
            // Scheduling already counted this attempt, so retrying now keeps the same limit.
            self.hotkey_retry_timer = None;
            if self.engine_available && !self.paused && !self.hotkey_armed {
                effects.retry_hotkey_arm = true;
            }
        }
    }

    fn schedule_next_hotkey_retry(&mut self, effects: &mut PresenterEffects) {
        self.cancel_hotkey_retry(effects);
        if !self.engine_available || self.paused || self.hotkey_armed {
            return;
        }
        let Some(&delay) = HOTKEY_RETRY_DELAYS.get(self.hotkey_retry_attempt) else {
            return;
        };
        self.hotkey_retry_attempt += 1;
        let id = self.alloc_timer_id();
        self.hotkey_retry_timer = Some(id);
        effects.timers.push(TimerAction::Set {
            id,
            kind: AppTimer::HotkeyRetry,
            delay,
            repeating: false,
        });
    }

    fn cancel_hotkey_retry(&mut self, effects: &mut PresenterEffects) {
        if let Some(id) = self.hotkey_retry_timer.take() {
            effects.timers.push(TimerAction::Cancel(id));
        }
    }

    fn show_timed(&mut self, state: BarState, duration: Duration, effects: &mut PresenterEffects) {
        self.cancel_processing_delay(effects);
        self.cancel_recording_tick(effects);
        self.cancel_dismiss(effects);
        self.recording_trigger = None;
        self.recording_started = None;
        let id = self.alloc_timer_id();
        self.dismiss_timer = Some(id);
        effects.timers.push(TimerAction::Set {
            id,
            kind: AppTimer::Dismiss,
            delay: duration,
            repeating: false,
        });
        self.show_bar(state, effects);
    }

    fn show_bar(&mut self, state: BarState, effects: &mut PresenterEffects) {
        self.visible_bar = Some(state.clone());
        effects.bar = BarAction::Show(state);
    }

    fn hide_bar(&mut self, effects: &mut PresenterEffects) {
        self.cancel_processing_delay(effects);
        self.cancel_dismiss(effects);
        self.cancel_recording_tick(effects);
        self.recording_trigger = None;
        self.recording_started = None;
        self.recording_seconds = 0;
        if self.visible_bar.take().is_some() {
            effects.bar = BarAction::Hide;
        }
    }

    fn set_recording_tick(&mut self, effects: &mut PresenterEffects) {
        if self.recording_tick_timer.is_none() {
            let id = self.alloc_timer_id();
            self.recording_tick_timer = Some(id);
            effects.timers.push(TimerAction::Set {
                id,
                kind: AppTimer::RecordingTick,
                delay: RECORDING_TICK_INTERVAL,
                repeating: true,
            });
        }
    }

    fn cancel_recording_tick(&mut self, effects: &mut PresenterEffects) {
        if let Some(id) = self.recording_tick_timer.take() {
            effects.timers.push(TimerAction::Cancel(id));
        }
    }

    fn cancel_processing_delay(&mut self, effects: &mut PresenterEffects) {
        self.pending_stage = None;
        if let Some(id) = self.processing_timer.take() {
            effects.timers.push(TimerAction::Cancel(id));
        }
    }

    fn cancel_dismiss(&mut self, effects: &mut PresenterEffects) {
        if let Some(id) = self.dismiss_timer.take() {
            effects.timers.push(TimerAction::Cancel(id));
        }
    }
}

#[cfg(test)]
#[path = "presenter_tests.rs"]
mod tests;
