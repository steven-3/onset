use crate::failure::FailureReason;
use crate::ids::ModelId;
use crate::ports::PermissionState;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticsProcess {
    App,
    #[default]
    Cli,
}

impl DiagnosticsProcess {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Cli => "cli",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyTimestampUnit {
    Nanoseconds,
    MachTicks,
    CallbackTime,
}

impl HotkeyTimestampUnit {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nanoseconds => "nanoseconds",
            Self::MachTicks => "mach_ticks",
            Self::CallbackTime => "callback_time",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyTapKind {
    ListenOnly,
    Active,
}

impl HotkeyTapKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ListenOnly => "listen_only",
            Self::Active => "active",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HotkeyState {
    #[default]
    NotStarted,
    Active {
        tap_kind: HotkeyTapKind,
    },
    Failed {
        reason: FailureReason,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HotkeyTapStats {
    pub tap_kind: Option<HotkeyTapKind>,
    pub received_event: bool,
    pub reenable_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyTapCheck {
    NotRunning,
    AlreadyEnabled,
    Reenabled { count: u64 },
    Recreated { tap_kind: HotkeyTapKind },
}

#[derive(Default, Clone)]
pub struct HotkeyTapHooks {
    pub on_first_event: Option<Arc<dyn Fn(HotkeyTapKind, HotkeyTimestampUnit) + Send + Sync>>,
    pub on_reenable: Option<Arc<dyn Fn(u64) + Send + Sync>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyArmState {
    WaitingForPermission,
    Armed,
    Paused,
    Suspended,
    Failed,
}

impl HotkeyArmState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WaitingForPermission => "waiting_for_permission",
            Self::Armed => "armed",
            Self::Paused => "paused",
            Self::Suspended => "suspended",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictationOutcome {
    Completed,
    Cancelled,
    Empty,
    Failed,
}

impl DictationOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Empty => "empty",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LastDelivery {
    Pasted,
    Clipboard {
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<FailureReason>,
    },
    Failed {
        reason: FailureReason,
    },
    None,
}

impl LastDelivery {
    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::Pasted => "pasted",
            Self::Clipboard { .. } => "clipboard",
            Self::Failed { .. } => "failed",
            Self::None => "none",
        }
    }

    pub fn reason(&self) -> Option<&FailureReason> {
        match self {
            Self::Clipboard { reason } => reason.as_ref(),
            Self::Failed { reason } => Some(reason),
            Self::Pasted | Self::None => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastDictation {
    pub at_ms: u64,
    pub outcome: DictationOutcome,
    pub audio_ms: u32,
    pub stt_ms: Option<u32>,
    pub polish_ms: Option<u32>,
    pub deliver_ms: Option<u32>,
    pub release_to_insert_ms: Option<u32>,
    pub char_count: u32,
    pub delivery: LastDelivery,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_reason: Option<FailureReason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessSnapshot {
    pub microphone: PermissionState,
    pub accessibility_trusted: bool,
    pub listen_event_access: bool,
    pub post_event_access: bool,
    pub secure_keyboard_input: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsSnapshot {
    #[serde(default)]
    pub process: DiagnosticsProcess,
    pub microphone: PermissionState,
    pub accessibility_trusted: bool,
    pub listen_event_access: bool,
    pub post_event_access: bool,
    pub secure_keyboard_input: bool,
    pub hotkey: HotkeyState,
    pub tap_received_event: bool,
    pub tap_reenable_count: u64,
    pub speech_model: Option<ModelId>,
    pub speech_model_loaded: bool,
    pub last_dictation: Option<LastDictation>,
}

impl DiagnosticsSnapshot {
    #[allow(clippy::too_many_arguments)]
    pub fn from_readiness(
        process: DiagnosticsProcess,
        readiness: ReadinessSnapshot,
        hotkey: HotkeyState,
        tap_received_event: bool,
        tap_reenable_count: u64,
        speech_model: Option<ModelId>,
        speech_model_loaded: bool,
        last_dictation: Option<LastDictation>,
    ) -> Self {
        Self {
            process,
            microphone: readiness.microphone,
            accessibility_trusted: readiness.accessibility_trusted,
            listen_event_access: readiness.listen_event_access,
            post_event_access: readiness.post_event_access,
            secure_keyboard_input: readiness.secure_keyboard_input,
            hotkey,
            tap_received_event,
            tap_reenable_count,
            speech_model,
            speech_model_loaded,
            last_dictation,
        }
    }
}
