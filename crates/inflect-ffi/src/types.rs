use inflect_core::{
    Activation, AppContext, AppStyles, AppliedStyle, AudioDevice, AudioLevel, BuildChannel,
    BuildInfo, DownloadPhase, DownloadProgress, EngineStatus, HelperServer, HelperSettings,
    HelperTimer, HelperTold, HelperTool, HistoryEntry, HistoryId, HistoryPolicy, HistoryStatus,
    HotkeyBinding, InflectError, InstalledModel, LanguageMenu, LearnedWord, Mode, ModeId, ModeKind,
    ModePick, ModelBenchmarks, ModelCapabilities, ModelId, ModelKind, ModelSource, ModelSpec,
    Modifier, NotPastedReason, PasteBehavior, PasteLast, PermissionKind, PermissionState,
    PolishBackend, ProviderConfig, ProviderId, ProviderKind, ProviderPreset, ProviderProtocol,
    RecordingTrigger, SecretRef, SettingChoice, SettingDescriptor, SettingGroup, SettingKind,
    SettingListSource, SettingPlatform, SettingValue, Settings, Style, StyleChoice, StyleRule,
    Timings, UpdateChannel, UpdateSettings, VocabEntry, VocabId, VocabSource, WarmPolicy, copy,
};
use inflect_engine::{
    ChatGptState, ChatGptStatus, ConnectionVerdict, DiskUsage, HistoryQuery, HuggingFaceCandidate,
    HuggingFaceRepo, HuggingFaceSearchResult, ModelList, PolishRun, UpdateStep,
};
use inflect_update::{
    Asset as UpdateAsset, AvailableUpdate, CheckOutcome, StagedUpdate, UpdateError,
};
use std::path::PathBuf;
use thiserror::Error;

