use crate::first_run::{Dialog, Microphone, PROCESSOR_TOO_OLD, problem_line};
use crate::level::LevelRateLimiter;
use crate::model_setup::{ModelRole, ModelState, ModelStates, Msg, News, Problem, SpeakerDownload};
use crate::settings_menu::MenuSettings;
use crate::tray_model::{
    TrayConfirmation, TraySnapshot, TrayStatusContext, build_tray_snapshot, mic_is_off,
};
use crate::ui::host::{HostState, WindowCommand};
use crate::update_model::UpdateState;
use crate::{BarState, Levels, Stage};
use inflect_core::copy::{
    MODEL_NOT_CHOSEN, MODEL_SPEECH_CHECKING, MODEL_SPEECH_CONNECTING, MODEL_SPEECH_QUEUED,
    STATUS_NO_SPEECH_MODEL_SELECTED, model_speech_downloading, not_pasted_line,
};
use inflect_core::tokens::duration_ms;
use inflect_core::{
    EngineStatus, HistoryEntry, HistoryStatus, InflectError, LearnedWord, PermissionKind,
    RecordingTrigger, Settings,
};
use inflect_platform::windows::permissions_logic::MicrophoneSwitch;
use std::collections::VecDeque;
use std::time::Duration;

/// Wait before switching from Recording to a Working banner so sub-150 ms decode-ahead
/// dictations transition straight to Inserted/Copied without a single-frame flash.
pub const PROCESSING_DELAY: Duration = Duration::from_millis(duration_ms::PROCESSING_DELAY);

/// How long the Inserted / Copied confirmation stays visible (matches macOS RecordingPill).
pub const CONFIRMATION_DURATION: Duration = Duration::from_millis(duration_ms::CONFIRMATION);

/// How long error, no-model, permission, and hint notices stay visible on the bar.
/// The Windows bar has no dismiss button, so notices hide after this delay.
/// No-model and permission states stay in the tray until resolved. The last error is kept until
/// the next recording starts or a dictation finishes. The tray shows it whenever nothing more
/// pressing (paused, shortcut unavailable, starting, a paste confirmation) has the status line.
pub const NOTICE_DURATION: Duration = Duration::from_millis(duration_ms::NOTICE);

/// How long words that are nowhere else stay on the bar, with Copy.
pub const NOT_PASTED_DURATION: Duration = Duration::from_millis(duration_ms::NOT_PASTED);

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
    /// Show this dialog and answer with `AppEvent::DialogClosed`.
    pub dialog: Option<Dialog>,
    /// Tell the thread that looks after the models.
    pub models: Option<Msg>,
}

