use crate::types::FfiPermissionState;
use inflect_core::{
    DiagnosticsProcess, DiagnosticsSnapshot, DictationOutcome, FailureKind, FailureReason,
    HotkeyArmState, HotkeyState, HotkeyTapKind, LastDelivery, LastDictation,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDiagnosticsProcess {
    App,
    Cli,
}

impl From<DiagnosticsProcess> for FfiDiagnosticsProcess {
    fn from(value: DiagnosticsProcess) -> Self {
        match value {
            DiagnosticsProcess::App => Self::App,
            DiagnosticsProcess::Cli => Self::Cli,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFailureKind {
    Permission,
    NoModel,
    Audio,
    Stt,
    Llm,
    Delivery,
    Io,
    Network,
    NotImplemented,
    Other,
}

impl From<FailureKind> for FfiFailureKind {
    fn from(value: FailureKind) -> Self {
        match value {
            FailureKind::Permission => Self::Permission,
            FailureKind::NoModel => Self::NoModel,
            FailureKind::Audio => Self::Audio,
            FailureKind::Stt => Self::Stt,
            FailureKind::Llm => Self::Llm,
            FailureKind::Delivery => Self::Delivery,
            FailureKind::Io => Self::Io,
            FailureKind::Network => Self::Network,
            FailureKind::NotImplemented => Self::NotImplemented,
            FailureKind::Other => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiFailureReason {
    pub kind: FfiFailureKind,
    pub detail: String,
}

impl From<FailureReason> for FfiFailureReason {
    fn from(value: FailureReason) -> Self {
        Self {
            kind: value.kind().into(),
            detail: value.detail().to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHotkeyTapKind {
    ListenOnly,
    Active,
}

impl From<HotkeyTapKind> for FfiHotkeyTapKind {
    fn from(value: HotkeyTapKind) -> Self {
        match value {
            HotkeyTapKind::ListenOnly => Self::ListenOnly,
            HotkeyTapKind::Active => Self::Active,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHotkeyState {
    NotStarted,
    Active { tap_kind: FfiHotkeyTapKind },
    Failed { reason: FfiFailureReason },
}

impl From<HotkeyState> for FfiHotkeyState {
    fn from(value: HotkeyState) -> Self {
        match value {
            HotkeyState::NotStarted => Self::NotStarted,
            HotkeyState::Active { tap_kind } => Self::Active {
                tap_kind: tap_kind.into(),
            },
            HotkeyState::Failed { reason } => Self::Failed {
                reason: reason.into(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHotkeyArmState {
    WaitingForPermission,
    Armed,
    Paused,
    Suspended,
    Failed,
}

impl From<FfiHotkeyArmState> for HotkeyArmState {
    fn from(value: FfiHotkeyArmState) -> Self {
        match value {
            FfiHotkeyArmState::WaitingForPermission => Self::WaitingForPermission,
            FfiHotkeyArmState::Armed => Self::Armed,
            FfiHotkeyArmState::Paused => Self::Paused,
            FfiHotkeyArmState::Suspended => Self::Suspended,
            FfiHotkeyArmState::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDictationOutcome {
    Completed,
    Cancelled,
    Empty,
    Failed,
}

impl From<DictationOutcome> for FfiDictationOutcome {
    fn from(value: DictationOutcome) -> Self {
        match value {
            DictationOutcome::Completed => Self::Completed,
            DictationOutcome::Cancelled => Self::Cancelled,
            DictationOutcome::Empty => Self::Empty,
            DictationOutcome::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiLastDelivery {
    Pasted,
    Clipboard { reason: Option<FfiFailureReason> },
    Failed { reason: FfiFailureReason },
    None,
}

impl From<LastDelivery> for FfiLastDelivery {
    fn from(value: LastDelivery) -> Self {
        match value {
            LastDelivery::Pasted => Self::Pasted,
            LastDelivery::Clipboard { reason } => Self::Clipboard {
                reason: reason.map(Into::into),
            },
            LastDelivery::Failed { reason } => Self::Failed {
                reason: reason.into(),
            },
            LastDelivery::None => Self::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLastDictation {
    pub at_ms: u64,
    pub outcome: FfiDictationOutcome,
    pub audio_ms: u32,
    pub stt_ms: Option<u32>,
    pub polish_ms: Option<u32>,
    pub deliver_ms: Option<u32>,
    pub release_to_insert_ms: Option<u32>,
    pub char_count: u32,
    pub delivery: FfiLastDelivery,
    pub error_reason: Option<FfiFailureReason>,
}

impl From<LastDictation> for FfiLastDictation {
    fn from(value: LastDictation) -> Self {
        Self {
            at_ms: value.at_ms,
            outcome: value.outcome.into(),
            audio_ms: value.audio_ms,
            stt_ms: value.stt_ms,
            polish_ms: value.polish_ms,
            deliver_ms: value.deliver_ms,
            release_to_insert_ms: value.release_to_insert_ms,
            char_count: value.char_count,
            delivery: value.delivery.into(),
            error_reason: value.error_reason.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiagnosticsSnapshot {
    pub process: FfiDiagnosticsProcess,
    pub microphone: FfiPermissionState,
    pub accessibility_trusted: bool,
    pub listen_event_access: bool,
    pub post_event_access: bool,
    pub secure_keyboard_input: bool,
    pub hotkey: FfiHotkeyState,
    pub tap_received_event: bool,
    pub tap_reenable_count: u64,
    pub speech_model: Option<String>,
    pub speech_model_loaded: bool,
    pub last_dictation: Option<FfiLastDictation>,
}

impl From<DiagnosticsSnapshot> for FfiDiagnosticsSnapshot {
    fn from(value: DiagnosticsSnapshot) -> Self {
        Self {
            process: value.process.into(),
            microphone: value.microphone.into(),
            accessibility_trusted: value.accessibility_trusted,
            listen_event_access: value.listen_event_access,
            post_event_access: value.post_event_access,
            secure_keyboard_input: value.secure_keyboard_input,
            hotkey: value.hotkey.into(),
            tap_received_event: value.tap_received_event,
            tap_reenable_count: value.tap_reenable_count,
            speech_model: value.speech_model.map(|id| id.to_string()),
            speech_model_loaded: value.speech_model_loaded,
            last_dictation: value.last_dictation.map(Into::into),
        }
    }
}