/// Declares the app's copy of an engine type whose variants or fields have the same names, and
/// writes the conversions: `sent` to the app, `received` from it, or `both`. A field that differs
/// converts by its own `From`.
macro_rules! mirror {
    ($way:ident $core:ident:
        $(#[$meta:meta])*
        pub enum $ffi:ident {
            $($variant:ident $({ $($field:ident: $ty:ty),* $(,)? })?),* $(,)?
        }
    ) => {
        $(#[$meta])*
        pub enum $ffi {
            $($variant $({ $($field: $ty),* })?),*
        }
        mirror!(@$way enum $core $ffi { $($variant $({ $($field),* })?),* });
    };
    ($way:ident $core:ident:
        $(#[$meta:meta])*
        pub struct $ffi:ident {
            $($(#[$about:meta])* pub $field:ident: $ty:ty),* $(,)?
        }
    ) => {
        $(#[$meta])*
        pub struct $ffi {
            $($(#[$about])* pub $field: $ty),*
        }
        mirror!(@$way struct $core $ffi { $($field),* });
    };
    (@both $shape:ident $core:ident $ffi:ident $body:tt) => {
        mirror!(@from $shape $core $ffi $body);
        mirror!(@from $shape $ffi $core $body);
    };
    (@sent $shape:ident $core:ident $ffi:ident $body:tt) => {
        mirror!(@from $shape $core $ffi $body);
    };
    (@received $shape:ident $core:ident $ffi:ident $body:tt) => {
        mirror!(@from $shape $ffi $core $body);
    };
    (@from enum $from:ident $to:ident { $($variant:ident $({ $($field:ident),* })?),* }) => {
        impl From<$from> for $to {
            fn from(value: $from) -> Self {
                match value {
                    $($from::$variant $({ $($field),* })? => {
                        Self::$variant $({ $($field: $field.into()),* })?
                    })*
                }
            }
        }
    };
    (@from struct $from:ident $to:ident { $($field:ident),* }) => {
        impl From<$from> for $to {
            fn from(value: $from) -> Self {
                Self { $($field: value.$field.into()),* }
            }
        }
    };
}

mirror! { both PermissionKind:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiPermissionKind {
        Microphone,
        Accessibility,
        InputMonitoring,
    }
}

mirror! { sent PermissionState:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiPermissionState {
        Granted,
        Denied,
        NotDetermined,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error, uniffi::Error)]
pub enum FfiError {
    #[error("missing permission: {kind:?}")]
    Permission { kind: FfiPermissionKind },
    #[error("no speech model configured or installed")]
    NoModel,
    #[error("audio error: {message}")]
    Audio { message: String },
    #[error("speech-to-text error: {message}")]
    Stt { message: String },
    #[error("language model error: {message}")]
    Llm { message: String },
    #[error("delivery error: {message}")]
    Deliver { message: String },
    #[error("i/o error: {message}")]
    Io { message: String },
    #[error("network error: {message}")]
    Network { message: String },
    #[error("not implemented: {message}")]
    NotImplemented { message: String },
    #[error("internal error: {message}")]
    Internal { message: String },
}

impl From<InflectError> for FfiError {
    fn from(err: InflectError) -> Self {
        match err {
            InflectError::Permission(kind) => Self::Permission { kind: kind.into() },
            InflectError::NoModel => Self::NoModel,
            InflectError::Audio(message) => Self::Audio { message },
            InflectError::Stt(message) => Self::Stt { message },
            InflectError::Llm(message) => Self::Llm { message },
            InflectError::Deliver(message) => Self::Deliver { message },
            InflectError::Io(message) => Self::Io { message },
            InflectError::Network(message) => Self::Network { message },
            InflectError::NotImplemented(message) => Self::NotImplemented { message },
        }
    }
}

impl From<UpdateError> for FfiError {
    fn from(err: UpdateError) -> Self {
        Self::Network {
            message: err.reason().to_owned(),
        }
    }
}

mirror! { both UpdateChannel:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiUpdateChannel {
        Stable,
        Nightly,
    }
}

mirror! { sent BuildChannel:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiBuildChannel {
        Stable,
        Nightly,
        Dev,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiBuildInfo {
    pub version: String,
    pub build: u64,
    pub channel: FfiBuildChannel,
    pub is_dev: bool,
}

impl From<BuildInfo> for FfiBuildInfo {
    fn from(value: BuildInfo) -> Self {
        Self {
            version: value.version.to_owned(),
            build: value.build,
            channel: value.channel.into(),
            is_dev: value.is_dev(),
        }
    }
}

mirror! { both UpdateSettings:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
    pub struct FfiUpdateSettings {
        pub channel: FfiUpdateChannel,
        pub auto_check: bool,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAvailableUpdate {
    pub channel: FfiUpdateChannel,
    pub version: String,
    pub build: u64,
    pub commit: String,
    pub published: String,
    pub notes_url: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub asset_sha256: String,
    pub asset_filename: String,
}

impl From<AvailableUpdate> for FfiAvailableUpdate {
    fn from(value: AvailableUpdate) -> Self {
        Self {
            channel: value.channel.into(),
            version: value.version,
            build: value.build,
            commit: value.commit,
            published: value.published,
            notes_url: value.notes_url,
            asset_url: value.asset.url,
            asset_size: value.asset.size,
            asset_sha256: value.asset.sha256,
            asset_filename: value.asset_filename,
        }
    }
}

impl From<FfiAvailableUpdate> for AvailableUpdate {
    fn from(value: FfiAvailableUpdate) -> Self {
        Self {
            channel: value.channel.into(),
            version: value.version,
            build: value.build,
            commit: value.commit,
            published: value.published,
            notes_url: value.notes_url,
            asset: UpdateAsset {
                url: value.asset_url,
                size: value.asset_size,
                sha256: value.asset_sha256,
            },
            asset_filename: value.asset_filename,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiUpdateCheckOutcome {
    UpToDate,
    NoAssetForPlatform {
        version: String,
        build: u64,
        notes_url: String,
    },
    UnsupportedSchema {
        schema: u32,
        releases_url: String,
    },
    Available {
        update: FfiAvailableUpdate,
    },
}

impl From<CheckOutcome> for FfiUpdateCheckOutcome {
    fn from(value: CheckOutcome) -> Self {
        match value {
            CheckOutcome::UpToDate => Self::UpToDate,
            CheckOutcome::NoAssetForPlatform {
                version,
                build,
                notes_url,
            } => Self::NoAssetForPlatform {
                version,
                build,
                notes_url,
            },
            CheckOutcome::UnsupportedSchema {
                schema,
                releases_url,
            } => Self::UnsupportedSchema {
                schema,
                releases_url,
            },
            CheckOutcome::Available(update) => Self::Available {
                update: update.into(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiStagedUpdate {
    pub channel: FfiUpdateChannel,
    pub version: String,
    pub build: u64,
    pub commit: String,
    pub notes_url: String,
    pub asset_path: String,
    pub size: u64,
    pub sha256: String,
}

impl From<StagedUpdate> for FfiStagedUpdate {
    fn from(value: StagedUpdate) -> Self {
        Self {
            channel: value.channel.into(),
            version: value.version,
            build: value.build,
            commit: value.commit,
            notes_url: value.notes_url,
            asset_path: value.asset_path.to_string_lossy().into_owned(),
            size: value.size,
            sha256: value.sha256,
        }
    }
}

impl From<FfiStagedUpdate> for StagedUpdate {
    fn from(value: FfiStagedUpdate) -> Self {
        Self {
            channel: value.channel.into(),
            version: value.version,
            build: value.build,
            commit: value.commit,
            notes_url: value.notes_url,
            asset_path: PathBuf::from(value.asset_path),
            size: value.size,
            sha256: value.sha256,
        }
    }
}

mirror! { both RecordingTrigger:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiRecordingTrigger {
        Hold,
        HandsFree,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiEngineStatus {
    NeedsPermission { kind: FfiPermissionKind },
    NoModel,
    LoadingModel { model_id: String },
    Ready,
    Recording { trigger: FfiRecordingTrigger },
    Transcribing,
    Polishing,
    Delivering,
}

impl From<EngineStatus> for FfiEngineStatus {
    fn from(value: EngineStatus) -> Self {
        match value {
            EngineStatus::NeedsPermission(kind) => Self::NeedsPermission { kind: kind.into() },
            EngineStatus::NoModel => Self::NoModel,
            EngineStatus::LoadingModel(id) => Self::LoadingModel { model_id: id.0 },
            EngineStatus::Ready => Self::Ready,
            EngineStatus::Recording { trigger } => Self::Recording {
                trigger: trigger.into(),
            },
            EngineStatus::Transcribing => Self::Transcribing,
            EngineStatus::Polishing => Self::Polishing,
            EngineStatus::Delivering => Self::Delivering,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAccess {
    pub microphone: FfiPermissionState,
    pub accessibility: FfiPermissionState,
    pub input_monitoring: FfiPermissionState,
    pub status: FfiEngineStatus,
}

mirror! { sent AudioLevel:
    #[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
    pub struct FfiAudioLevel {
        pub rms: f32,
        pub peak: f32,
    }
}

mirror! { sent AudioDevice:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiAudioDevice {
        pub id: String,
        pub name: String,
        pub is_default: bool,
    }
}

mirror! { both Modifier:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiModifier {
        Control,
        LeftControl,
        RightControl,
        Option,
        LeftOption,
        RightOption,
        Shift,
        LeftShift,
        RightShift,
        Command,
        LeftCommand,
        RightCommand,
        Fn,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHotkeyBinding {
    pub modifiers: Vec<FfiModifier>,
    pub key: Option<String>,
}

impl From<HotkeyBinding> for FfiHotkeyBinding {
    fn from(value: HotkeyBinding) -> Self {
        Self {
            modifiers: value.modifiers.into_iter().map(Into::into).collect(),
            key: value.key,
        }
    }
}

impl From<FfiHotkeyBinding> for HotkeyBinding {
    fn from(value: FfiHotkeyBinding) -> Self {
        Self {
            modifiers: value.modifiers.into_iter().map(Into::into).collect(),
            key: value.key,
        }
    }
}

mirror! { both Activation:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiActivation {
        Hold,
        Toggle,
        HoldAndDoubleTap,
    }
}

mirror! { both PasteBehavior:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
    pub struct FfiPasteBehavior {
        pub paste_at_cursor: bool,
        pub restore_clipboard: bool,
    }
}

mirror! { both PasteLast:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiPasteLast {
        pub enabled: bool,
        pub shortcut: FfiHotkeyBinding,
    }
}

mirror! { both WarmPolicy:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
    pub struct FfiWarmPolicy {
        pub unload_after_idle_secs: Option<u32>,
        pub preroll_ms: u32,
    }
}

mirror! { both HistoryPolicy:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHistoryPolicy {
        pub enabled: bool,
        pub max_entries: Option<u32>,
        pub retention_days: Option<u32>,
    }
}

mirror! { both ModeKind:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiModeKind {
        Raw,
        Clean,
        Professional,
        Custom { instructions: String },
        Casual,
        Prompt,
    }
}

mirror! { both Style:
    /// How a dictation is written for a kind of app.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiStyle {
        Professional,
        Casual,
        Prompt,
    }
}

mirror! { both StyleRule:
    /// One rule of the app styles table, as Settings lists it.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiStyleRule {
        /// A built-in rule's id, or the app's own for a rule the user added ("app:<bundle id>").
        pub id: String,
        pub name: String,
        pub style: FfiStyle,
        pub enabled: bool,
        /// Bundle ids (Mac), AppUserModelIDs or exe names (Windows). A trailing `*` matches any ending.
        pub apps: Vec<String>,
        /// Pages in a browser, by the name that ends the page title. Built-in rules only.
        pub sites: Vec<String>,
        /// A built-in rule can be restyled and turned off, not removed; its apps come from the table.
        pub built_in: bool,
    }
}

/// App styles in Settings: the switch and every rule, built-in ones included. Saving them keeps
/// only what differs from the built-in table.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAppStyles {
    pub enabled: bool,
    pub rules: Vec<FfiStyleRule>,
}

impl From<AppStyles> for FfiAppStyles {
    fn from(value: AppStyles) -> Self {
        Self {
            enabled: value.enabled,
            rules: value.rules().into_iter().map(Into::into).collect(),
        }
    }
}

impl From<FfiAppStyles> for AppStyles {
    fn from(value: FfiAppStyles) -> Self {
        let rules: Vec<StyleRule> = value.rules.into_iter().map(Into::into).collect();
        AppStyles::with_rules(value.enabled, &rules)
    }
}

/// The style a rule chose for a dictation.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAppliedStyle {
    pub style: FfiStyle,
    pub rule_id: String,
    /// The words went to another app or page than the rule named, so the selected mode's text
    /// went out instead of this style's.
    pub app_changed: bool,
}

impl From<AppliedStyle> for FfiAppliedStyle {
    fn from(value: AppliedStyle) -> Self {
        Self {
            style: value.style.into(),
            rule_id: value.rule,
            app_changed: value.app_changed,
        }
    }
}

mirror! { both LearnedWord:
    /// What Onset learned from a correction in the text field, and what Undo takes back.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiLearnedWord {
        pub entry_id: String,
        pub term: String,
        pub heard: String,
        /// The word is new in Vocabulary. Otherwise only `heard` was added to it.
        pub created: bool,
    }
}

/// What the user picked in a list of modes: Auto, or one mode for every app.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiModePick {
    Auto,
    Mode { id: String },
}

impl From<ModePick> for FfiModePick {
    fn from(value: ModePick) -> Self {
        match value {
            ModePick::Auto => Self::Auto,
            ModePick::Mode(id) => Self::Mode { id: id.0 },
        }
    }
}

impl From<FfiModePick> for ModePick {
    fn from(value: FfiModePick) -> Self {
        match value {
            FfiModePick::Auto => Self::Auto,
            FfiModePick::Mode { id } => Self::Mode(ModeId::new(id)),
        }
    }
}

/// Sent once per dictation on Auto, shortly after the key goes down.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiStyleChoice {
    /// The app the words go to, when it could be read.
    pub app_name: Option<String>,
    /// The style a rule chose; `None` when the selected mode applies.
    pub style: Option<FfiAppliedStyle>,
    /// The mode the dictation is written in: "professional", "casual", "prompt", or the selected
    /// mode's id.
    pub mode_id: String,
}

impl From<StyleChoice> for FfiStyleChoice {
    fn from(value: StyleChoice) -> Self {
        Self {
            app_name: value.app_name,
            style: value.style.map(Into::into),
            mode_id: value.mode.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPolishBackend {
    Rules,
    Llm { provider_id: String },
}

impl From<PolishBackend> for FfiPolishBackend {
    fn from(value: PolishBackend) -> Self {
        match value {
            PolishBackend::Rules => Self::Rules,
            PolishBackend::Llm(id) => Self::Llm { provider_id: id.0 },
        }
    }
}

impl From<FfiPolishBackend> for PolishBackend {
    fn from(value: FfiPolishBackend) -> Self {
        match value {
            FfiPolishBackend::Rules => Self::Rules,
            FfiPolishBackend::Llm { provider_id } => Self::Llm(ProviderId::new(provider_id)),
        }
    }
}

mirror! { both Mode:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiMode {
        pub id: String,
        pub name: String,
        pub kind: FfiModeKind,
        pub polish: FfiPolishBackend,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProviderKind {
    LocalLlama {
        model_id: String,
    },
    OpenAiCompatible {
        base_url: String,
        model: String,
        key_ref: Option<String>,
    },
    Anthropic {
        model: String,
        key_ref: String,
    },
    Gemini {
        model: String,
        key_ref: String,
    },
    ChatGpt {
        model: String,
        key_ref: String,
    },
}

impl From<ProviderKind> for FfiProviderKind {
    fn from(value: ProviderKind) -> Self {
        match value {
            ProviderKind::LocalLlama { model } => Self::LocalLlama { model_id: model.0 },
            ProviderKind::OpenAiCompatible {
                base_url,
                model,
                key,
            } => Self::OpenAiCompatible {
                base_url,
                model,
                key_ref: key.map(|k| k.0),
            },
            ProviderKind::Anthropic { model, key } => Self::Anthropic {
                model,
                key_ref: key.0,
            },
            ProviderKind::Gemini { model, key } => Self::Gemini {
                model,
                key_ref: key.0,
            },
            ProviderKind::ChatGpt { model, key } => Self::ChatGpt {
                model,
                key_ref: key.0,
            },
        }
    }
}

impl From<FfiProviderKind> for ProviderKind {
    fn from(value: FfiProviderKind) -> Self {
        match value {
            FfiProviderKind::LocalLlama { model_id } => Self::LocalLlama {
                model: ModelId::new(model_id),
            },
            FfiProviderKind::OpenAiCompatible {
                base_url,
                model,
                key_ref,
            } => Self::OpenAiCompatible {
                base_url,
                model,
                key: key_ref.map(SecretRef::new),
            },
            FfiProviderKind::Anthropic { model, key_ref } => Self::Anthropic {
                model,
                key: SecretRef::new(key_ref),
            },
            FfiProviderKind::Gemini { model, key_ref } => Self::Gemini {
                model,
                key: SecretRef::new(key_ref),
            },
            FfiProviderKind::ChatGpt { model, key_ref } => Self::ChatGpt {
                model,
                key: SecretRef::new(key_ref),
            },
        }
    }
}

mirror! { both ProviderConfig:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiProviderConfig {
        pub id: String,
        pub name: String,
        pub kind: FfiProviderKind,
    }
}

mirror! { sent ProviderProtocol:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiProviderProtocol {
        OpenAiCompatible,
        Anthropic,
        Gemini,
        ChatGpt,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiProviderPreset {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub default_model: String,
    pub requires_api_key: bool,
    pub protocol: FfiProviderProtocol,
}

impl From<&ProviderPreset> for FfiProviderPreset {
    fn from(value: &ProviderPreset) -> Self {
        Self {
            id: value.id.to_owned(),
            name: value.name.to_owned(),
            base_url: value.base_url.to_owned(),
            default_model: value.default_model.to_owned(),
            requires_api_key: value.requires_api_key,
            protocol: value.protocol().into(),
        }
    }
}

mirror! { sent ConnectionVerdict:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiConnectionVerdict {
        Works,
        BadKey { detail: String },
        WrongModel { detail: String },
        Unreachable { detail: String },
        NotAvailable { detail: String },
    }
}

mirror! { sent ChatGptState:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiChatGptState {
        SignedOut,
        WaitingForBrowser,
        Connected { plan_use: bool },
        SignInAgain,
    }
}

mirror! { sent ChatGptStatus:
    #[derive(Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiChatGptStatus {
        pub state: FfiChatGptState,
        pub email: Option<String>,
        pub knows_account: bool,
        pub limit_reached: bool,
        pub problem: Option<String>,
    }
}

mirror! { both HelperServer:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperServer {
        pub server: String,
        pub name: String,
    }
}

mirror! { both HelperTool:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperTool {
        pub id: String,
        pub name: String,
        pub reach: String,
        pub key_name: Option<String>,
        pub is_on: bool,
        pub allowed: Vec<String>,
    }
}

mirror! { both HelperTold:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperTold {
        pub key: u64,
        pub at: u64,
        pub again: Option<u64>,
        pub own: bool,
    }
}

mirror! { both HelperTimer:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperTimer {
        pub id: u64,
        pub name: String,
        pub ends: u64,
        pub length_ms: u64,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHelperSettings {
    pub waiting: bool,
    pub finished: bool,
    pub failed: bool,
    pub servers: Vec<FfiHelperServer>,
    pub calendar: bool,
    pub events: bool,
    pub flights: bool,
    pub evening: bool,
    pub reminders: bool,
    pub due: bool,
    pub today: bool,
    pub brief: bool,
    pub told: Vec<FfiHelperTold>,
    pub timers: Vec<FfiHelperTimer>,
    pub talk: bool,
    pub talk_shortcut: FfiHotkeyBinding,
    /// The service that may answer questions.
    pub answers: Option<String>,
    pub read_threads: bool,
    pub write_threads: bool,
    pub read_window: bool,
    pub keep_talks: bool,
    pub serves: bool,
    pub serves_day: bool,
    /// The connected search. Only the engine changes it, with its key.
    pub web_search: Option<String>,
    /// The connected servers with tools. Only the engine changes them, with their keys.
    pub tools: Vec<FfiHelperTool>,
    pub weather_place: Option<String>,
}

impl From<HelperSettings> for FfiHelperSettings {
    fn from(value: HelperSettings) -> Self {
        Self {
            waiting: value.waiting,
            finished: value.finished,
            failed: value.failed,
            servers: value.servers.into_iter().map(Into::into).collect(),
            calendar: value.calendar,
            events: value.events,
            flights: value.flights,
            evening: value.evening,
            reminders: value.reminders,
            due: value.due,
            today: value.today,
            brief: value.brief,
            told: value.told.into_iter().map(Into::into).collect(),
            timers: value.timers.into_iter().map(Into::into).collect(),
            talk: value.talk,
            talk_shortcut: value.talk_shortcut.into(),
            answers: value.answers.map(|id| id.as_str().to_owned()),
            read_threads: value.read_threads,
            write_threads: value.write_threads,
            read_window: value.read_window,
            keep_talks: value.keep_talks,
            serves: value.serves,
            serves_day: value.serves_day,
            web_search: value.web_search,
            tools: value.tools.into_iter().map(Into::into).collect(),
            weather_place: value.weather_place,
        }
    }
}

impl From<FfiHelperSettings> for HelperSettings {
    fn from(value: FfiHelperSettings) -> Self {
        Self {
            waiting: value.waiting,
            finished: value.finished,
            failed: value.failed,
            servers: value.servers.into_iter().map(Into::into).collect(),
            calendar: value.calendar,
            events: value.events,
            flights: value.flights,
            evening: value.evening,
            reminders: value.reminders,
            due: value.due,
            today: value.today,
            brief: value.brief,
            told: value.told.into_iter().map(Into::into).collect(),
            timers: value.timers.into_iter().map(Into::into).collect(),
            talk: value.talk,
            talk_shortcut: value.talk_shortcut.into(),
            answers: value.answers.map(ProviderId::new),
            read_threads: value.read_threads,
            write_threads: value.write_threads,
            read_window: value.read_window,
            keep_talks: value.keep_talks,
            serves: value.serves,
            serves_day: value.serves_day,
            web_search: value.web_search,
            tools: value.tools.into_iter().map(Into::into).collect(),
            weather_place: value.weather_place,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSettings {
    pub hotkey: FfiHotkeyBinding,
    pub activation: FfiActivation,
    pub mic_device: Option<String>,
    pub speech_model: Option<String>,
    pub spoken_language: Option<String>,
    pub mode: String,
    pub mode_for_other_apps: Option<String>,
    pub modes: Vec<FfiMode>,
    pub providers: Vec<FfiProviderConfig>,
    pub paste: FfiPasteBehavior,
    pub paste_last: FfiPasteLast,
    pub warm: FfiWarmPolicy,
    pub history: FfiHistoryPolicy,
    pub llm_timeout_ms: u32,
    pub sounds: bool,
    pub launch_at_login: bool,
    pub learn_from_edits: bool,
    pub smart_formatting: bool,
    pub read_screen: bool,
    pub app_styles: FfiAppStyles,
    pub live_words: bool,
    pub fix_slips: Option<String>,
    pub own_voice: bool,
    pub updates: FfiUpdateSettings,
    pub helper: FfiHelperSettings,
}

impl From<Settings> for FfiSettings {
    fn from(value: Settings) -> Self {
        Self {
            hotkey: value.hotkey.into(),
            activation: value.activation.into(),
            mic_device: value.mic_device,
            speech_model: value.speech_model.map(|m| m.0),
            spoken_language: value.spoken_language,
            mode: value.mode.0,
            mode_for_other_apps: value.mode_for_other_apps.map(|id| id.0),
            modes: value.modes.into_iter().map(Into::into).collect(),
            providers: value.providers.into_iter().map(Into::into).collect(),
            paste: value.paste.into(),
            paste_last: value.paste_last.into(),
            warm: value.warm.into(),
            history: value.history.into(),
            llm_timeout_ms: value.llm_timeout_ms,
            sounds: value.sounds,
            launch_at_login: value.launch_at_login,
            learn_from_edits: value.learn_from_edits,
            smart_formatting: value.smart_formatting,
            read_screen: value.read_screen,
            app_styles: value.app_styles.into(),
            live_words: value.live_words,
            fix_slips: value.fix_slips.map(|id| id.0),
            own_voice: value.own_voice,
            updates: value.updates.into(),
            helper: value.helper.into(),
        }
    }
}

impl From<FfiSettings> for Settings {
    fn from(value: FfiSettings) -> Self {
        Self {
            hotkey: value.hotkey.into(),
            activation: value.activation.into(),
            mic_device: value.mic_device,
            speech_model: value.speech_model.map(ModelId::new),
            spoken_language: value.spoken_language,
            mode: ModeId::new(value.mode),
            mode_for_other_apps: value.mode_for_other_apps.map(ModeId::new),
            modes: value.modes.into_iter().map(Into::into).collect(),
            providers: value.providers.into_iter().map(Into::into).collect(),
            paste: value.paste.into(),
            paste_last: value.paste_last.into(),
            warm: value.warm.into(),
            history: value.history.into(),
            llm_timeout_ms: value.llm_timeout_ms,
            sounds: value.sounds,
            launch_at_login: value.launch_at_login,
            learn_from_edits: value.learn_from_edits,
            smart_formatting: value.smart_formatting,
            read_screen: value.read_screen,
            app_styles: value.app_styles.into(),
            live_words: value.live_words,
            fix_slips: value.fix_slips.map(ProviderId::new),
            own_voice: value.own_voice,
            updates: value.updates.into(),
            helper: value.helper.into(),
        }
    }
}

mirror! { both VocabSource:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiVocabSource {
        Manual,
        Learned,
    }
}

mirror! { sent VocabEntry:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiVocabEntry {
        pub id: String,
        pub term: String,
        pub heard_as: Vec<String>,
        pub source: FfiVocabSource,
        pub enabled: bool,
        pub hits: u32,
    }
}

impl From<FfiVocabEntry> for VocabEntry {
    fn from(value: FfiVocabEntry) -> Self {
        Self {
            id: VocabId::new(value.id),
            term: value.term,
            heard_as: value.heard_as,
            source: value.source.into(),
            enabled: value.enabled,
            hits: value.hits,
            // The engine keeps its own (`update_vocab`).
            in_names: Vec::new(),
        }
    }
}

mirror! { sent AppContext:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiAppContext {
        pub bundle_id: Option<String>,
        pub app_name: String,
        pub window_title: Option<String>,
        pub is_secure_field: bool,
    }
}

/// Without the page of a browser, which never leaves the engine.
impl From<FfiAppContext> for AppContext {
    fn from(value: FfiAppContext) -> Self {
        Self {
            bundle_id: value.bundle_id,
            app_name: value.app_name,
            window_title: value.window_title,
            is_secure_field: value.is_secure_field,
            secret: None,
            page: None,
        }
    }
}

mirror! { sent Timings:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
    pub struct FfiTimings {
        pub key_down_to_first_sample_ms: Option<u32>,
        pub stt_ms: Option<u32>,
        pub polish_ms: Option<u32>,
        pub deliver_ms: Option<u32>,
        pub release_to_insert_ms: Option<u32>,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHistoryEntry {
    pub id: String,
    pub created_at: u64,
    pub raw_text: String,
    pub final_text: String,
    pub mode_id: String,
    pub model_id: String,
    pub app: Option<FfiAppContext>,
    pub audio_ms: u32,
    pub timings: FfiTimings,
    pub status: FfiHistoryStatus,
    /// A password field was focused at some point of the dictation. The menu hides its words.
    pub sensitive: bool,
    /// The app that kept typing private when the words were not pasted. `None` when the field
    /// itself takes passwords.
    pub blocked_by: Option<String>,
    /// The style an app rule chose. `mode_id` is then that style's mode. `None` when the
    /// selected mode applied.
    pub style: Option<FfiAppliedStyle>,
    /// How the language model's rewrite went, in words for the user. `None` when the mode asks
    /// for none.
    pub rewrite: Option<String>,
}

/// Whether the text reached the app the user dictated into, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHistoryStatus {
    Delivered,
    NotPasted { reason: FfiNotPastedReason },
    Cancelled,
}

mirror! { both NotPastedReason:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiNotPastedReason {
        DeliveryFailed,
        SecureField,
    }
}

impl From<HistoryStatus> for FfiHistoryStatus {
    fn from(value: HistoryStatus) -> Self {
        match value {
            HistoryStatus::Delivered => Self::Delivered,
            HistoryStatus::NotPasted(reason) => Self::NotPasted {
                reason: reason.into(),
            },
            HistoryStatus::Cancelled => Self::Cancelled,
        }
    }
}

impl From<HistoryEntry> for FfiHistoryEntry {
    fn from(value: HistoryEntry) -> Self {
        Self {
            id: value.id.0,
            created_at: value.created_at,
            raw_text: value.raw_text,
            final_text: value.final_text,
            mode_id: value.mode.0,
            model_id: value.model.0,
            app: value.app.map(Into::into),
            audio_ms: value.audio_ms,
            timings: value.timings.into(),
            status: value.status.into(),
            sensitive: value.sensitive,
            blocked_by: value.blocked_by,
            style: value.style.map(Into::into),
            rewrite: value.rewrite.as_ref().map(copy::rewrite_label),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct FfiHistoryQuery {
    pub search: Option<String>,
    pub mode_id: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    /// Only entries saved before this one: the page after a page that ended with it.
    pub before_id: Option<String>,
}

impl From<FfiHistoryQuery> for HistoryQuery {
    fn from(value: FfiHistoryQuery) -> Self {
        Self {
            search: value.search,
            mode: value.mode_id.map(ModeId::new),
            limit: value.limit,
            offset: value.offset,
            before: value.before_id.map(HistoryId::new),
        }
    }
}

mirror! { both ModelKind:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiModelKind {
        Speech,
        Llm,
        Speaker,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiModelSource {
    HuggingFace {
        repo: String,
        revision: String,
        filename: String,
    },
    Url {
        url: String,
    },
    LocalFile {
        path: String,
    },
}

impl From<ModelSource> for FfiModelSource {
    fn from(value: ModelSource) -> Self {
        match value {
            ModelSource::HuggingFace {
                repo,
                revision,
                filename,
            } => Self::HuggingFace {
                repo,
                revision,
                filename,
            },
            ModelSource::Url { url } => Self::Url { url },
            ModelSource::LocalFile { path } => Self::LocalFile {
                path: path.display().to_string(),
            },
        }
    }
}

impl From<FfiModelSource> for ModelSource {
    fn from(value: FfiModelSource) -> Self {
        match value {
            FfiModelSource::HuggingFace {
                repo,
                revision,
                filename,
            } => Self::HuggingFace {
                repo,
                revision,
                filename,
            },
            FfiModelSource::Url { url } => Self::Url { url },
            FfiModelSource::LocalFile { path } => Self::LocalFile {
                path: PathBuf::from(path),
            },
        }
    }
}

mirror! { both ModelCapabilities:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
    pub struct FfiModelCapabilities {
        pub vocabulary_hints: bool,
        pub word_timings: bool,
        pub streaming: bool,
    }
}

mirror! { both ModelBenchmarks:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiModelBenchmarks {
        pub label: Option<String>,
        pub word_errors: Option<u32>,
        pub reference_words: Option<u32>,
        pub median_infer_ms: Option<u32>,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiModelSpec {
    pub id: String,
    pub kind: FfiModelKind,
    pub name: String,
    pub source: FfiModelSource,
    pub sha256: Option<String>,
    pub size_bytes: u64,
    pub license: String,
    pub languages: Vec<String>,
    pub capabilities: FfiModelCapabilities,
    pub description: Option<String>,
    pub recommended: bool,
    pub benchmarks: Option<FfiModelBenchmarks>,
}

impl From<ModelSpec> for FfiModelSpec {
    fn from(value: ModelSpec) -> Self {
        Self {
            id: value.id.0,
            kind: value.kind.into(),
            name: value.name,
            source: value.source.into(),
            sha256: value.sha256,
            size_bytes: value.size_bytes,
            license: value.license,
            languages: value.languages,
            capabilities: value.capabilities.into(),
            description: value.description,
            recommended: value.recommended,
            benchmarks: value.benchmarks.map(Into::into),
        }
    }
}

impl From<FfiModelSpec> for ModelSpec {
    fn from(value: FfiModelSpec) -> Self {
        Self {
            id: ModelId::new(value.id),
            kind: value.kind.into(),
            name: value.name,
            source: value.source.into(),
            sha256: value.sha256,
            size_bytes: value.size_bytes,
            license: value.license,
            languages: value.languages,
            capabilities: value.capabilities.into(),
            description: value.description,
            recommended: value.recommended,
            benchmarks: value.benchmarks.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiInstalledModel {
    pub spec: FfiModelSpec,
    pub path: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub installed_at: u64,
}

impl From<InstalledModel> for FfiInstalledModel {
    fn from(value: InstalledModel) -> Self {
        Self {
            spec: value.spec.into(),
            path: value.path.display().to_string(),
            size_bytes: value.size_bytes,
            sha256: value.sha256,
            installed_at: value.installed_at,
        }
    }
}

impl From<FfiInstalledModel> for InstalledModel {
    fn from(value: FfiInstalledModel) -> Self {
        Self {
            spec: value.spec.into(),
            path: value.path.into(),
            size_bytes: value.size_bytes,
            sha256: value.sha256,
            installed_at: value.installed_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiModelList {
    pub catalog: Vec<FfiModelSpec>,
    pub installed: Vec<FfiInstalledModel>,
}

impl From<ModelList> for FfiModelList {
    fn from(value: ModelList) -> Self {
        Self {
            catalog: value.catalog.into_iter().map(Into::into).collect(),
            installed: value.installed.into_iter().map(Into::into).collect(),
        }
    }
}

mirror! { sent DownloadPhase:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiDownloadPhase {
        Resolving,
        Downloading,
        Verifying,
        Completed,
        Failed { message: String },
    }
}

mirror! { sent DownloadProgress:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiDownloadProgress {
        pub model_id: String,
        pub downloaded_bytes: u64,
        pub total_bytes: Option<u64>,
        pub phase: FfiDownloadPhase,
    }
}

mirror! { sent PolishRun:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiPolishRun {
        pub raw_text: String,
        pub final_text: String,
        pub mode_id: String,
        pub used_llm: bool,
        pub fallback_reason: Option<String>,
        pub rules_ms: u32,
        pub llm_ms: Option<u32>,
        pub total_ms: u32,
    }
}

mirror! { sent DiskUsage:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
    pub struct FfiDiskUsage {
        pub managed_bytes: u64,
        pub partial_bytes: u64,
        pub external_bytes: u64,
        pub models_dir_bytes: u64,
        pub total_bytes: u64,
    }
}

mirror! { both HuggingFaceCandidate:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHuggingFaceCandidate {
        pub repo: String,
        pub revision: String,
        pub filename: String,
        pub size_bytes: u64,
        pub sha256: Option<String>,
        pub download_url: String,
        pub license: String,
        pub languages: Vec<String>,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHuggingFaceRepo {
    pub repo: String,
    pub pinned_revision: String,
    pub license: String,
    pub languages: Vec<String>,
    pub pipeline_tag: Option<String>,
    pub library_name: Option<String>,
    pub candidates: Vec<FfiHuggingFaceCandidate>,
    pub selected: Option<FfiHuggingFaceCandidate>,
}

impl From<HuggingFaceRepo> for FfiHuggingFaceRepo {
    fn from(value: HuggingFaceRepo) -> Self {
        Self {
            repo: value.repo,
            pinned_revision: value.pinned_revision,
            license: value.license,
            languages: value.languages,
            pipeline_tag: value.pipeline_tag,
            library_name: value.library_name,
            candidates: value.candidates.into_iter().map(Into::into).collect(),
            selected: value.selected.map(Into::into),
        }
    }
}

mirror! { sent HuggingFaceSearchResult:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHuggingFaceSearchResult {
        pub repo: String,
        pub downloads: u64,
        pub likes: u64,
        pub pipeline_tag: Option<String>,
        pub license: Option<String>,
        pub gated: bool,
    }
}

mirror! { sent SettingPlatform:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiSettingPlatform {
        MacOs,
        Windows,
        Linux,
        Ios,
    }
}

mirror! { sent SettingGroup:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiSettingGroup {
        Dictation,
        AppStyles,
        TextInsertion,
        StartupAndSound,
        Updates,
        History,
        Memory,
        Helper,
        Agenda,
        Talk,
    }
}

mirror! { sent SettingListSource:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiSettingListSource {
        Microphones,
        SpeechModels,
        Languages,
        Modes,
        Services,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSettingChoice {
    pub id: String,
    pub label: String,
}

impl From<&SettingChoice> for FfiSettingChoice {
    fn from(value: &SettingChoice) -> Self {
        Self {
            id: value.id.to_owned(),
            label: value.label.to_owned(),
        }
    }
}

/// What the menu "Language" shows for one speech model.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLanguageMenu {
    pub choices: Vec<FfiSettingChoice>,
    pub current: String,
    pub note: Option<String>,
}

impl From<LanguageMenu> for FfiLanguageMenu {
    fn from(value: LanguageMenu) -> Self {
        let choice = |(id, label): (&str, &str)| FfiSettingChoice {
            id: id.to_owned(),
            label: label.to_owned(),
        };
        Self {
            choices: value.choices.into_iter().map(choice).collect(),
            current: value.current,
            note: value.note,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSettingKind {
    Switch,
    Choice {
        choices: Vec<FfiSettingChoice>,
    },
    Number {
        min: u32,
        max: u32,
        unit: String,
        nullable: bool,
        none_label: Option<String>,
        automatic_label: Option<String>,
    },
    Shortcut,
    PlatformList {
        source: FfiSettingListSource,
        nullable: bool,
    },
}

impl From<SettingKind> for FfiSettingKind {
    fn from(value: SettingKind) -> Self {
        match value {
            SettingKind::Switch => Self::Switch,
            SettingKind::Choice { choices } => Self::Choice {
                choices: choices.iter().map(Into::into).collect(),
            },
            SettingKind::Number {
                min,
                max,
                unit,
                nullable,
                none_label,
                automatic_label,
            } => Self::Number {
                min,
                max,
                unit: unit.to_owned(),
                nullable,
                none_label: none_label.map(str::to_owned),
                automatic_label: automatic_label.map(str::to_owned),
            },
            SettingKind::Shortcut => Self::Shortcut,
            SettingKind::PlatformList { source, nullable } => Self::PlatformList {
                source: source.into(),
                nullable,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSettingValue {
    Bool { value: bool },
    Choice { value: String },
    Number { value: Option<u32> },
    Shortcut { value: FfiHotkeyBinding },
    ListItem { value: Option<String> },
}

impl From<SettingValue> for FfiSettingValue {
    fn from(value: SettingValue) -> Self {
        match value {
            SettingValue::Bool(value) => Self::Bool { value },
            SettingValue::Choice(value) => Self::Choice { value },
            SettingValue::Number(value) => Self::Number { value },
            SettingValue::Shortcut(value) => Self::Shortcut {
                value: value.into(),
            },
            SettingValue::ListItem(value) => Self::ListItem { value },
        }
    }
}

impl From<FfiSettingValue> for SettingValue {
    fn from(value: FfiSettingValue) -> Self {
        match value {
            FfiSettingValue::Bool { value } => Self::Bool(value),
            FfiSettingValue::Choice { value } => Self::Choice(value),
            FfiSettingValue::Number { value } => Self::Number(value),
            FfiSettingValue::Shortcut { value } => Self::Shortcut(value.into()),
            FfiSettingValue::ListItem { value } => Self::ListItem(value),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSettingDescriptor {
    pub id: String,
    pub group: FfiSettingGroup,
    pub group_label: String,
    pub label: String,
    pub help: String,
    pub kind: FfiSettingKind,
    pub default_value: FfiSettingValue,
    pub platforms: Vec<FfiSettingPlatform>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSharedCopy {
    pub status_ready: String,
    pub status_paused: String,
    pub status_listening: String,
    pub status_listening_ellipsis: String,
    pub status_transcribing: String,
    pub status_rewriting: String,
    pub status_inserting: String,
    pub status_copying: String,
    pub status_no_speech_model: String,
    pub status_no_speech_model_selected: String,
    pub confirm_text_inserted: String,
    pub confirm_copied_to_clipboard: String,
    pub copy: String,
    pub history_status_not_pasted: String,
    pub mode_auto: String,
    pub mode_auto_about: String,
    pub auto_apps: String,
    pub auto_apps_show: String,
    pub auto_apps_hide: String,
    pub auto_other_apps: String,
    pub auto_as_other_apps: String,
    pub auto_add_app: String,
    pub auto_add_app_about: String,
    pub auto_choose_app: String,
    pub auto_no_apps: String,
    pub history_status_cancelled: String,
    pub history_off: String,
    pub history_empty_paste: String,
    pub history_empty_copy: String,
    pub undo: String,
    pub learn_needs_history: String,
    pub fix_slips_off: String,
    pub paste_last_record: String,
    pub fix_slips_connect: String,
    pub language_model_offer: String,
    pub language_model_without: String,
    pub language_model_keeps_text: String,
    pub models_speech: String,
    pub models_rewriting: String,
    pub models_services: String,
    pub fix_slips_on: String,
    pub fix_slips_paused: String,
    pub fix_slips_say: String,
    pub fix_slips_type: String,
    pub fix_slips_spoken: String,
    pub fix_slips_written: String,
    pub model_change: String,
    pub model_show_less: String,
    pub model_use: String,
    pub model_download: String,
    pub rewriting_times: String,
    pub model_in_use: String,
    pub model_delete: String,
    pub model_delete_about: String,
    pub service_settings: String,
    pub service_manage: String,
    pub service_setup: String,
    pub service_key_about: String,
    pub service_advanced: String,
    pub service_connect_one: String,
    pub service_connect_another: String,
    pub service_choose: String,
    pub service_connect: String,
    pub service_disconnect: String,
    pub service_disconnect_about: String,
    pub service_url: String,
    pub service_key: String,
    pub service_keep_key: String,
    pub service_model: String,
    pub service_needs_url: String,
    pub service_needs_key: String,
    pub service_needs_model: String,
    pub service_test: String,
    pub service_testing: String,
    pub service_test_name: String,
    pub service_test_about: String,
    pub service_test_save_first: String,
    pub service_test_passed: String,
    pub service_bad_key: String,
    pub service_wrong_model: String,
    pub service_unreachable: String,
    pub service_connected: String,
    pub chatgpt_plan_limits: String,
    pub service_not_available: String,
    pub chatgpt_continue: String,
    pub chatgpt_about: String,
    pub chatgpt_signed_out: String,
    pub browser_again: String,
    pub chatgpt_waiting: String,
    pub chatgpt_waiting_about: String,
    pub chatgpt_plan_off: String,
    pub chatgpt_plan_off_about: String,
    pub chatgpt_allow_plan: String,
    pub chatgpt_sign_in_again: String,
    pub chatgpt_sign_in_again_about: String,
    pub chatgpt_other_account: String,
    pub chatgpt_manage_usage: String,
    pub chatgpt_usage_page: String,
    pub chatgpt_limit: String,
    pub chatgpt_limit_about: String,
    pub chatgpt_slips_cost: String,
    pub chatgpt_test_about: String,
    pub chatgpt_not_revoked: String,
    pub mic_not_connected: String,
    pub update_ready: String,
    pub update_now: String,
    pub update_restart: String,
    pub update_open_releases: String,
    pub update_dictation_unsaved: String,
    pub update_current: String,
    pub update_stuck: String,
    pub update_goes_on: String,
    pub update_restarts: String,
    pub update_later: String,
    pub update_close: String,
    pub helper_waits: String,
    pub helper_open: String,
    pub helper_show: String,
    pub helper_later: String,
    pub helper_waiting: String,
    pub helper_about: String,
    pub helper_connect: String,
    pub helper_connect_title: String,
    pub helper_connect_another: String,
    pub helper_open_app: String,
    pub helper_address: String,
    pub helper_address_example: String,
    pub tool_asks: String,
    pub search_key_about: String,
    pub search_get_key: String,
    pub search_key_page: String,
    pub search_test_about: String,
    pub search_disconnect_about: String,
    pub connection_search: String,
    pub helper_address_about: String,
    pub helper_asking: String,
    pub helper_in_browser: String,
    pub helper_in_browser_about: String,
    pub helper_sign_in_again: String,
    pub helper_alerts: String,
    pub helper_alerts_about: String,
    pub connection_claude_code: String,
    pub connection_codex: String,
    pub helper_disconnect_about: String,
    pub helper_not_revoked: String,
    pub helper_old_system: String,
    pub helper_not_built: String,
    pub agenda_join: String,
    pub agenda_done: String,
    pub agenda_stop: String,
    pub agenda_more: String,
    pub agenda_coming: String,
    pub agenda_about: String,
    pub agenda_allow: String,
    pub agenda_system_settings: String,
    pub agenda_asking: String,
    pub agenda_calendar_unasked: String,
    pub agenda_calendar_refused: String,
    pub agenda_calendar_limited: String,
    pub agenda_reminders_unasked: String,
    pub agenda_reminders_refused: String,
    pub agenda_not_done: String,
    pub ask_thinking: String,
    pub buddy_name: String,
    pub buddy_keep_open: String,
    pub buddy_unpin: String,
    pub buddy_follow_up: String,
    pub chat_field: String,
    pub buddy_send: String,
    pub buddy_answering: String,
    pub talk_to_onset: String,
    pub talk_record: String,
    pub answers_about: String,
    pub answers_connect: String,
    pub answers_other: String,
    pub answers_on: String,
}

/// What the updater is doing, for the one line the app shows about it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiUpdateLine {
    CheckWaits,
    Checking,
    UpToDate,
    Downloading { version: String },
    Ready { version: String },
    InstallWaits { version: String },
    Installing { version: String },
    NewerFormat,
    CheckFailed { reason: String },
    DownloadFailed { reason: String },
    InstallFailed { reason: String },
    ReplaceByHand,
    Reopen,
    Done { version: String },
}

mirror! { received UpdateStep:
    /// One step of the updater, written as one line to the app's log.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiUpdateStep {
        Waiting,
        Checking,
        UpToDate,
        CheckFailed,
        NewerFormat,
        Downloading,
        DownloadFailed,
        Ready,
        Installing,
        Refused,
        InstallFailed,
        Installed,
        Done,
    }
}

impl From<SettingDescriptor> for FfiSettingDescriptor {
    fn from(value: SettingDescriptor) -> Self {
        Self {
            id: value.id.to_owned(),
            group: value.group.into(),
            group_label: value.group.label().to_owned(),
            label: value.label.to_owned(),
            help: value.help.to_owned(),
            kind: value.kind.into(),
            default_value: value.default.into(),
            platforms: value.platforms.iter().copied().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiModelLicense {
    pub about: String,
    pub read: String,
    pub page: String,
}

impl From<inflect_core::copy::ModelLicense> for FfiModelLicense {
    fn from(value: inflect_core::copy::ModelLicense) -> Self {
        Self {
            about: value.about,
            read: value.read.to_owned(),
            page: value.page.to_owned(),
        }
    }
}
