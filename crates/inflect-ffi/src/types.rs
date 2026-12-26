use inflect_core::{
    Activation, AppContext, AppStyles, AppliedStyle, AudioDevice, AudioLevel, BuildChannel,
    BuildInfo, DownloadPhase, DownloadProgress, EngineStatus, HistoryEntry, HistoryId,
    HistoryPolicy, HistoryStatus, HotkeyBinding, InflectError, InstalledModel, LanguageMenu,
    LearnedWord, Mode, ModeId, ModeKind, ModePick, ModelBenchmarks, ModelCapabilities, ModelId,
    ModelKind, ModelSource, ModelSpec, Modifier, NotPastedReason, PasteBehavior, PermissionKind,
    PermissionState, PolishBackend, ProviderConfig, ProviderId, ProviderKind, ProviderPreset,
    ProviderProtocol, RecordingTrigger, SecretRef, SettingChoice, SettingDescriptor, SettingGroup,
    SettingKind, SettingListSource, SettingPlatform, SettingValue, Settings, Style, StyleChoice,
    StyleRule, Timings, UpdateChannel, UpdateSettings, VocabEntry, VocabId, VocabSource,
    WarmPolicy, copy,
};
use inflect_engine::{
    ClassificationConfidence, ClassificationKind, ConnectionVerdict, DiskUsage, GgufInspection,
    HistoryQuery, HuggingFaceCandidate, HuggingFaceRepo, HuggingFaceSearchResult, ModelList,
    PolishRun, TranscriptionRun, UpdateStep,
};
use inflect_update::{
    Asset as UpdateAsset, AvailableUpdate, CheckOutcome, StagedUpdate, UpdateError,
};
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPermissionKind {
    Microphone,
    Accessibility,
    InputMonitoring,
}

impl From<PermissionKind> for FfiPermissionKind {
    fn from(value: PermissionKind) -> Self {
        match value {
            PermissionKind::Microphone => Self::Microphone,
            PermissionKind::Accessibility => Self::Accessibility,
            PermissionKind::InputMonitoring => Self::InputMonitoring,
        }
    }
}

