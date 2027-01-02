//! What the window learns from the rest of Onset: the state in the sidebar, the notice on top of
//! a page and the settings. Made on the thread that owns the tray, and sent to the window whole.

use super::canvas::Ink;
use crate::first_run::problem_line;
use crate::model_setup::{ModelRole, ModelState, ModelStates, Problem, SpeakerDownload};
use crate::settings_menu::SettingChange;
use crate::tray_model::{
    OPEN_MICROPHONE_SETTINGS, TrayCommand, TrayStatusContext, mic_is_off, microphone_advice,
    model_progress, settings_editable, tray_status_label,
};
use crate::update_model::UpdateState;
use inflect_core::copy::{
    MODEL_CANCEL_DOWNLOAD, MODEL_NOT_CHOSEN, STATUS_NO_SPEECH_MODEL, TRY_AGAIN,
    model_speech_download, model_speech_download_again, talk_hint,
};
use inflect_core::tokens::colors;
use inflect_core::{EngineStatus, Settings};

/// What the dot in the sidebar says, beside the word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ready,
    Listening,
    Trouble,
    /// Paused, starting or at work.
    Quiet,
}

impl Tone {
    pub const fn ink(self) -> Ink {
        match self {
            Self::Ready => colors::SUCCESS,
            Self::Listening => colors::RECORDING,
            Self::Trouble => colors::WARNING,
            Self::Quiet => colors::MUTED,
        }
    }
}

/// Something that keeps dictation from working, and what can be done about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub words: String,
    pub action: Option<(String, WindowCommand)>,
}

impl Notice {
    pub fn new(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            action: None,
        }
    }

    fn with(words: impl Into<String>, label: impl Into<String>, command: WindowCommand) -> Self {
        Self {
            words: words.into(),
            action: Some((label.into(), command)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostState {
    pub status: String,
    pub tone: Tone,
    /// How to talk. `None` while the shortcut does nothing.
    pub hint: Option<String>,
    pub notice: Option<Notice>,
    pub settings: Settings,
    /// Whether a setting may be changed now. Not during a dictation.
    pub editable: bool,
    pub dictating: bool,
    /// What the registry says about starting at sign-in.
    pub start_at_sign_in: bool,
    pub update: UpdateState,
    /// How far each model is. What is installed is read from its folder.
    pub models: ModelStates,
    pub speaker: SpeakerDownload,
}

impl HostState {
    pub fn new(
        ctx: &TrayStatusContext,
        shortcut: &str,
        settings: &Settings,
        start_at_sign_in: bool,
        update: UpdateState,
    ) -> Self {
        Self {
            status: tray_status_label(ctx),
            tone: tone(ctx),
            hint: (ctx.hotkey_armed && !ctx.paused)
                .then(|| talk_hint(shortcut, settings.activation)),
            notice: notice(ctx),
            settings: settings.clone(),
            editable: settings_editable(ctx),
            dictating: ctx.session_in_progress,
            start_at_sign_in,
            update,
            models: ctx.models.clone(),
            speaker: SpeakerDownload::None,
        }
    }
}

fn tone(ctx: &TrayStatusContext) -> Tone {
    if ctx.startup_error.is_some() {
        return Tone::Trouble;
    }
    if ctx.paused || ctx.installing {
        return Tone::Quiet;
    }
    if ctx.hotkey_error.is_some() || ctx.last_error.is_some() || mic_is_off(ctx) {
        return Tone::Trouble;
    }
    match ctx.engine_status {
        Some(EngineStatus::Recording { .. }) => Tone::Listening,
        Some(EngineStatus::Ready) => match ctx.models.speech {
            ModelState::Missing(_) => Tone::Trouble,
            state if model_progress(ModelRole::Speech, state).is_some() => Tone::Quiet,
            _ => Tone::Ready,
        },
        Some(EngineStatus::NoModel) => match model_progress(ModelRole::Speech, ctx.models.speech) {
            Some(_) => Tone::Quiet,
            None => Tone::Trouble,
        },
        Some(EngineStatus::NeedsPermission(_)) => Tone::Trouble,
        _ => Tone::Quiet,
    }
}

fn notice(ctx: &TrayStatusContext) -> Option<Notice> {
    if let Some(error) = &ctx.startup_error {
        return Some(Notice::new(error));
    }
    if ctx.installing || ctx.starting {
        return None;
    }
    if ctx.paused {
        return Some(Notice::with(
            "Onset is paused. The shortcut does nothing until you resume.",
            "Resume",
            WindowCommand::Run(TrayCommand::Resume),
        ));
    }
    if ctx.hotkey_error.is_some() {
        return Some(Notice::with(
            tray_status_label(ctx),
            TRY_AGAIN,
            WindowCommand::Run(TrayCommand::Resume),
        ));
    }
    if mic_is_off(ctx) {
        return Some(Notice::with(
            format!("{}.", microphone_advice(ctx.mic_switch)),
            OPEN_MICROPHONE_SETTINGS,
            WindowCommand::OpenMicrophoneSettings,
        ));
    }
    let models = &ctx.models;
    if let Some(progress) = model_progress(ModelRole::Speech, models.speech) {
        return Some(Notice::with(
            progress,
            MODEL_CANCEL_DOWNLOAD,
            WindowCommand::CancelDownload(ModelRole::Speech),
        ));
    }
    let download = WindowCommand::Download(ModelRole::Speech);
    match models.speech {
        ModelState::Missing(Some(problem @ Problem::DoesNotLoad)) => Some(Notice::with(
            problem_line(problem),
            model_speech_download_again(models.speech_bytes),
            download,
        )),
        ModelState::Missing(problem) => Some(Notice::with(
            problem.map_or_else(|| STATUS_NO_SPEECH_MODEL.to_owned(), problem_line),
            model_speech_download(models.speech_bytes),
            download,
        )),
        ModelState::NotChosen => Some(Notice::new(MODEL_NOT_CHOSEN)),
        _ => None,
    }
}

/// What the window asks of the thread that owns the tray and changes the settings.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowCommand {
    /// The person came back to the window: read what may have changed outside Onset.
    Refresh,
    Set(SettingChange),
    /// What the tray menu can do too.
    Run(TrayCommand),
    Download(ModelRole),
    CancelDownload(ModelRole),
    DownloadSpeaker,
    CancelSpeaker,
    OpenMicrophoneSettings,
    OpenLogFolder,
}