impl PresenterEffects {
    fn unchanged() -> Self {
        Self {
            bar: BarAction::Unchanged,
            timers: Vec::new(),
            tray_changed: false,
            retry_hotkey_arm: false,
            refresh_recent: false,
            dialog: None,
            models: None,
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
    /// A dictation was not pasted, and History does not hold it. This is the last copy.
    DictationUnsaved(Box<HistoryEntry>),
    /// The user corrected a name, and the vocabulary has it now.
    WordLearned(LearnedWord),
    /// Copy on `BarState::NotPasted` worked.
    UnsavedCopied,
    EngineError(InflectError),
    Paused,
    Resumed {
        status: EngineStatus,
        paste_at_cursor: bool,
    },
    ActionError(String),
    BarFailed(String),
    BarRecovered,
    /// The button of the notice on the bar did what it says.
    NoticeAnswered,
    /// The engine's settings at start-up, as the menu or the window opens, or after a change.
    MenuSettingsRead {
        menu: MenuSettings,
        paste_at_cursor: bool,
        hotkey_label: String,
    },
    /// Another shortcut was chosen and works now.
    ShortcutChanged,
    /// The engine's status as the menu opens. It answers no key press, so the bar stays as it is.
    StatusRead {
        status: EngineStatus,
        mic_switch: Option<MicrophoneSwitch>,
    },
    Models {
        news: News,
        /// For `News::Welcome`: this PC has none.
        no_microphone: bool,
    },
    /// How far the speaker model is.
    SpeakerDownload(SpeakerDownload),
    /// A model's download was chosen in the window.
    ModelChosen(ModelRole),
    /// This PC cannot run Onset. The engine was not started.
    ProcessorTooOld,
    /// `yes` is `None` when the dialog could not be shown.
    DialogClosed {
        dialog: Dialog,
        yes: Option<bool>,
    },
    /// "Restart to update" was chosen.
    UpdateInstalling,
    /// Onset still runs. The shortcut may be off.
    UpdateNotInstalled {
        /// Whether the shortcut was turned off for it.
        shortcut_off: bool,
    },
    /// The updater says something else now. Only the window shows it before it is asked.
    UpdateChanged,
    /// Asked in the window. `app.rs` carries it out.
    Window(WindowCommand),
    TimerFired(TimerId),
    TimerSetupFailed(TimerId),
}

/// A dialog that waits for its turn. Its words are made when it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waiting {
    Speech,
    Welcome { no_microphone: bool },
    Failed(Problem),
    Processor,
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

/// Extract the target app name for the "Added to <App>" confirmation, mirroring macOS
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
    models: ModelStates,
    speaker: SpeakerDownload,
    /// Windows refused the microphone when the last dictation opened it, though its settings
    /// allow it.
    mic_blocked: bool,
    mic_switch: Option<MicrophoneSwitch>,
    /// Dialogs to show, one at a time and never during a dictation.
    waiting: VecDeque<Waiting>,
    dialog_open: bool,

    visible_bar: Option<BarState>,
    /// What Copy on `BarState::NotPasted` copies, for as long as the bar shows it.
    unsaved: Option<Box<HistoryEntry>>,
    /// Learned words the bar has not told yet, because it was showing something else.
    learned: VecDeque<LearnedWord>,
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

impl Default for AppPresenter {
    fn default() -> Self {
        let initial_ctx = TrayStatusContext {
            engine_available: false,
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
            models: ModelStates::default(),
            mic_blocked: false,
            mic_switch: None,
        };
        let last_tray = build_tray_snapshot(&initial_ctx);
        Self {
            engine_available: false,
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
            models: ModelStates::default(),
            speaker: SpeakerDownload::None,
            mic_blocked: false,
            mic_switch: None,
            waiting: VecDeque::new(),
            dialog_open: false,
            visible_bar: None,
            unsaved: None,
            learned: VecDeque::new(),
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
}

impl AppPresenter {
    pub fn visible_bar(&self) -> Option<&BarState> {
        self.visible_bar.as_ref()
    }

    /// The dictation the bar offers to copy.
    pub fn unsaved(&self) -> Option<&HistoryEntry> {
        self.unsaved.as_deref()
    }

    pub fn tray_snapshot(&self) -> &TraySnapshot {
        &self.last_tray
    }

    pub fn menu_settings(&self) -> &MenuSettings {
        &self.menu_settings
    }

    /// Whether what stops dictation may have been put right outside Onset since it was said.
    pub fn status_may_be_old(&self) -> bool {
        matches!(
            self.engine_status,
            Some(EngineStatus::NoModel | EngineStatus::NeedsPermission(_))
        )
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
            AppEvent::DictationUnsaved(entry) => self.handle_unsaved(entry, &mut effects),
            AppEvent::WordLearned(word) => self.learned.push_back(word),
            AppEvent::UnsavedCopied => {
                self.show_timed(BarState::Copied, CONFIRMATION_DURATION, &mut effects);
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
                        self.show_timed(self.no_model_bar(), NOTICE_DURATION, &mut effects);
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
            AppEvent::UpdateChanged | AppEvent::Window(_) => return effects,
            AppEvent::NoticeAnswered => {
                if !self.is_session_in_progress() {
                    self.hide_bar(&mut effects);
                }
            }
            AppEvent::MenuSettingsRead {
                menu,
                paste_at_cursor,
                hotkey_label,
            } => {
                self.menu_settings = menu;
                self.paste_at_cursor = paste_at_cursor;
                self.hotkey_label = hotkey_label;
            }
            AppEvent::ShortcutChanged => self.show_hint(&mut effects),
            AppEvent::StatusRead { status, mic_switch } => {
                self.mic_switch = mic_switch;
                if matches!(self.engine_status, Some(EngineStatus::NeedsPermission(_))) {
                    self.mic_blocked = false;
                }
                self.engine_status = Some(status);
            }
            AppEvent::Models {
                news,
                no_microphone,
            } => self.handle_models(news, no_microphone, &mut effects),
            AppEvent::ModelChosen(ModelRole::Speech) => {
                self.get_speech_model(Msg::Get(ModelRole::Speech), &mut effects);
            }
            // The window shows how far it is.
            AppEvent::ModelChosen(role) => effects.models = Some(Msg::Get(role)),
            // The window alone shows it.
            AppEvent::SpeakerDownload(now) => {
                self.speaker = now;
                return effects;
            }
            AppEvent::ProcessorTooOld => {
                self.engine_available = false;
                self.starting = false;
                self.startup_error = Some(PROCESSOR_TOO_OLD.to_owned());
                self.waiting.push_back(Waiting::Processor);
            }
            AppEvent::DialogClosed { dialog, yes } => {
                self.dialog_open = false;
                match (dialog, yes) {
                    (_, None) => {}
                    (Dialog::SpeechQuestion { .. }, Some(yes)) => {
                        let answer = Msg::Answered(ModelRole::Speech, yes);
                        if yes {
                            self.get_speech_model(answer, &mut effects);
                        } else {
                            effects.models = Some(answer);
                        }
                    }
                    (Dialog::Welcome { .. }, Some(_)) => effects.models = Some(Msg::Welcomed),
                    (Dialog::DownloadFailed { .. } | Dialog::ProcessorTooOld, Some(_)) => {}
                }
            }
            AppEvent::UpdateInstalling => {
                self.installing = true;
                // Nothing may turn the shortcut on again behind setup.
                self.cancel_hotkey_retry(&mut effects);
            }
            AppEvent::UpdateNotInstalled { shortcut_off } => {
                self.installing = false;
                self.hotkey_retry_attempt = 0;
                if shortcut_off {
                    effects.retry_hotkey_arm = !self.paused;
                } else {
                    // A dictation may run now. Only a retry that was planned before comes back.
                    self.schedule_next_hotkey_retry(&mut effects);
                }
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

        self.tell_learned(&mut effects);
        effects.dialog = self.next_dialog();
        self.refresh_tray(&mut effects);
        effects
    }

    /// One learned word at a time, and never in the place of a dictation or a message.
    fn tell_learned(&mut self, effects: &mut PresenterEffects) {
        if self.visible_bar.is_none()
            && !self.is_session_in_progress()
            && let Some(word) = self.learned.pop_front()
        {
            self.show_timed(BarState::Learned(word), NOTICE_DURATION, effects);
        }
    }

    fn handle_models(&mut self, news: News, no_microphone: bool, effects: &mut PresenterEffects) {
        match news {
            News::States(states) => self.models = states,
            News::AskForSpeech => self.waiting.push_back(Waiting::Speech),
            News::StillMissing => {
                if !self.is_session_in_progress() {
                    self.show_timed(self.no_model_bar(), NOTICE_DURATION, effects);
                }
            }
            News::SpeechReady => self.show_hint(effects),
            News::Welcome => self.waiting.push_back(Waiting::Welcome { no_microphone }),
            News::Failed {
                problem,
                answer: true,
                ..
            } => {
                self.waiting.push_back(Waiting::Failed(problem));
                if matches!(self.visible_bar, Some(BarState::Notice(_))) {
                    self.hide_bar(effects);
                }
            }
            News::Failed { problem, .. } => {
                if !self.is_session_in_progress() {
                    let error = BarState::Error(problem_line(problem));
                    self.show_timed(error, NOTICE_DURATION, effects);
                }
            }
        }
    }

    /// The person just asked for the speech model, so the bar says that it is on its way.
    fn get_speech_model(&mut self, msg: Msg, effects: &mut PresenterEffects) {
        effects.models = Some(msg);
        if !self.is_session_in_progress() {
            let notice = BarState::Notice(MODEL_SPEECH_CONNECTING.to_owned());
            self.show_timed(notice, NOTICE_DURATION, effects);
        }
    }

    fn show_hint(&mut self, effects: &mut PresenterEffects) {
        if self.is_listening() && !self.is_session_in_progress() {
            let hint = BarState::Hint(self.hotkey_label.clone());
            self.show_timed(hint, NOTICE_DURATION, effects);
        }
    }

    /// The next dialog whose time has come. One that no longer applies is dropped.
    fn next_dialog(&mut self) -> Option<Dialog> {
        if self.dialog_open || self.waiting.is_empty() || self.is_session_in_progress() {
            return None;
        }
        self.waiting.retain(|waiting| {
            *waiting != Waiting::Speech || matches!(self.models.speech, ModelState::Missing(_))
        });
        let works = self.is_listening();
        let at = self
            .waiting
            .iter()
            .position(|waiting| works || !matches!(waiting, Waiting::Welcome { .. }))?;
        self.dialog_open = true;
        Some(match self.waiting.remove(at)? {
            Waiting::Speech => Dialog::SpeechQuestion {
                bytes: self.models.speech_bytes,
            },
            Waiting::Welcome { no_microphone } => Dialog::Welcome {
                shortcut: self.hotkey_label.clone(),
                microphone: if mic_is_off(&self.tray_context()) {
                    Microphone::Blocked
                } else if no_microphone {
                    Microphone::None
                } else {
                    Microphone::Ready
                },
            },
            Waiting::Failed(problem) => Dialog::DownloadFailed { problem },
            Waiting::Processor => Dialog::ProcessorTooOld,
        })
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

    /// What the window shows of Onset's state. The rest of it is Windows' and the updater's.
    pub fn host_state(
        &self,
        settings: &Settings,
        start_at_sign_in: bool,
        update: UpdateState,
    ) -> HostState {
        HostState {
            speaker: self.speaker.clone(),
            ..HostState::new(
                &self.tray_context(),
                &self.hotkey_label,
                settings,
                start_at_sign_in,
                update,
            )
        }
    }

    fn tray_context(&self) -> TrayStatusContext {
        let active_confirmation = match &self.visible_bar {
            Some(BarState::Inserted(app)) => Some(TrayConfirmation::Inserted(app.clone())),
            Some(BarState::Copied) => Some(TrayConfirmation::Copied),
            _ => None,
        };
        TrayStatusContext {
            engine_available: self.engine_available,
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
            models: self.models.clone(),
            mic_blocked: self.mic_blocked,
            mic_switch: self.mic_switch,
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
                        mode,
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
                        mode: mode.clone(),
                    });
                    return;
                }
                self.last_error = None;
                self.delivery_warning = None;
                self.mic_blocked = false;
                self.cancel_processing_delay(effects);
                self.cancel_dismiss(effects);
                self.recording_trigger = Some(trigger);
                self.recording_started = Some(now);
                self.recording_seconds = 0;
                self.level_limiter.reset();
                self.delivery = DeliveryTrack::Pending;
                self.set_recording_tick(effects);
                let listening = BarState::Recording {
                    trigger,
                    seconds: 0,
                    levels: Levels::default(),
                    mode: self.menu_settings.mode_name.clone(),
                };
                self.show_bar(listening, effects);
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
                let over = match self.visible_bar {
                    Some(
                        BarState::Recording { .. }
                        | BarState::Working(_)
                        | BarState::ModelMissing
                        | BarState::NoModel(_),
                    ) => true,
                    // Windows' settings allow the microphone, and it could not be opened. That is
                    // why this dictation ended, so it stays to be read.
                    Some(BarState::Permission(_)) => !self.mic_blocked,
                    _ => false,
                };
                if over {
                    self.hide_bar(effects);
                }
            }
            EngineStatus::NeedsPermission(kind) => {
                if !self.is_completed_bar() && self.delivery != DeliveryTrack::Delivering {
                    self.show_timed(BarState::Permission(kind), NOTICE_DURATION, effects);
                }
            }
            // Answers no key press. The thread that looks after the models asks or reminds.
            EngineStatus::NoModel => {}
        }
    }

    /// What to say to a key press without a speech model.
    fn no_model_bar(&self) -> BarState {
        let notice = |text: String| BarState::Notice(text);
        let missing = |text: &str| BarState::NoModel(text.to_owned());
        match self.models.speech {
            ModelState::Missing(_) => BarState::ModelMissing,
            ModelState::Downloading(None) => notice(MODEL_SPEECH_CONNECTING.to_owned()),
            ModelState::Downloading(Some(percent)) => notice(model_speech_downloading(percent)),
            ModelState::Checking => notice(MODEL_SPEECH_CHECKING.to_owned()),
            ModelState::Queued => notice(MODEL_SPEECH_QUEUED.to_owned()),
            ModelState::NotChosen => missing(MODEL_NOT_CHOSEN),
            ModelState::Unknown | ModelState::Installed => missing(STATUS_NO_SPEECH_MODEL_SELECTED),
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
            mode,
        }) = &mut self.visible_bar
        {
            levels.push(level);
            *seconds = self.recording_seconds;
            effects.bar = BarAction::Show(BarState::Recording {
                trigger: *trigger,
                seconds: *seconds,
                levels: levels.clone(),
                mode: mode.clone(),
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

    fn handle_unsaved(&mut self, entry: Box<HistoryEntry>, effects: &mut PresenterEffects) {
        // It can arrive after the next dictation has started, which keeps the bar.
        let HistoryStatus::NotPasted(reason) = entry.status else {
            return;
        };
        if self.delivery != DeliveryTrack::Fallback {
            return;
        }
        self.delivery = DeliveryTrack::Pending;
        let line = not_pasted_line(reason, entry.blocked_by.as_deref(), false);
        self.show_timed(BarState::NotPasted(line), NOT_PASTED_DURATION, effects);
        self.unsaved = Some(entry);
    }

    fn handle_engine_error(&mut self, error: InflectError, effects: &mut PresenterEffects) {
        match error {
            InflectError::NoModel => {
                self.engine_status = Some(EngineStatus::NoModel);
                self.last_error = None;
                self.show_timed(self.no_model_bar(), NOTICE_DURATION, effects);
            }
            InflectError::Permission(kind) => {
                self.engine_status = Some(EngineStatus::NeedsPermission(kind));
                self.mic_blocked = kind == PermissionKind::Microphone;
                self.last_error = None;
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
            // History is written after the paste. That it failed does not undo the paste, so the
            // bar goes on saying where the words went, and the tray says this.
            InflectError::Io(_) if self.is_completed_bar() => {
                self.last_error = Some(user_error_message(&error));
            }
            other => {
                let message = user_error_message(&other);
                self.last_error = Some(message.clone());
                self.show_timed(BarState::Error(message), NOTICE_DURATION, effects);
            }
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
                    mode,
                }) = &mut self.visible_bar
                {
                    *seconds = next_seconds;
                    effects.bar = BarAction::Show(BarState::Recording {
                        trigger: *trigger,
                        seconds: *seconds,
                        levels: levels.clone(),
                        mode: mode.clone(),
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
        self.unsaved = None;
        effects.bar = BarAction::Show(state);
    }

    fn hide_bar(&mut self, effects: &mut PresenterEffects) {
        self.cancel_processing_delay(effects);
        self.cancel_dismiss(effects);
        self.cancel_recording_tick(effects);
        self.recording_trigger = None;
        self.recording_started = None;
        self.recording_seconds = 0;
        self.unsaved = None;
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

#[cfg(test)]
#[path = "presenter_setup_tests.rs"]
mod setup_tests;