impl From<FfiPermissionKind> for PermissionKind {
    fn from(value: FfiPermissionKind) -> Self {
        match value {
            FfiPermissionKind::Microphone => Self::Microphone,
            FfiPermissionKind::Accessibility => Self::Accessibility,
            FfiPermissionKind::InputMonitoring => Self::InputMonitoring,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPermissionState {
    Granted,
    Denied,
    NotDetermined,
}

impl From<PermissionState> for FfiPermissionState {
    fn from(value: PermissionState) -> Self {
        match value {
            PermissionState::Granted => Self::Granted,
            PermissionState::Denied => Self::Denied,
            PermissionState::NotDetermined => Self::NotDetermined,
        }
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
        match err {
            UpdateError::Io(message) => Self::Io { message },
            other => Self::Network {
                message: other.to_string(),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiUpdateChannel {
    Stable,
    Nightly,
}

impl From<UpdateChannel> for FfiUpdateChannel {
    fn from(value: UpdateChannel) -> Self {
        match value {
            UpdateChannel::Stable => Self::Stable,
            UpdateChannel::Nightly => Self::Nightly,
        }
    }
}

impl From<FfiUpdateChannel> for UpdateChannel {
    fn from(value: FfiUpdateChannel) -> Self {
        match value {
            FfiUpdateChannel::Stable => Self::Stable,
            FfiUpdateChannel::Nightly => Self::Nightly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiBuildChannel {
    Stable,
    Nightly,
    Dev,
}

impl From<BuildChannel> for FfiBuildChannel {
    fn from(value: BuildChannel) -> Self {
        match value {
            BuildChannel::Stable => Self::Stable,
            BuildChannel::Nightly => Self::Nightly,
            BuildChannel::Dev => Self::Dev,
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiUpdateSettings {
    pub channel: FfiUpdateChannel,
    pub auto_check: bool,
}

impl From<UpdateSettings> for FfiUpdateSettings {
    fn from(value: UpdateSettings) -> Self {
        Self {
            channel: value.channel.into(),
            auto_check: value.auto_check,
        }
    }
}

impl From<FfiUpdateSettings> for UpdateSettings {
    fn from(value: FfiUpdateSettings) -> Self {
        Self {
            channel: value.channel.into(),
            auto_check: value.auto_check,
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRecordingTrigger {
    Hold,
    HandsFree,
}

impl From<RecordingTrigger> for FfiRecordingTrigger {
    fn from(value: RecordingTrigger) -> Self {
        match value {
            RecordingTrigger::Hold => Self::Hold,
            RecordingTrigger::HandsFree => Self::HandsFree,
        }
    }
}

impl From<FfiRecordingTrigger> for RecordingTrigger {
    fn from(value: FfiRecordingTrigger) -> Self {
        match value {
            FfiRecordingTrigger::Hold => Self::Hold,
            FfiRecordingTrigger::HandsFree => Self::HandsFree,
        }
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

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct FfiAudioLevel {
    pub rms: f32,
    pub peak: f32,
}

impl From<AudioLevel> for FfiAudioLevel {
    fn from(value: AudioLevel) -> Self {
        Self {
            rms: value.rms,
            peak: value.peak,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

impl From<AudioDevice> for FfiAudioDevice {
    fn from(value: AudioDevice) -> Self {
        Self {
            id: value.id,
            name: value.name,
            is_default: value.is_default,
        }
    }
}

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

impl From<Modifier> for FfiModifier {
    fn from(value: Modifier) -> Self {
        match value {
            Modifier::Control => Self::Control,
            Modifier::LeftControl => Self::LeftControl,
            Modifier::RightControl => Self::RightControl,
            Modifier::Option => Self::Option,
            Modifier::LeftOption => Self::LeftOption,
            Modifier::RightOption => Self::RightOption,
            Modifier::Shift => Self::Shift,
            Modifier::LeftShift => Self::LeftShift,
            Modifier::RightShift => Self::RightShift,
            Modifier::Command => Self::Command,
            Modifier::LeftCommand => Self::LeftCommand,
            Modifier::RightCommand => Self::RightCommand,
            Modifier::Fn => Self::Fn,
        }
    }
}

impl From<FfiModifier> for Modifier {
    fn from(value: FfiModifier) -> Self {
        match value {
            FfiModifier::Control => Self::Control,
            FfiModifier::LeftControl => Self::LeftControl,
            FfiModifier::RightControl => Self::RightControl,
            FfiModifier::Option => Self::Option,
            FfiModifier::LeftOption => Self::LeftOption,
            FfiModifier::RightOption => Self::RightOption,
            FfiModifier::Shift => Self::Shift,
            FfiModifier::LeftShift => Self::LeftShift,
            FfiModifier::RightShift => Self::RightShift,
            FfiModifier::Command => Self::Command,
            FfiModifier::LeftCommand => Self::LeftCommand,
            FfiModifier::RightCommand => Self::RightCommand,
            FfiModifier::Fn => Self::Fn,
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiActivation {
    Hold,
    Toggle,
    HoldAndDoubleTap,
}

impl From<Activation> for FfiActivation {
    fn from(value: Activation) -> Self {
        match value {
            Activation::Hold => Self::Hold,
            Activation::Toggle => Self::Toggle,
            Activation::HoldAndDoubleTap => Self::HoldAndDoubleTap,
        }
    }
}

impl From<FfiActivation> for Activation {
    fn from(value: FfiActivation) -> Self {
        match value {
            FfiActivation::Hold => Self::Hold,
            FfiActivation::Toggle => Self::Toggle,
            FfiActivation::HoldAndDoubleTap => Self::HoldAndDoubleTap,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiPasteBehavior {
    pub paste_at_cursor: bool,
    pub restore_clipboard: bool,
}

impl From<PasteBehavior> for FfiPasteBehavior {
    fn from(value: PasteBehavior) -> Self {
        Self {
            paste_at_cursor: value.paste_at_cursor,
            restore_clipboard: value.restore_clipboard,
        }
    }
}

impl From<FfiPasteBehavior> for PasteBehavior {
    fn from(value: FfiPasteBehavior) -> Self {
        Self {
            paste_at_cursor: value.paste_at_cursor,
            restore_clipboard: value.restore_clipboard,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiWarmPolicy {
    pub unload_after_idle_secs: Option<u32>,
    pub preroll_ms: u32,
}

impl From<WarmPolicy> for FfiWarmPolicy {
    fn from(value: WarmPolicy) -> Self {
        Self {
            unload_after_idle_secs: value.unload_after_idle_secs,
            preroll_ms: value.preroll_ms,
        }
    }
}

impl From<FfiWarmPolicy> for WarmPolicy {
    fn from(value: FfiWarmPolicy) -> Self {
        Self {
            unload_after_idle_secs: value.unload_after_idle_secs,
            preroll_ms: value.preroll_ms,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiHistoryPolicy {
    pub enabled: bool,
    pub max_entries: Option<u32>,
    pub retention_days: Option<u32>,
}

impl From<HistoryPolicy> for FfiHistoryPolicy {
    fn from(value: HistoryPolicy) -> Self {
        Self {
            enabled: value.enabled,
            max_entries: value.max_entries,
            retention_days: value.retention_days,
        }
    }
}

impl From<FfiHistoryPolicy> for HistoryPolicy {
    fn from(value: FfiHistoryPolicy) -> Self {
        Self {
            enabled: value.enabled,
            max_entries: value.max_entries,
            retention_days: value.retention_days,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiModeKind {
    Raw,
    Clean,
    Professional,
    Custom { instructions: String },
    Casual,
    Prompt,
}

impl From<ModeKind> for FfiModeKind {
    fn from(value: ModeKind) -> Self {
        match value {
            ModeKind::Raw => Self::Raw,
            ModeKind::Clean => Self::Clean,
            ModeKind::Professional => Self::Professional,
            ModeKind::Custom { instructions } => Self::Custom { instructions },
            ModeKind::Casual => Self::Casual,
            ModeKind::Prompt => Self::Prompt,
        }
    }
}

impl From<FfiModeKind> for ModeKind {
    fn from(value: FfiModeKind) -> Self {
        match value {
            FfiModeKind::Raw => Self::Raw,
            FfiModeKind::Clean => Self::Clean,
            FfiModeKind::Professional => Self::Professional,
            FfiModeKind::Custom { instructions } => Self::Custom { instructions },
            FfiModeKind::Casual => Self::Casual,
            FfiModeKind::Prompt => Self::Prompt,
        }
    }
}

/// How a dictation is written for a kind of app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiStyle {
    Professional,
    Casual,
    Prompt,
}

impl From<Style> for FfiStyle {
    fn from(value: Style) -> Self {
        match value {
            Style::Professional => Self::Professional,
            Style::Casual => Self::Casual,
            Style::Prompt => Self::Prompt,
        }
    }
}

impl From<FfiStyle> for Style {
    fn from(value: FfiStyle) -> Self {
        match value {
            FfiStyle::Professional => Self::Professional,
            FfiStyle::Casual => Self::Casual,
            FfiStyle::Prompt => Self::Prompt,
        }
    }
}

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

impl From<StyleRule> for FfiStyleRule {
    fn from(value: StyleRule) -> Self {
        Self {
            id: value.id,
            name: value.name,
            style: value.style.into(),
            enabled: value.enabled,
            apps: value.apps,
            sites: value.sites,
            built_in: value.built_in,
        }
    }
}

impl From<FfiStyleRule> for StyleRule {
    fn from(value: FfiStyleRule) -> Self {
        Self {
            id: value.id,
            name: value.name,
            style: value.style.into(),
            enabled: value.enabled,
            apps: value.apps,
            sites: value.sites,
            built_in: value.built_in,
        }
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

/// What Onset learned from a correction in the text field, and what Undo takes back.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLearnedWord {
    pub entry_id: String,
    pub term: String,
    pub heard: String,
    /// The word is new in Vocabulary. Otherwise only `heard` was added to it.
    pub created: bool,
}

impl From<LearnedWord> for FfiLearnedWord {
    fn from(value: LearnedWord) -> Self {
        Self {
            entry_id: value.entry_id.0,
            term: value.term,
            heard: value.heard,
            created: value.created,
        }
    }
}

impl From<FfiLearnedWord> for LearnedWord {
    fn from(value: FfiLearnedWord) -> Self {
        Self {
            entry_id: VocabId::new(value.entry_id),
            term: value.term,
            heard: value.heard,
            created: value.created,
        }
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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMode {
    pub id: String,
    pub name: String,
    pub kind: FfiModeKind,
    pub polish: FfiPolishBackend,
}

impl From<Mode> for FfiMode {
    fn from(value: Mode) -> Self {
        Self {
            id: value.id.0,
            name: value.name,
            kind: value.kind.into(),
            polish: value.polish.into(),
        }
    }
}

impl From<FfiMode> for Mode {
    fn from(value: FfiMode) -> Self {
        Self {
            id: ModeId::new(value.id),
            name: value.name,
            kind: value.kind.into(),
            polish: value.polish.into(),
        }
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
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiProviderConfig {
    pub id: String,
    pub name: String,
    pub kind: FfiProviderKind,
}

impl From<ProviderConfig> for FfiProviderConfig {
    fn from(value: ProviderConfig) -> Self {
        Self {
            id: value.id.0,
            name: value.name,
            kind: value.kind.into(),
        }
    }
}

impl From<FfiProviderConfig> for ProviderConfig {
    fn from(value: FfiProviderConfig) -> Self {
        Self {
            id: ProviderId::new(value.id),
            name: value.name,
            kind: value.kind.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiProviderProtocol {
    OpenAiCompatible,
    Anthropic,
    Gemini,
}

impl From<ProviderProtocol> for FfiProviderProtocol {
    fn from(value: ProviderProtocol) -> Self {
        match value {
            ProviderProtocol::OpenAiCompatible => Self::OpenAiCompatible,
            ProviderProtocol::Anthropic => Self::Anthropic,
            ProviderProtocol::Gemini => Self::Gemini,
        }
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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiConnectionVerdict {
    Works,
    BadKey { detail: String },
    WrongModel { detail: String },
    Unreachable { detail: String },
}

impl From<ConnectionVerdict> for FfiConnectionVerdict {
    fn from(value: ConnectionVerdict) -> Self {
        match value {
            ConnectionVerdict::Works => Self::Works,
            ConnectionVerdict::BadKey { detail } => Self::BadKey { detail },
            ConnectionVerdict::WrongModel { detail } => Self::WrongModel { detail },
            ConnectionVerdict::Unreachable { detail } => Self::Unreachable { detail },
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
    pub own_voice: bool,
    pub updates: FfiUpdateSettings,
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
            own_voice: value.own_voice,
            updates: value.updates.into(),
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
            own_voice: value.own_voice,
            updates: value.updates.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiVocabSource {
    Manual,
    Learned,
}

impl From<VocabSource> for FfiVocabSource {
    fn from(value: VocabSource) -> Self {
        match value {
            VocabSource::Manual => Self::Manual,
            VocabSource::Learned => Self::Learned,
        }
    }
}

impl From<FfiVocabSource> for VocabSource {
    fn from(value: FfiVocabSource) -> Self {
        match value {
            FfiVocabSource::Manual => Self::Manual,
            FfiVocabSource::Learned => Self::Learned,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiVocabEntry {
    pub id: String,
    pub term: String,
    pub heard_as: Vec<String>,
    pub source: FfiVocabSource,
    pub enabled: bool,
    pub hits: u32,
}

impl From<VocabEntry> for FfiVocabEntry {
    fn from(value: VocabEntry) -> Self {
        Self {
            id: value.id.0,
            term: value.term,
            heard_as: value.heard_as,
            source: value.source.into(),
            enabled: value.enabled,
            hits: value.hits,
        }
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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAppContext {
    pub bundle_id: Option<String>,
    pub app_name: String,
    pub window_title: Option<String>,
    pub is_secure_field: bool,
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

impl From<AppContext> for FfiAppContext {
    fn from(value: AppContext) -> Self {
        Self {
            bundle_id: value.bundle_id,
            app_name: value.app_name,
            window_title: value.window_title,
            is_secure_field: value.is_secure_field,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiTimings {
    pub key_down_to_first_sample_ms: Option<u32>,
    pub stt_ms: Option<u32>,
    pub polish_ms: Option<u32>,
    pub deliver_ms: Option<u32>,
    pub release_to_insert_ms: Option<u32>,
}

impl From<Timings> for FfiTimings {
    fn from(value: Timings) -> Self {
        Self {
            key_down_to_first_sample_ms: value.key_down_to_first_sample_ms,
            stt_ms: value.stt_ms,
            polish_ms: value.polish_ms,
            deliver_ms: value.deliver_ms,
            release_to_insert_ms: value.release_to_insert_ms,
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNotPastedReason {
    DeliveryFailed,
    SecureField,
}

impl From<FfiNotPastedReason> for NotPastedReason {
    fn from(value: FfiNotPastedReason) -> Self {
        match value {
            FfiNotPastedReason::DeliveryFailed => Self::DeliveryFailed,
            FfiNotPastedReason::SecureField => Self::SecureField,
        }
    }
}

impl From<HistoryStatus> for FfiHistoryStatus {
    fn from(value: HistoryStatus) -> Self {
        match value {
            HistoryStatus::Delivered => Self::Delivered,
            HistoryStatus::NotPasted(reason) => Self::NotPasted {
                reason: match reason {
                    NotPastedReason::DeliveryFailed => FfiNotPastedReason::DeliveryFailed,
                    NotPastedReason::SecureField => FfiNotPastedReason::SecureField,
                },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiModelKind {
    Speech,
    Llm,
    Speaker,
}

impl From<ModelKind> for FfiModelKind {
    fn from(value: ModelKind) -> Self {
        match value {
            ModelKind::Speech => Self::Speech,
            ModelKind::Llm => Self::Llm,
            ModelKind::Speaker => Self::Speaker,
        }
    }
}

impl From<FfiModelKind> for ModelKind {
    fn from(value: FfiModelKind) -> Self {
        match value {
            FfiModelKind::Speech => Self::Speech,
            FfiModelKind::Llm => Self::Llm,
            FfiModelKind::Speaker => Self::Speaker,
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiModelCapabilities {
    pub vocabulary_hints: bool,
    pub word_timings: bool,
    pub streaming: bool,
}

impl From<ModelCapabilities> for FfiModelCapabilities {
    fn from(value: ModelCapabilities) -> Self {
        Self {
            vocabulary_hints: value.vocabulary_hints,
            word_timings: value.word_timings,
            streaming: value.streaming,
        }
    }
}

impl From<FfiModelCapabilities> for ModelCapabilities {
    fn from(value: FfiModelCapabilities) -> Self {
        Self {
            vocabulary_hints: value.vocabulary_hints,
            word_timings: value.word_timings,
            streaming: value.streaming,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiModelBenchmarks {
    pub label: Option<String>,
    pub word_errors: Option<u32>,
    pub reference_words: Option<u32>,
    pub median_infer_ms: Option<u32>,
}

impl From<ModelBenchmarks> for FfiModelBenchmarks {
    fn from(value: ModelBenchmarks) -> Self {
        Self {
            label: value.label,
            word_errors: value.word_errors,
            reference_words: value.reference_words,
            median_infer_ms: value.median_infer_ms,
        }
    }
}

impl From<FfiModelBenchmarks> for ModelBenchmarks {
    fn from(value: FfiModelBenchmarks) -> Self {
        Self {
            label: value.label,
            word_errors: value.word_errors,
            reference_words: value.reference_words,
            median_infer_ms: value.median_infer_ms,
        }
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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDownloadPhase {
    Resolving,
    Downloading,
    Verifying,
    Completed,
    Failed { message: String },
}

impl From<DownloadPhase> for FfiDownloadPhase {
    fn from(value: DownloadPhase) -> Self {
        match value {
            DownloadPhase::Resolving => Self::Resolving,
            DownloadPhase::Downloading => Self::Downloading,
            DownloadPhase::Verifying => Self::Verifying,
            DownloadPhase::Completed => Self::Completed,
            DownloadPhase::Failed { message } => Self::Failed { message },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDownloadProgress {
    pub model_id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub phase: FfiDownloadPhase,
}

impl From<DownloadProgress> for FfiDownloadProgress {
    fn from(value: DownloadProgress) -> Self {
        Self {
            model_id: value.model_id.0,
            downloaded_bytes: value.downloaded_bytes,
            total_bytes: value.total_bytes,
            phase: value.phase.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiTranscriptionRun {
    pub raw_text: String,
    pub final_text: String,
    pub audio_ms: u32,
    pub timings: FfiTimings,
}

impl From<TranscriptionRun> for FfiTranscriptionRun {
    fn from(value: TranscriptionRun) -> Self {
        Self {
            raw_text: value.raw_text,
            final_text: value.final_text,
            audio_ms: value.audio_ms,
            timings: value.timings.into(),
        }
    }
}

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

impl From<PolishRun> for FfiPolishRun {
    fn from(value: PolishRun) -> Self {
        Self {
            raw_text: value.raw_text,
            final_text: value.final_text,
            mode_id: value.mode_id.0,
            used_llm: value.used_llm,
            fallback_reason: value.fallback_reason,
            rules_ms: value.rules_ms,
            llm_ms: value.llm_ms,
            total_ms: value.total_ms,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiskUsage {
    pub managed_bytes: u64,
    pub partial_bytes: u64,
    pub external_bytes: u64,
    pub models_dir_bytes: u64,
    pub total_bytes: u64,
}

impl From<DiskUsage> for FfiDiskUsage {
    fn from(value: DiskUsage) -> Self {
        Self {
            managed_bytes: value.managed_bytes,
            partial_bytes: value.partial_bytes,
            external_bytes: value.external_bytes,
            models_dir_bytes: value.models_dir_bytes,
            total_bytes: value.total_bytes,
        }
    }
}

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

impl From<HuggingFaceCandidate> for FfiHuggingFaceCandidate {
    fn from(value: HuggingFaceCandidate) -> Self {
        Self {
            repo: value.repo,
            revision: value.revision,
            filename: value.filename,
            size_bytes: value.size_bytes,
            sha256: value.sha256,
            download_url: value.download_url,
            license: value.license,
            languages: value.languages,
        }
    }
}

impl From<FfiHuggingFaceCandidate> for HuggingFaceCandidate {
    fn from(value: FfiHuggingFaceCandidate) -> Self {
        Self {
            repo: value.repo,
            revision: value.revision,
            filename: value.filename,
            size_bytes: value.size_bytes,
            sha256: value.sha256,
            download_url: value.download_url,
            license: value.license,
            languages: value.languages,
        }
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

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHuggingFaceSearchResult {
    pub repo: String,
    pub downloads: u64,
    pub likes: u64,
    pub pipeline_tag: Option<String>,
    pub license: Option<String>,
    pub gated: bool,
}

impl From<HuggingFaceSearchResult> for FfiHuggingFaceSearchResult {
    fn from(value: HuggingFaceSearchResult) -> Self {
        Self {
            repo: value.repo,
            downloads: value.downloads,
            likes: value.likes,
            pipeline_tag: value.pipeline_tag,
            license: value.license,
            gated: value.gated,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiClassificationKind {
    Speech,
    Llm,
    Unknown,
}

impl From<ClassificationKind> for FfiClassificationKind {
    fn from(value: ClassificationKind) -> Self {
        match value {
            ClassificationKind::Speech => Self::Speech,
            ClassificationKind::Llm => Self::Llm,
            ClassificationKind::Unknown => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiClassificationConfidence {
    High,
    Medium,
    Low,
}

impl From<ClassificationConfidence> for FfiClassificationConfidence {
    fn from(value: ClassificationConfidence) -> Self {
        match value {
            ClassificationConfidence::High => Self::High,
            ClassificationConfidence::Medium => Self::Medium,
            ClassificationConfidence::Low => Self::Low,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiGgufInspection {
    pub version: u32,
    pub tensor_count: u64,
    pub kv_count: u64,
    pub kv_read: u64,
    pub truncated: bool,
    pub architecture: Option<String>,
    pub name: Option<String>,
    pub general_type: Option<String>,
    pub file_type: Option<u32>,
    pub license: Option<String>,
    pub languages: Vec<String>,
    pub streaming: Option<bool>,
    pub word_timestamps: Option<bool>,
    pub kind: FfiClassificationKind,
    pub confidence: FfiClassificationConfidence,
    pub reason: String,
}

impl From<GgufInspection> for FfiGgufInspection {
    fn from(value: GgufInspection) -> Self {
        Self {
            version: value.version,
            tensor_count: value.tensor_count,
            kv_count: value.kv_count,
            kv_read: value.kv_read,
            truncated: value.truncated,
            architecture: value.architecture,
            name: value.name,
            general_type: value.general_type,
            file_type: value.file_type,
            license: value.license,
            languages: value.languages,
            streaming: value.streaming,
            word_timestamps: value.word_timestamps,
            kind: value.kind.into(),
            confidence: value.confidence.into(),
            reason: value.reason,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSettingPlatform {
    MacOs,
    Windows,
    Linux,
    Ios,
}

impl From<SettingPlatform> for FfiSettingPlatform {
    fn from(value: SettingPlatform) -> Self {
        match value {
            SettingPlatform::MacOs => Self::MacOs,
            SettingPlatform::Windows => Self::Windows,
            SettingPlatform::Linux => Self::Linux,
            SettingPlatform::Ios => Self::Ios,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSettingGroup {
    Dictation,
    AppStyles,
    TextInsertion,
    StartupAndSound,
    Updates,
    History,
    Memory,
}

impl From<SettingGroup> for FfiSettingGroup {
    fn from(value: SettingGroup) -> Self {
        match value {
            SettingGroup::Dictation => Self::Dictation,
            SettingGroup::AppStyles => Self::AppStyles,
            SettingGroup::TextInsertion => Self::TextInsertion,
            SettingGroup::StartupAndSound => Self::StartupAndSound,
            SettingGroup::Updates => Self::Updates,
            SettingGroup::History => Self::History,
            SettingGroup::Memory => Self::Memory,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSettingListSource {
    Microphones,
    SpeechModels,
    Languages,
    Modes,
}

impl From<SettingListSource> for FfiSettingListSource {
    fn from(value: SettingListSource) -> Self {
        match value {
            SettingListSource::Microphones => Self::Microphones,
            SettingListSource::SpeechModels => Self::SpeechModels,
            SettingListSource::Languages => Self::Languages,
            SettingListSource::Modes => Self::Modes,
        }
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
    pub language_model_offer: String,
    pub language_model_without: String,
    pub language_model_keeps_text: String,
    pub models_speech: String,
    pub models_rewriting: String,
    pub models_services: String,
    pub update_restart: String,
    pub update_open_releases: String,
    pub update_dictation_unsaved: String,
    pub update_current: String,
    pub update_stuck: String,
    pub update_goes_on: String,
    pub update_restarts: String,
    pub update_later: String,
    pub update_close: String,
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

impl From<FfiUpdateStep> for UpdateStep {
    fn from(value: FfiUpdateStep) -> Self {
        match value {
            FfiUpdateStep::Waiting => Self::Waiting,
            FfiUpdateStep::Checking => Self::Checking,
            FfiUpdateStep::UpToDate => Self::UpToDate,
            FfiUpdateStep::CheckFailed => Self::CheckFailed,
            FfiUpdateStep::NewerFormat => Self::NewerFormat,
            FfiUpdateStep::Downloading => Self::Downloading,
            FfiUpdateStep::DownloadFailed => Self::DownloadFailed,
            FfiUpdateStep::Ready => Self::Ready,
            FfiUpdateStep::Installing => Self::Installing,
            FfiUpdateStep::Refused => Self::Refused,
            FfiUpdateStep::InstallFailed => Self::InstallFailed,
            FfiUpdateStep::Installed => Self::Installed,
            FfiUpdateStep::Done => Self::Done,
        }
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
