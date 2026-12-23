use crate::Theme;
use crate::first_run::problem_line;
use crate::model_setup::{ModelRole, ModelState, ModelStates, Problem};
use crate::recent::{RECENT_COUNT, escape_mnemonics};
use crate::settings_menu::{MAX_MENU_MODES, MAX_SETTING_CHANGES, MODE_SUBMENU_LABEL, MenuSettings};
use inflect_core::copy::{
    MODEL_CANCEL_DOWNLOAD, MODEL_NOT_CHOSEN, MODEL_REWRITE_CHECKING, MODEL_REWRITE_CONNECTING,
    MODEL_REWRITE_QUEUED, MODEL_SPEECH_CHECKING, MODEL_SPEECH_CONNECTING, MODEL_SPEECH_QUEUED,
    STATUS_NO_SPEECH_MODEL, STATUS_READY, model_rewrite_download, model_rewrite_downloading,
    model_speech_download, model_speech_download_again, model_speech_downloading,
};
use inflect_core::{EngineStatus, HotkeyBinding, Modifier, PermissionKind};
use inflect_platform::windows::permissions_logic::MicrophoneSwitch;
use std::fmt;
use std::io;
use std::time::Duration;
use tiny_skia::Pixmap;

/// Named mutex enforcing a single Onset instance per Windows user session.
pub const SINGLE_INSTANCE_MUTEX_NAME: &str = r"Local\Onset.SingleInstance";

/// Registered window message name sent by a second launch to surface the first instance.
/// The suffix is the version of the reply contract. An instance that predates the contract does
/// not know this name, so it is not asked over and over for an answer it cannot give.
pub const SHOW_EXISTING_MESSAGE_NAME: &str = "Onset.ShowExistingInstance.2";

/// Hidden top-level host window class owning the tray icon and timers.
pub const TRAY_WINDOW_CLASS: &str = "Onset.TrayHost";

/// Layered window class used by `RecordingBar`.
pub const BAR_WINDOW_CLASS: &str = "Onset.RecordingBar";

/// `NOTIFYICONDATAW.szTip` fixed UTF-16 buffer length (including terminating NUL).
pub const TRAY_TIP_MAX_UTF16: usize = 128;

/// `SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX`.
pub const SUPPRESSED_ERROR_MODE_FLAGS: u32 = 0x0001 | 0x0002;

/// The menu item that opens Windows' own page for it.
pub const OPEN_MICROPHONE_SETTINGS: &str = "Open microphone settings";

const MICROPHONE_ACCESS_OFF: &str = "Microphone access is off";

/// What to do on that page, with the names Windows 11 gives its switches. When Windows refused
/// the microphone and no switch is off, it is the one for desktop apps that most people miss.
pub(crate) fn microphone_advice(switch: Option<MicrophoneSwitch>) -> &'static str {
    match switch {
        Some(MicrophoneSwitch::Policy) => "This PC's administrator turned the microphone off",
        Some(MicrophoneSwitch::Device) => "Turn on \"Microphone access\"",
        Some(MicrophoneSwitch::Apps) => "Turn on \"Let apps access your microphone\"",
        Some(MicrophoneSwitch::DesktopApps) | None => {
            "Turn on \"Let desktop apps access your microphone\""
        }
    }
}

/// The bar when Windows does not let Onset have the microphone.
pub const MICROPHONE_OFF: &str = "Microphone is off: click the Onset icon";

/// Win32 `ERROR_ALREADY_EXISTS`.
pub const ERROR_ALREADY_EXISTS_CODE: u32 = 183;

/// Win32 `ERROR_ACCESS_DENIED`.
pub const ERROR_ACCESS_DENIED_CODE: u32 = 5;

/// `HKEY_CURRENT_USER\<this>` lists the programs Windows starts when the user signs in.
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// `HKEY_CURRENT_USER\<this>` holds Windows' own switch for each Run value, which Settings and
/// Task Manager set. Onset reads it and never writes it.
pub const STARTUP_APPROVED_RUN_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// The Run value that setup writes and the tray item manages.
pub const RUN_VALUE_NAME: &str = "Onset";

/// Win32 `REG_SZ`, `REG_EXPAND_SZ` and `REG_BINARY`.
pub const REG_SZ_CODE: u32 = 1;
pub const REG_EXPAND_SZ_CODE: u32 = 2;
pub const REG_BINARY_CODE: u32 = 3;

/// Tray callback trigger codes matching both classic and `NOTIFYICON_VERSION_4` notifications.
const WM_LBUTTONUP_CODE: u32 = 0x0202;
const WM_RBUTTONUP_CODE: u32 = 0x0205;
const WM_CONTEXTMENU_CODE: u32 = 0x007B;
const NIN_SELECT_CODE: u32 = 0x0400;
const NIN_KEYSELECT_CODE: u32 = 0x0401;

#[cfg(windows)]
const _: () = {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
    };
    use windows_sys::Win32::System::Registry::{REG_BINARY, REG_EXPAND_SZ, REG_SZ};
    use windows_sys::Win32::UI::Shell::{NIN_SELECT, NINF_KEY};
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CONTEXTMENU, WM_LBUTTONUP, WM_RBUTTONUP};

    assert!(SUPPRESSED_ERROR_MODE_FLAGS == SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    assert!(ERROR_ALREADY_EXISTS_CODE == ERROR_ALREADY_EXISTS);
    assert!(ERROR_ACCESS_DENIED_CODE == ERROR_ACCESS_DENIED);
    assert!(WM_LBUTTONUP_CODE == WM_LBUTTONUP);
    assert!(WM_RBUTTONUP_CODE == WM_RBUTTONUP);
    assert!(WM_CONTEXTMENU_CODE == WM_CONTEXTMENU);
    assert!(NIN_SELECT_CODE == NIN_SELECT);
    assert!(NIN_KEYSELECT_CODE == (NIN_SELECT | NINF_KEY));
    assert!(REG_SZ_CODE == REG_SZ);
    assert!(REG_EXPAND_SZ_CODE == REG_EXPAND_SZ);
    assert!(REG_BINARY_CODE == REG_BINARY);
};

/// Merge critical/GPF error-dialog suppression flags without clearing existing bits.
pub const fn merge_error_mode(current: u32) -> u32 {
    current | SUPPRESSED_ERROR_MODE_FLAGS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SingleInstanceOutcome {
    Acquired,
    AlreadyRunning,
    Failed(u32),
}

/// Classify the result of `CreateMutexW` + `GetLastError`.
pub const fn classify_mutex_result(handle_valid: bool, last_error: u32) -> SingleInstanceOutcome {
    if handle_valid {
        if last_error == ERROR_ALREADY_EXISTS_CODE {
            SingleInstanceOutcome::AlreadyRunning
        } else {
            SingleInstanceOutcome::Acquired
        }
    } else if last_error == ERROR_ACCESS_DENIED_CODE {
        // Another instance (such as an elevated session) already holds the named mutex.
        SingleInstanceOutcome::AlreadyRunning
    } else {
        SingleInstanceOutcome::Failed(last_error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayTriggerSource {
    #[default]
    Pointer,
    Keyboard,
}

/// What a click or a key on the tray icon asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayAsk {
    #[default]
    Menu,
    /// The window. During a dictation the menu opens instead: it can stop the dictation, and a
    /// window would take the place the words go to.
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrayMenuTrigger {
    pub ask: TrayAsk,
    pub source: TrayTriggerSource,
    /// Signed screen coordinates from `NOTIFYICON_VERSION_4` `wParam`, when defined.
    pub anchor: Option<(i32, i32)>,
}

/// Classify a tray icon callback `(wParam, lParam)` into pointer vs keyboard activation and
/// extract any signed `NOTIFYICON_VERSION_4` anchor coordinates.
pub const fn classify_tray_trigger(wparam: usize, lparam: isize) -> Option<TrayMenuTrigger> {
    let event = (lparam as usize & 0xFFFF) as u32;
    let icon_id = ((lparam as usize >> 16) & 0xFFFF) as u32;
    let x = (wparam as u16) as i16 as i32;
    let y = ((wparam >> 16) as u16) as i16 as i32;
    let coords_defined = !(x == -1 && y == -1);

    match event {
        NIN_KEYSELECT_CODE => {
            let anchor = if icon_id != 0 && coords_defined {
                Some((x, y))
            } else {
                None
            };
            Some(TrayMenuTrigger {
                ask: TrayAsk::Window,
                source: TrayTriggerSource::Keyboard,
                anchor,
            })
        }
        WM_CONTEXTMENU_CODE => {
            if !coords_defined {
                Some(TrayMenuTrigger {
                    ask: TrayAsk::Menu,
                    source: TrayTriggerSource::Keyboard,
                    anchor: None,
                })
            } else if icon_id != 0 {
                Some(TrayMenuTrigger {
                    ask: TrayAsk::Menu,
                    source: TrayTriggerSource::Pointer,
                    anchor: Some((x, y)),
                })
            } else {
                Some(TrayMenuTrigger {
                    ask: TrayAsk::Menu,
                    source: TrayTriggerSource::Pointer,
                    anchor: None,
                })
            }
        }
        NIN_SELECT_CODE => {
            let anchor = if icon_id != 0 && coords_defined {
                Some((x, y))
            } else {
                None
            };
            Some(TrayMenuTrigger {
                ask: TrayAsk::Window,
                source: TrayTriggerSource::Pointer,
                anchor,
            })
        }
        WM_LBUTTONUP_CODE => Some(TrayMenuTrigger {
            ask: TrayAsk::Window,
            source: TrayTriggerSource::Pointer,
            anchor: None,
        }),
        WM_RBUTTONUP_CODE => Some(TrayMenuTrigger {
            ask: TrayAsk::Menu,
            source: TrayTriggerSource::Pointer,
            anchor: None,
        }),
        _ => None,
    }
}

/// Compute a menu anchor point at the center of a tray icon bounding rectangle.
pub const fn anchor_from_rect(left: i32, top: i32, right: i32, bottom: i32) -> (i32, i32) {
    let cx = ((left as i64 + right as i64) / 2) as i32;
    let cy = ((top as i64 + bottom as i64) / 2) as i32;
    (cx, cy)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostMenuFocusAction {
    None,
    NotifyIconSetFocus,
    RestorePrevious,
}

/// Decide where to return focus after `TrackPopupMenuEx` returns.
pub const fn decide_post_menu_focus(
    source: TrayTriggerSource,
    chosen: Option<TrayCommand>,
    host_still_foreground: bool,
    previous_fg_valid: bool,
) -> PostMenuFocusAction {
    if !host_still_foreground {
        return PostMenuFocusAction::None;
    }
    if matches!(
        chosen,
        Some(
            TrayCommand::Quit
                | TrayCommand::OpenLogFolder
                | TrayCommand::OpenReleases
                // This one is followed by a dialog.
                | TrayCommand::DownloadModel(ModelRole::Rewrite)
                | TrayCommand::OpenMicrophoneSettings
        )
    ) {
        return PostMenuFocusAction::None;
    }
    if matches!(source, TrayTriggerSource::Keyboard) && chosen.is_none() {
        return PostMenuFocusAction::NotifyIconSetFocus;
    }
    if previous_fg_valid {
        PostMenuFocusAction::RestorePrevious
    } else {
        PostMenuFocusAction::None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelaunchStep {
    Start,
    ExitNotified,
    Retry,
    ExitFailure(Option<u32>),
}

/// What a launching process learned from asking the instance that holds the mutex to show itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExistingInstance {
    /// It has no host window: it is still starting or already past its message loop.
    NoWindow,
    /// It took the request. It shows itself unless it is recording or paused.
    Acknowledged,
    /// It has a window and answered no: it is shutting down, could not queue its own wake, or
    /// is a build that does not know this request.
    Refused,
    /// It has a window and no answer came back: it is busy or not responding, or the request
    /// could not be sent.
    Unanswered,
}

/// Decide what a launching process should do given its mutex check and what the existing
/// instance answered. Only an acknowledged request counts as "Onset is already running".
pub fn classify_relaunch_step(
    outcome: SingleInstanceOutcome,
    existing: ExistingInstance,
    elapsed: Duration,
    timeout: Duration,
) -> RelaunchStep {
    match (outcome, existing) {
        (SingleInstanceOutcome::Acquired, _) => RelaunchStep::Start,
        (SingleInstanceOutcome::Failed(code), _) => RelaunchStep::ExitFailure(Some(code)),
        (SingleInstanceOutcome::AlreadyRunning, ExistingInstance::Acknowledged) => {
            RelaunchStep::ExitNotified
        }
        (SingleInstanceOutcome::AlreadyRunning, _) if elapsed < timeout => RelaunchStep::Retry,
        (SingleInstanceOutcome::AlreadyRunning, _) => RelaunchStep::ExitFailure(None),
    }
}

/// Format a [`HotkeyBinding`] using Windows key names for `BarState::Hint`.
pub fn windows_hotkey_label(binding: &HotkeyBinding) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(binding.modifiers.len() + 1);
    for modifier in &binding.modifiers {
        let name = match modifier {
            Modifier::Control => "Ctrl",
            Modifier::LeftControl => "Left Ctrl",
            Modifier::RightControl => "Right Ctrl",
            Modifier::Option => "Alt",
            Modifier::LeftOption => "Left Alt",
            Modifier::RightOption => "Right Alt",
            Modifier::Shift => "Shift",
            Modifier::LeftShift => "Left Shift",
            Modifier::RightShift => "Right Shift",
            Modifier::Command => "Win",
            Modifier::LeftCommand => "Left Win",
            Modifier::RightCommand => "Right Win",
            Modifier::Fn => "Fn",
        };
        parts.push(name.to_owned());
    }
    if let Some(key) = &binding.key {
        parts.push(key.clone());
    }
    if parts.is_empty() {
        "Right Ctrl".to_owned()
    } else {
        parts.join(" + ")
    }
}

/// Format one timestamped single-line record for `onset-crash.log`.
pub fn format_shell_log_line(epoch_ms: u64, category: &str, message: &str) -> String {
    let collapsed: String = message.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{epoch_ms} [{category}] {collapsed}\n")
}

/// Map Windows `AppsUseLightTheme` / `SystemUsesLightTheme` DWORD (`0` = dark, non-zero = light).
pub const fn theme_from_light_dword(value: Option<u32>, default: Theme) -> Theme {
    match value {
        Some(0) => Theme::Dark,
        Some(_) => Theme::Light,
        None => default,
    }
}

/// Clamp `GetSystemMetrics(SM_CXSMICON)` / `GetSystemMetricsForDpi` into a valid icon dimension.
pub const fn icon_size_for_metric(metric: i32) -> u32 {
    if metric < 16 {
        16
    } else if metric > 128 {
        128
    } else {
        metric as u32
    }
}

/// Normalize a possibly multi-line error string into a concise single-line first sentence.
pub fn first_sentence(message: &str) -> String {
    let collapsed: String = message.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = collapsed.split(". ").next().unwrap_or(&collapsed);
    first.trim().to_owned()
}

/// Encode `text` into a fixed-size NUL-terminated UTF-16 buffer, truncating only on scalar
/// boundaries so UTF-16 surrogate pairs are never split.
pub fn encode_wide_fixed<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0u16; N];
    if N <= 1 {
        return out;
    }
    let max_units = N - 1;
    let mut pos = 0;
    let mut scratch = [0u16; 2];
    for ch in text.chars() {
        let encoded = ch.encode_utf16(&mut scratch);
        if pos + encoded.len() > max_units {
            break;
        }
        out[pos..pos + encoded.len()].copy_from_slice(encoded);
        pos += encoded.len();
    }
    out[pos] = 0;
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    StopDictation,
    Pause,
    Resume,
    /// Select the mode at this place in the mode list the menu was built from.
    SelectMode(usize),
    /// Make the change at this place in the changes the Settings submenu was built with.
    ChangeSetting(usize),
    CheckForUpdates,
    RestartToUpdate,
    OpenReleases,
    OpenLogFolder,
    /// Start the download of this model.
    DownloadModel(ModelRole),
    CancelDownload(ModelRole),
    OpenMicrophoneSettings,
    OpenWindow,
    Quit,
    /// Copy the words of the recent dictation at this place in the list the menu was built from.
    CopyDictation(usize),
}

/// The id of the disabled lines: the status line and the notes of the recent dictations part.
/// No command has it, so choosing one does nothing.
pub const IDM_STATUS: usize = 1001;
const IDM_PAUSE: usize = 1002;
const IDM_OPEN_LOG_FOLDER: usize = 1003;
const IDM_QUIT: usize = 1004;
const IDM_STOP_DICTATION: usize = 1005;
const IDM_RESUME: usize = 1006;
const IDM_CHECK_FOR_UPDATES: usize = 1007;
const IDM_RESTART_TO_UPDATE: usize = 1008;
const IDM_OPEN_RELEASES: usize = 1009;
const IDM_DOWNLOAD_SPEECH: usize = 1010;
const IDM_DOWNLOAD_REWRITE: usize = 1011;
const IDM_CANCEL_SPEECH: usize = 1012;
const IDM_CANCEL_REWRITE: usize = 1013;
const IDM_MICROPHONE_SETTINGS: usize = 1014;
const IDM_OPEN_WINDOW: usize = 1015;
/// The newest recent dictation's id. The next places in the list take the ids after it.
const IDM_COPY_DICTATION_FIRST: usize = 1101;
/// The first mode item's id. Subsequent modes take the ids after it, up to `MAX_MENU_MODES`.
const IDM_SELECT_MODE_FIRST: usize = 1201;
/// The first choice in the Settings submenu, up to `MAX_SETTING_CHANGES`.
const IDM_CHANGE_SETTING_FIRST: usize = 2001;

/// The Win32 menu item id that stands for `command`.
pub fn tray_menu_id(command: TrayCommand) -> usize {
    match command {
        TrayCommand::StopDictation => IDM_STOP_DICTATION,
        TrayCommand::Pause => IDM_PAUSE,
        TrayCommand::Resume => IDM_RESUME,
        TrayCommand::SelectMode(slot) => IDM_SELECT_MODE_FIRST + slot,
        TrayCommand::ChangeSetting(slot) => IDM_CHANGE_SETTING_FIRST + slot,
        TrayCommand::CheckForUpdates => IDM_CHECK_FOR_UPDATES,
        TrayCommand::RestartToUpdate => IDM_RESTART_TO_UPDATE,
        TrayCommand::OpenReleases => IDM_OPEN_RELEASES,
        TrayCommand::OpenLogFolder => IDM_OPEN_LOG_FOLDER,
        TrayCommand::DownloadModel(ModelRole::Speech) => IDM_DOWNLOAD_SPEECH,
        TrayCommand::DownloadModel(ModelRole::Rewrite) => IDM_DOWNLOAD_REWRITE,
        TrayCommand::CancelDownload(ModelRole::Speech) => IDM_CANCEL_SPEECH,
        TrayCommand::CancelDownload(ModelRole::Rewrite) => IDM_CANCEL_REWRITE,
        TrayCommand::OpenMicrophoneSettings => IDM_MICROPHONE_SETTINGS,
        TrayCommand::OpenWindow => IDM_OPEN_WINDOW,
        TrayCommand::Quit => IDM_QUIT,
        TrayCommand::CopyDictation(slot) => IDM_COPY_DICTATION_FIRST + slot,
    }
}

/// The command a Win32 menu item id stands for. Zero, which `TrackPopupMenuEx` returns when
/// nothing was chosen, and the disabled lines stand for none.
pub fn tray_menu_command(id: usize) -> Option<TrayCommand> {
    match id {
        IDM_STOP_DICTATION => Some(TrayCommand::StopDictation),
        IDM_PAUSE => Some(TrayCommand::Pause),
        IDM_RESUME => Some(TrayCommand::Resume),
        IDM_CHECK_FOR_UPDATES => Some(TrayCommand::CheckForUpdates),
        IDM_RESTART_TO_UPDATE => Some(TrayCommand::RestartToUpdate),
        IDM_OPEN_RELEASES => Some(TrayCommand::OpenReleases),
        IDM_OPEN_LOG_FOLDER => Some(TrayCommand::OpenLogFolder),
        IDM_DOWNLOAD_SPEECH => Some(TrayCommand::DownloadModel(ModelRole::Speech)),
        IDM_DOWNLOAD_REWRITE => Some(TrayCommand::DownloadModel(ModelRole::Rewrite)),
        IDM_CANCEL_SPEECH => Some(TrayCommand::CancelDownload(ModelRole::Speech)),
        IDM_CANCEL_REWRITE => Some(TrayCommand::CancelDownload(ModelRole::Rewrite)),
        IDM_MICROPHONE_SETTINGS => Some(TrayCommand::OpenMicrophoneSettings),
        IDM_OPEN_WINDOW => Some(TrayCommand::OpenWindow),
        IDM_QUIT => Some(TrayCommand::Quit),
        _ => id
            .checked_sub(IDM_COPY_DICTATION_FIRST)
            .filter(|&slot| slot < RECENT_COUNT)
            .map(TrayCommand::CopyDictation)
            .or_else(|| {
                id.checked_sub(IDM_SELECT_MODE_FIRST)
                    .filter(|&slot| slot < MAX_MENU_MODES)
                    .map(TrayCommand::SelectMode)
            })
            .or_else(|| {
                id.checked_sub(IDM_CHANGE_SETTING_FIRST)
                    .filter(|&slot| slot < MAX_SETTING_CHANGES)
                    .map(TrayCommand::ChangeSetting)
            }),
    }
}

/// One mutually exclusive choice inside a submenu (such as Mode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayRadioItem {
    pub command: TrayCommand,
    /// Menu label already sanitized and escaped for Win32 (`&` doubled, controls stripped).
    pub text: String,
    pub selected: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayMenuItem {
    /// Disabled top status line (non-clickable).
    Status(String),
    Separator,
    Action {
        command: TrayCommand,
        label: &'static str,
        enabled: bool,
    },
    /// A submenu. Its label, like that of `Check`, is escaped for Win32.
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<TrayMenuItem>,
    },
    Radio(TrayRadioItem),
    /// An item with a check mark. Choosing it runs `command`.
    Check {
        command: TrayCommand,
        label: String,
        checked: bool,
        enabled: bool,
    },
    /// A disabled line inside the menu or a submenu.
    Note(String),
    /// An item whose text is made as the menu opens, such as a recent dictation. `text` is as
    /// Win32 takes it: every `&` doubled, and a tab before what the menu aligns right.
    Entry {
        command: TrayCommand,
        text: String,
        enabled: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayConfirmation {
    Inserted(Option<String>),
    Copied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayStatusContext {
    pub engine_available: bool,
    pub logs_available: bool,
    pub starting: bool,
    pub paused: bool,
    pub hotkey_armed: bool,
    pub engine_status: Option<EngineStatus>,
    pub paste_at_cursor: bool,
    pub active_confirmation: Option<TrayConfirmation>,
    pub startup_error: Option<String>,
    pub hotkey_error: Option<String>,
    pub last_error: Option<String>,
    pub bar_error: Option<String>,
    /// Whether a dictation is currently recording, transcribing, rewriting, or delivering.
    pub session_in_progress: bool,
    /// Setup is being started, and closes Onset. The shortcut is off or about to be.
    pub installing: bool,
    /// Mode list and selected mode shown in the tray menu.
    pub menu_settings: MenuSettings,
    pub models: ModelStates,
    /// Windows did not let the last dictation have the microphone.
    pub mic_blocked: bool,
    /// The switch of Windows that is off, as it was when the menu opened.
    pub mic_switch: Option<MicrophoneSwitch>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySnapshot {
    pub status_label: String,
    pub tooltip: String,
    /// The menu without the parts read as it opens. See [`tray_menu_as_it_opens`].
    pub menu: Vec<TrayMenuItem>,
}

/// Compute the sentence-case status text shown in the disabled menu header and tray tooltip.
pub fn tray_status_label(ctx: &TrayStatusContext) -> String {
    if let Some(err) = ctx.startup_error.as_deref() {
        let summary = first_sentence(err);
        return if summary.is_empty() {
            "Error".to_owned()
        } else {
            format!("Error: {summary}")
        };
    }
    if ctx.paused {
        return "Paused".to_owned();
    }
    if let Some(err) = ctx.hotkey_error.as_deref() {
        let summary = first_sentence(err);
        return if summary.is_empty() {
            "Shortcut unavailable".to_owned()
        } else {
            format!("Shortcut unavailable: {summary}")
        };
    }
    if ctx.starting {
        return "Starting…".to_owned();
    }
    if let Some(conf) = &ctx.active_confirmation {
        match conf {
            TrayConfirmation::Inserted(Some(app)) => return format!("Inserted in {app}"),
            TrayConfirmation::Inserted(None) => return "Text inserted".to_owned(),
            TrayConfirmation::Copied => return "Copied to clipboard".to_owned(),
        }
    }
    if let Some(err) = ctx.last_error.as_deref() {
        let summary = first_sentence(err);
        return if summary.is_empty() {
            "Error".to_owned()
        } else {
            format!("Error: {summary}")
        };
    }
    if let Some(err) = ctx.bar_error.as_deref() {
        if matches!(ctx.engine_status, Some(EngineStatus::Recording { .. })) {
            return "Listening (bar unavailable)".to_owned();
        }
        if matches!(
            ctx.engine_status,
            None | Some(EngineStatus::Ready | EngineStatus::LoadingModel(_))
        ) {
            let summary = first_sentence(err);
            return if summary.is_empty() {
                "Bar unavailable".to_owned()
            } else {
                format!("Bar unavailable: {summary}")
            };
        }
    }
    match &ctx.engine_status {
        None => "Starting…".to_owned(),
        Some(EngineStatus::Ready) if ctx.installing => "Installing update…".to_owned(),
        Some(EngineStatus::NeedsPermission(PermissionKind::Microphone)) => {
            MICROPHONE_ACCESS_OFF.to_owned()
        }
        Some(_) if mic_is_off(ctx) => MICROPHONE_ACCESS_OFF.to_owned(),
        Some(EngineStatus::Ready) => {
            // The engine is ready with a model that did not load, too.
            if let Some(progress) = model_progress(ModelRole::Speech, ctx.models.speech) {
                return progress;
            }
            if ctx.models.speech == ModelState::Missing(Some(Problem::DoesNotLoad)) {
                return "Not ready".to_owned();
            }
            match model_progress(ModelRole::Rewrite, ctx.models.rewrite) {
                Some(progress) => format!("{STATUS_READY}. {progress}"),
                None => STATUS_READY.to_owned(),
            }
        }
        Some(EngineStatus::NoModel) => model_progress(ModelRole::Speech, ctx.models.speech)
            .unwrap_or_else(|| {
                if ctx.models.speech == ModelState::NotChosen {
                    MODEL_NOT_CHOSEN.to_owned()
                } else {
                    STATUS_NO_SPEECH_MODEL.to_owned()
                }
            }),
        Some(EngineStatus::NeedsPermission(PermissionKind::Accessibility)) => {
            "Accessibility is off".to_owned()
        }
        Some(EngineStatus::NeedsPermission(PermissionKind::InputMonitoring)) => {
            "Input monitoring is off".to_owned()
        }
        Some(EngineStatus::LoadingModel(_)) => "Loading model…".to_owned(),
        Some(EngineStatus::Recording { .. }) => "Listening".to_owned(),
        Some(EngineStatus::Transcribing) => "Transcribing…".to_owned(),
        Some(EngineStatus::Polishing) => "Rewriting…".to_owned(),
        Some(EngineStatus::Delivering) => {
            if ctx.paste_at_cursor {
                "Inserting…".to_owned()
            } else {
                "Copying…".to_owned()
            }
        }
    }
}

/// Whether Windows keeps the microphone from Onset, as far as Onset knows.
pub fn mic_is_off(ctx: &TrayStatusContext) -> bool {
    match ctx.engine_status {
        Some(EngineStatus::NeedsPermission(PermissionKind::Microphone)) => true,
        Some(EngineStatus::Ready | EngineStatus::LoadingModel(_)) => ctx.mic_blocked,
        _ => false,
    }
}

/// How far the download of a model is. `None` when none runs or waits.
pub fn model_progress(role: ModelRole, state: ModelState) -> Option<String> {
    let speech = role == ModelRole::Speech;
    match state {
        ModelState::Downloading(Some(percent)) if speech => Some(model_speech_downloading(percent)),
        ModelState::Downloading(Some(percent)) => Some(model_rewrite_downloading(percent)),
        ModelState::Downloading(None) if speech => Some(MODEL_SPEECH_CONNECTING.to_owned()),
        ModelState::Downloading(None) => Some(MODEL_REWRITE_CONNECTING.to_owned()),
        ModelState::Checking if speech => Some(MODEL_SPEECH_CHECKING.to_owned()),
        ModelState::Checking => Some(MODEL_REWRITE_CHECKING.to_owned()),
        ModelState::Queued if speech => Some(MODEL_SPEECH_QUEUED.to_owned()),
        ModelState::Queued => Some(MODEL_REWRITE_QUEUED.to_owned()),
        _ => None,
    }
}

/// The items that get a model, or stop getting it. `enabled` is `false` during a dictation. The
/// caller says how far a running download is.
pub fn model_items(role: ModelRole, models: &ModelStates, enabled: bool) -> Vec<TrayMenuItem> {
    let (state, label) = match (role, models.speech) {
        (ModelRole::Speech, state @ ModelState::Missing(Some(Problem::DoesNotLoad))) => {
            (state, model_speech_download_again(models.speech_bytes))
        }
        (ModelRole::Speech, state) => (state, model_speech_download(models.speech_bytes)),
        (ModelRole::Rewrite, _) => (models.rewrite, model_rewrite_download(models.rewrite_bytes)),
    };
    match state {
        ModelState::Missing(problem) => problem
            .map(|problem| TrayMenuItem::Note(escape_mnemonics(&problem_line(problem))))
            .into_iter()
            .chain([TrayMenuItem::Entry {
                command: TrayCommand::DownloadModel(role),
                text: escape_mnemonics(&label),
                // One asked for while the other one comes waits for it.
                enabled,
            }])
            .collect(),
        ModelState::Downloading(_) | ModelState::Checking | ModelState::Queued => {
            vec![TrayMenuItem::Entry {
                command: TrayCommand::CancelDownload(role),
                text: MODEL_CANCEL_DOWNLOAD.to_owned(),
                enabled: true,
            }]
        }
        ModelState::Unknown | ModelState::Installed | ModelState::NotChosen => Vec::new(),
    }
}

/// What to do about a first dictation that cannot work yet, right under the status line.
fn attention_items(ctx: &TrayStatusContext) -> Vec<TrayMenuItem> {
    if !ctx.engine_available {
        return Vec::new();
    }
    let mut items = Vec::new();
    if mic_is_off(ctx) {
        items.push(TrayMenuItem::Note(
            microphone_advice(ctx.mic_switch).to_owned(),
        ));
        items.push(TrayMenuItem::Entry {
            command: TrayCommand::OpenMicrophoneSettings,
            text: OPEN_MICROPHONE_SETTINGS.to_owned(),
            enabled: true,
        });
    }
    let enabled = !ctx.session_in_progress && !ctx.installing;
    items.extend(model_items(ModelRole::Speech, &ctx.models, enabled));
    items
}

pub fn tray_tooltip(status_label: &str) -> String {
    format!("Onset · {status_label}")
}

/// Whether the menu may change the engine's settings. Not during a dictation: a save on the engine
/// thread would hold it up. Not while setup starts either, which would cut the save off.
pub fn settings_editable(ctx: &TrayStatusContext) -> bool {
    ctx.engine_available && !ctx.starting && !ctx.installing && !ctx.session_in_progress
}

/// Build the native Windows tray popup menu in sentence case.
pub fn build_tray_menu(ctx: &TrayStatusContext) -> Vec<TrayMenuItem> {
    let status = tray_status_label(ctx);
    // The command is fixed when the menu is built. The shortcut can arm or drop while the menu
    // is open, and the item must still do what its label said.
    let (pause_command, pause_label) =
        if ctx.paused || (ctx.engine_available && !ctx.starting && !ctx.hotkey_armed) {
            (TrayCommand::Resume, "Resume Onset")
        } else {
            (TrayCommand::Pause, "Pause Onset")
        };
    let recording_live = ctx.engine_available
        && !ctx.paused
        && matches!(ctx.engine_status, Some(EngineStatus::Recording { .. }));
    let settings_editable = settings_editable(ctx);
    let mode_items: Vec<TrayMenuItem> = ctx
        .menu_settings
        .modes
        .iter()
        .enumerate()
        .map(|(slot, mode)| {
            TrayMenuItem::Radio(TrayRadioItem {
                command: TrayCommand::SelectMode(slot),
                text: mode.label.clone(),
                selected: mode.id == ctx.menu_settings.mode,
                enabled: settings_editable,
            })
        })
        .collect();
    let mut items = Vec::with_capacity(if recording_live { 9 } else { 8 });
    items.push(TrayMenuItem::Status(status));
    items.extend(attention_items(ctx));
    items.push(TrayMenuItem::Separator);
    if recording_live {
        items.push(TrayMenuItem::Action {
            command: TrayCommand::StopDictation,
            label: "Stop dictation",
            enabled: true,
        });
    }
    items.push(TrayMenuItem::Action {
        command: pause_command,
        label: pause_label,
        enabled: ctx.engine_available && !ctx.starting && !ctx.installing,
    });
    items.push(TrayMenuItem::Submenu {
        label: MODE_SUBMENU_LABEL.to_owned(),
        enabled: settings_editable && !mode_items.is_empty(),
        items: mode_items,
    });
    items.push(TrayMenuItem::Action {
        command: TrayCommand::OpenLogFolder,
        label: "Open log folder",
        enabled: ctx.logs_available,
    });
    items.push(TrayMenuItem::Separator);
    items.push(TrayMenuItem::Action {
        command: TrayCommand::OpenWindow,
        label: "Open Onset",
        enabled: !ctx.session_in_progress,
    });
    items.push(TrayMenuItem::Action {
        command: TrayCommand::Quit,
        label: "Quit Onset",
        enabled: true,
    });
    items
}

/// `menu` with the parts read as it opens: the recent dictations under the status line, set off
/// from the actions below, and `settings`, the Settings submenu and what there is to say about
/// updates, under Mode, above "Open log folder".
pub fn tray_menu_as_it_opens(
    menu: &[TrayMenuItem],
    recent: Vec<TrayMenuItem>,
    settings: Vec<TrayMenuItem>,
) -> Vec<TrayMenuItem> {
    let under_status = menu
        .iter()
        .position(|item| matches!(item, TrayMenuItem::Separator))
        .map_or(menu.len(), |separator| separator + 1);
    let log_folder = menu
        .iter()
        .position(|item| {
            matches!(
                item,
                TrayMenuItem::Action {
                    command: TrayCommand::OpenLogFolder,
                    ..
                }
            )
        })
        .unwrap_or(menu.len());
    let mut items = Vec::with_capacity(menu.len() + recent.len() + settings.len() + 1);
    items.extend_from_slice(&menu[..under_status]);
    if !recent.is_empty() {
        items.extend(recent);
        items.push(TrayMenuItem::Separator);
    }
    items.extend_from_slice(&menu[under_status..log_folder]);
    items.extend(settings);
    items.extend_from_slice(&menu[log_folder..]);
    items
}

pub fn build_tray_snapshot(ctx: &TrayStatusContext) -> TraySnapshot {
    let status_label = tray_status_label(ctx);
    let tooltip = tray_tooltip(&status_label);
    let menu = build_tray_menu(ctx);
    TraySnapshot {
        status_label,
        tooltip,
        menu,
    }
}

/// One registry value as stored: its type and its raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegValue {
    pub kind: u32,
    pub data: Vec<u8>,
}

/// The registry values behind the "Launch at login" setting, all under `HKEY_CURRENT_USER`. Each
/// method acts on the one value name the implementation was made for.
pub trait SignInRegistry {
    /// The value in the Run key, or `None` when the value or the key is missing.
    fn read_run_value(&self) -> io::Result<Option<RegValue>>;
    /// Windows' StartupApproved entry for the same name, or `None` when there is none.
    fn read_startup_approved(&self) -> io::Result<Option<RegValue>>;
    /// Writes the value in the Run key as `REG_SZ` text.
    fn write_run_value(&self, data: &str) -> io::Result<()>;
    /// Deletes the value from the Run key. A value that is already gone is not an error.
    fn delete_run_value(&self) -> io::Result<()>;
}

/// The Run value data that starts `exe_path`: the full path in double quotes, as setup writes it.
pub fn run_value_data(exe_path: &str) -> String {
    format!("\"{exe_path}\"")
}

/// The text of a `REG_SZ` or `REG_EXPAND_SZ` value up to its first NUL, or `None` for any other
/// type or for bytes that are not whole UTF-16.
fn registry_text(value: &RegValue) -> Option<String> {
    let (pairs, rest) = value.data.as_chunks::<2>();
    if !matches!(value.kind, REG_SZ_CODE | REG_EXPAND_SZ_CODE) || !rest.is_empty() {
        return None;
    }
    let units: Vec<u16> = pairs
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16(&units).ok()
}

/// Whether the Run value is the quoted `exe_path` and nothing else, ignoring case as Windows
/// paths do.
fn run_value_starts(value: &RegValue, exe_path: &str) -> bool {
    registry_text(value)
        .is_some_and(|text| text.to_lowercase() == run_value_data(exe_path).to_lowercase())
}

/// Whether Windows has the entry turned off in Startup apps or Task Manager. Windows stores a
/// 12-byte `REG_BINARY` whose first byte is 2 when on and 3 when off. An odd first byte counts as
/// off; any other form counts as on, so it never hides an entry that works.
fn turned_off_in_windows(value: &RegValue) -> bool {
    value.kind == REG_BINARY_CODE && value.data.first().is_some_and(|first| first & 1 == 1)
}

/// What the item shows. Checked only when the Run value starts this `Onset.exe` and Windows has
/// not turned the entry off. A failed read or an unknown path shows unchecked.
pub fn start_at_sign_in_checked(registry: &impl SignInRegistry, exe_path: Option<&str>) -> bool {
    let Some(exe_path) = exe_path else {
        return false;
    };
    let starts = matches!(
        registry.read_run_value(),
        Ok(Some(value)) if run_value_starts(&value, exe_path)
    );
    starts
        && match registry.read_startup_approved() {
            Ok(None) => true,
            Ok(Some(value)) => !turned_off_in_windows(&value),
            Err(_) => false,
        }
}

#[derive(Debug)]
pub enum SignInError {
    /// The path of the running `Onset.exe` is unknown, so there is nothing true to write.
    NoExePath,
    Write(io::Error),
    Delete(io::Error),
    /// The Run value was written, but Windows has the entry turned off in Startup apps.
    TurnedOffInWindows,
}

impl SignInError {
    /// The notice shown in the bar and the tray status line.
    pub fn message(&self) -> &'static str {
        match self {
            Self::NoExePath | Self::Write(_) => "Could not set Onset to start when you sign in",
            Self::Delete(_) => "Could not stop Onset from starting when you sign in",
            Self::TurnedOffInWindows => "Onset is off in Startup apps in Windows Settings",
        }
    }
}

/// The notice and the system's reason, for the log.
impl fmt::Display for SignInError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoExePath => write!(f, "{}: the path of Onset.exe is unknown", self.message()),
            Self::Write(err) | Self::Delete(err) => write!(f, "{}: {err}", self.message()),
            Self::TurnedOffInWindows => f.write_str(self.message()),
        }
    }
}

/// Does what the item offered when the menu was built: `enable` writes the Run value for
/// `exe_path`, otherwise deletes it. Windows' own switch is only read, never written.
pub fn set_start_at_sign_in(
    registry: &impl SignInRegistry,
    enable: bool,
    exe_path: Option<&str>,
) -> Result<(), SignInError> {
    if !enable {
        return registry.delete_run_value().map_err(SignInError::Delete);
    }
    let exe_path = exe_path.ok_or(SignInError::NoExePath)?;
    registry
        .write_run_value(&run_value_data(exe_path))
        .map_err(SignInError::Write)?;
    match registry.read_startup_approved() {
        Ok(Some(value)) if turned_off_in_windows(&value) => Err(SignInError::TurnedOffInWindows),
        _ => Ok(()),
    }
}

/// Pixel buffers ready for Win32 `CreateDIBSection` (bottom-up 32-bit BGRA) and
/// `CreateBitmap` (top-down 1-bpp WORD-aligned AND mask) to pass to `CreateIconIndirect`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconBitmapData {
    pub width: u32,
    pub height: u32,
    pub bgra_bottom_up: Vec<[u8; 4]>,
    pub mask_stride: usize,
    pub mask_top_down: Vec<u8>,
}

fn unpremultiply(channel: u8, alpha: u8) -> u8 {
    if alpha == 255 {
        channel
    } else if alpha == 0 {
        0
    } else {
        let a = u32::from(alpha);
        ((u32::from(channel) * 255 + a / 2) / a).min(255) as u8
    }
}

/// Convert a premultiplied top-down RGBA `Pixmap` into buffers for `CreateIconIndirect`.
pub fn pixmap_to_icon_bitmap_data(pixmap: &Pixmap) -> IconBitmapData {
    let width = pixmap.width();
    let height = pixmap.height();
    let w = width as usize;
    let h = height as usize;

    // `CreateBitmap` requires each 1-bpp monochrome scanline to be WORD (16-bit) aligned.
    let mask_stride = w.div_ceil(16) * 2;
    let mut mask_top_down = vec![0u8; mask_stride * h];
    let mut bgra_bottom_up = vec![[0u8; 4]; w * h];

    for y in 0..h {
        let dst_y = h - 1 - y;
        let mask_row = y * mask_stride;
        let dst_row = dst_y * w;
        for x in 0..w {
            let p = pixmap.pixel(x as u32, y as u32).expect("pixel in bounds");
            let a = p.alpha();
            if a == 0 {
                bgra_bottom_up[dst_row + x] = [0, 0, 0, 0];
                mask_top_down[mask_row + (x / 8)] |= 0x80 >> (x % 8);
            } else {
                bgra_bottom_up[dst_row + x] = [
                    unpremultiply(p.blue(), a),
                    unpremultiply(p.green(), a),
                    unpremultiply(p.red(), a),
                    a,
                ];
            }
        }
    }

    IconBitmapData {
        width,
        height,
        bgra_bottom_up,
        mask_stride,
        mask_top_down,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw_pitch_icon;
    use inflect_core::{ModelId, RecordingTrigger};
    use tiny_skia::{Color, PremultipliedColorU8};

    fn base_ctx() -> TrayStatusContext {
        TrayStatusContext {
            engine_available: true,
            logs_available: true,
            starting: false,
            paused: false,
            hotkey_armed: true,
            engine_status: Some(EngineStatus::Ready),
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
        }
    }

    // Failure modes covered:
    // 1. Tray menu omits required entries, uses Title Case instead of sentence case, or makes the
    //    status line clickable.
    // 2. Paused or hotkey-failed state still offers "Pause Onset" instead of "Resume Onset", or
    //    an unavailable engine leaves Pause enabled.
    // 3. Startup problems (NoModel, Microphone denied, shortcut hook refused, engine init failure)
    //    do not appear in the tray status/tooltip.
    // 4. Tooltip overflows 127 UTF-16 code units, drops NUL terminator, or splits a surrogate pair.
    // 5. Single-instance classification treats ERROR_ALREADY_EXISTS or ERROR_ACCESS_DENIED as
    //    acquired instead of exiting quietly.
    // 6. Error-mode merge clears pre-existing bits or omits SEM_FAILCRITICALERRORS /
    //    SEM_NOGPFAULTERRORBOX.
    // 7. Icon bitmap conversion forgets to flip bottom-up, leaves premultiplied alpha halos,
    //    misaligns 1-bpp mask rows at 20px / 24px DPI sizes, or fails to mark transparent pixels.
    // 8. Windows theme registry DWORD 0/1/missing or tray callback triggers are misclassified.
    // 9. "Stop dictation" appears when idle/transcribing/paused or is missing while recording.
    // 10. Tray shows "Ready" or "No speech model" before startup arming finishes instead of
    //     "Starting…".
    // 11. Last dictation/action error or degraded bar error is hidden by Ready status.
    // 12. Keyboard tray activation drops signed negative coordinates, misclassifies (-1, -1)
    //     WM_CONTEXTMENU, or fails to choose NIM_SETFOCUS on cancel / RestorePrevious otherwise.
    // 13. Second launch with a missing host window exits immediately instead of retrying until
    //     the shutting-down instance releases the mutex, or retries forever past the timeout.
    // 14. Windows hotkey label uses macOS names ("Option"/"Command") instead of Windows names.
    // 15. The sign-in switch shows checked for a Run value that starts another
    //     Onset.exe, starts this one without quotes or with arguments, is not text, is cut short,
    //     or could not be read; or shows unchecked because the path differs only in case.
    // 16. Windows has the entry turned off in Startup apps and the item still shows checked, or a
    //     StartupApproved value that is on, missing or in an unknown form hides a working entry.
    // 17. Choosing the item writes anything but REG_SZ "<full path>" with the quotes, writes when
    //     it should delete, reports a value that was already gone as a failure, or stays silent
    //     when the write or delete fails or when Windows will still not start Onset.
    // 18. The Settings submenu is missing from an opened menu, or is not between Mode and
    //     "Open log folder".
    // 19. A recent dictation's menu id is another item's, the status line's, or zero (which
    //     means nothing was chosen); an id maps back to another command; or an id past the
    //     listed dictations copies one.
    // 20. The recent dictations part is not right under the status line, or no separator sets
    //     it off from the actions.

    #[test]
    fn every_menu_command_has_its_own_id_and_maps_back_to_itself() {
        let mut commands = vec![
            TrayCommand::StopDictation,
            TrayCommand::Pause,
            TrayCommand::Resume,
            TrayCommand::CheckForUpdates,
            TrayCommand::RestartToUpdate,
            TrayCommand::OpenReleases,
            TrayCommand::OpenLogFolder,
            TrayCommand::DownloadModel(ModelRole::Speech),
            TrayCommand::DownloadModel(ModelRole::Rewrite),
            TrayCommand::CancelDownload(ModelRole::Speech),
            TrayCommand::CancelDownload(ModelRole::Rewrite),
            TrayCommand::OpenMicrophoneSettings,
            TrayCommand::OpenWindow,
            TrayCommand::Quit,
        ];
        commands.extend((0..RECENT_COUNT).map(TrayCommand::CopyDictation));
        commands.extend((0..MAX_MENU_MODES).map(TrayCommand::SelectMode));
        commands.extend((0..MAX_SETTING_CHANGES).map(TrayCommand::ChangeSetting));
        let ids: Vec<usize> = commands
            .iter()
            .map(|&command| tray_menu_id(command))
            .collect();
        for (&command, &id) in commands.iter().zip(&ids) {
            assert_ne!(id, 0, "{command:?} has the id of nothing chosen");
            assert_ne!(id, IDM_STATUS, "{command:?} has the status line's id");
            assert_eq!(tray_menu_command(id), Some(command), "id {id}");
        }
        let distinct: std::collections::HashSet<usize> = ids.iter().copied().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "two commands share an id: {ids:?}"
        );

        assert_eq!(tray_menu_command(0), None);
        assert_eq!(tray_menu_command(IDM_STATUS), None);
        let last_recent = tray_menu_id(TrayCommand::CopyDictation(RECENT_COUNT - 1));
        assert_eq!(tray_menu_command(last_recent + 1), None);
        let last_mode = tray_menu_id(TrayCommand::SelectMode(MAX_MENU_MODES - 1));
        assert_eq!(tray_menu_command(last_mode + 1), None);
        let last_change = tray_menu_id(TrayCommand::ChangeSetting(MAX_SETTING_CHANGES - 1));
        assert_eq!(tray_menu_command(last_change + 1), None);
    }

    fn mode_item(slot: usize, text: &str, selected: bool, enabled: bool) -> TrayMenuItem {
        TrayMenuItem::Radio(TrayRadioItem {
            command: TrayCommand::SelectMode(slot),
            text: text.to_owned(),
            selected,
            enabled,
        })
    }

    fn mode_submenu(selected: usize, enabled: bool) -> TrayMenuItem {
        TrayMenuItem::Submenu {
            label: "Mode".to_owned(),
            enabled,
            items: ["Casual", "Clean", "Professional", "Prompt"]
                .into_iter()
                .enumerate()
                .map(|(slot, name)| mode_item(slot, name, slot == selected, enabled))
                .collect(),
        }
    }

    #[test]
    fn the_mode_submenu_follows_the_settings_and_is_disabled_during_a_dictation() {
        assert!(build_tray_menu(&base_ctx()).contains(&mode_submenu(1, true)));
        assert!(settings_editable(&base_ctx()));

        let paused = TrayStatusContext {
            paused: true,
            hotkey_armed: false,
            menu_settings: MenuSettings::from_settings(&inflect_core::Settings {
                mode: inflect_core::ModeId::prompt(),
                ..inflect_core::Settings::default()
            }),
            ..base_ctx()
        };
        assert!(build_tray_menu(&paused).contains(&mode_submenu(3, true)));
        assert!(settings_editable(&paused));

        // No save may run on the engine thread in the middle of a dictation.
        for ctx in [
            TrayStatusContext {
                session_in_progress: true,
                engine_status: Some(EngineStatus::Recording {
                    trigger: RecordingTrigger::Hold,
                }),
                ..base_ctx()
            },
            TrayStatusContext {
                starting: true,
                ..base_ctx()
            },
            TrayStatusContext {
                engine_available: false,
                ..base_ctx()
            },
        ] {
            assert!(build_tray_menu(&ctx).contains(&mode_submenu(1, false)));
            assert!(!settings_editable(&ctx));
        }

        for cmd in [TrayCommand::SelectMode(0), TrayCommand::ChangeSetting(0)] {
            assert_eq!(
                decide_post_menu_focus(TrayTriggerSource::Pointer, Some(cmd), true, true),
                PostMenuFocusAction::RestorePrevious
            );
        }
    }

    #[test]
    fn an_opened_menu_has_the_recent_part_under_the_status_line_and_settings_under_mode() {
        let recent = vec![
            TrayMenuItem::Entry {
                command: TrayCommand::CopyDictation(0),
                text: "Hello.\t9:03".to_owned(),
                enabled: true,
            },
            TrayMenuItem::Note("Your first dictation will appear here.".to_owned()),
        ];
        let settings = vec![TrayMenuItem::Submenu {
            label: "Settings".to_owned(),
            enabled: true,
            items: Vec::new(),
        }];
        let recording = TrayStatusContext {
            engine_status: Some(EngineStatus::Recording {
                trigger: RecordingTrigger::Hold,
            }),
            ..base_ctx()
        };
        let broken = TrayStatusContext {
            engine_available: false,
            logs_available: false,
            startup_error: Some("settings.json is corrupt".to_owned()),
            ..base_ctx()
        };
        for ctx in [base_ctx(), recording, broken] {
            let menu = build_tray_menu(&ctx);
            let items = tray_menu_as_it_opens(&menu, recent.clone(), settings.clone());
            assert_eq!(items[..2], menu[..2], "status line, then a separator");
            assert_eq!(items[2..4], recent[..]);
            assert_eq!(items[4], TrayMenuItem::Separator);
            let at = items
                .iter()
                .position(|item| *item == settings[0])
                .expect("Settings is in every opened menu");
            assert!(matches!(
                &items[at - 1],
                TrayMenuItem::Submenu { label, .. } if label == "Mode"
            ));
            assert!(matches!(
                items[at + 1],
                TrayMenuItem::Action {
                    command: TrayCommand::OpenLogFolder,
                    ..
                }
            ));
            let mut rest = items[5..].to_vec();
            rest.remove(at - 5);
            assert_eq!(rest, menu[2..], "every other item keeps its place");
            assert_eq!(tray_menu_as_it_opens(&menu, Vec::new(), Vec::new()), menu);
        }
    }

    #[test]
    fn tray_menu_shows_stop_dictation_only_while_recording_and_shows_starting_before_arm() {
        let starting = build_tray_snapshot(&TrayStatusContext {
            engine_available: false,
            starting: true,
            hotkey_armed: false,
            engine_status: None,
            ..base_ctx()
        });
        assert_eq!(starting.status_label, "Starting…");
        assert_eq!(starting.tooltip, "Onset · Starting…");
        assert!(!starting.menu.iter().any(|item| matches!(
            item,
            TrayMenuItem::Action {
                command: TrayCommand::StopDictation,
                ..
            }
        )));

        // Even after status arrives, tooltip stays "Starting…" until arming resolves.
        let pre_arm = build_tray_snapshot(&TrayStatusContext {
            engine_available: true,
            starting: true,
            hotkey_armed: false,
            engine_status: Some(EngineStatus::Ready),
            ..base_ctx()
        });
        assert_eq!(pre_arm.status_label, "Starting…");

        // Recording adds "Stop dictation" in sentence case.
        let recording = build_tray_snapshot(&TrayStatusContext {
            engine_status: Some(EngineStatus::Recording {
                trigger: RecordingTrigger::HandsFree,
            }),
            ..base_ctx()
        });
        assert_eq!(recording.status_label, "Listening");
        assert!(recording.menu.contains(&TrayMenuItem::Action {
            command: TrayCommand::StopDictation,
            label: "Stop dictation",
            enabled: true,
        }));

        // Idle, Transcribing, and Paused must not show "Stop dictation".
        for ctx in [
            base_ctx(),
            TrayStatusContext {
                engine_status: Some(EngineStatus::Transcribing),
                ..base_ctx()
            },
            TrayStatusContext {
                paused: true,
                engine_status: Some(EngineStatus::Recording {
                    trigger: RecordingTrigger::Hold,
                }),
                ..base_ctx()
            },
        ] {
            let snap = build_tray_snapshot(&ctx);
            assert!(!snap.menu.iter().any(|item| matches!(
                item,
                TrayMenuItem::Action {
                    command: TrayCommand::StopDictation,
                    ..
                }
            )));
        }
    }

    #[test]
    fn tray_status_surfaces_last_error_and_degraded_bar_status() {
        let with_err = build_tray_snapshot(&TrayStatusContext {
            last_error: Some("Transcription timed out. Try again.".to_owned()),
            ..base_ctx()
        });
        assert_eq!(with_err.status_label, "Error: Transcription timed out");
        assert_eq!(with_err.tooltip, "Onset · Error: Transcription timed out");

        // ActionError during a live recording appears in the tray status line and keeps Stop.
        let rec_action_err = build_tray_snapshot(&TrayStatusContext {
            engine_status: Some(EngineStatus::Recording {
                trigger: RecordingTrigger::HandsFree,
            }),
            last_error: Some("Could not open log folder".to_owned()),
            ..base_ctx()
        });
        assert_eq!(
            rec_action_err.status_label,
            "Error: Could not open log folder"
        );
        assert!(rec_action_err.menu.contains(&TrayMenuItem::Action {
            command: TrayCommand::StopDictation,
            label: "Stop dictation",
            enabled: true,
        }));

        // Degraded bar shows in tray when idle and during recording.
        let idle_bar_err = build_tray_snapshot(&TrayStatusContext {
            bar_error: Some("No usable font in the Windows Fonts folder".to_owned()),
            ..base_ctx()
        });
        assert_eq!(
            idle_bar_err.status_label,
            "Bar unavailable: No usable font in the Windows Fonts folder"
        );

        let rec_bar_err = build_tray_snapshot(&TrayStatusContext {
            engine_status: Some(EngineStatus::Recording {
                trigger: RecordingTrigger::Hold,
            }),
            bar_error: Some("UpdateLayeredWindow failed".to_owned()),
            ..base_ctx()
        });
        assert_eq!(rec_bar_err.status_label, "Listening (bar unavailable)");
        assert!(rec_bar_err.menu.contains(&TrayMenuItem::Action {
            command: TrayCommand::StopDictation,
            label: "Stop dictation",
            enabled: true,
        }));
    }

    #[test]
    fn tray_trigger_and_post_menu_focus_handle_keyboard_signed_coords_and_restore() {
        // v4 NIN_KEYSELECT with negative X on left secondary monitor (-320, 1050).
        let x: i16 = -320;
        let y: i16 = 1050;
        let wparam = (usize::from(y as u16) << 16) | usize::from(x as u16);
        let lparam = (1isize << 16) | NIN_KEYSELECT_CODE as isize;
        assert_eq!(
            classify_tray_trigger(wparam, lparam),
            Some(TrayMenuTrigger {
                ask: TrayAsk::Window,
                source: TrayTriggerSource::Keyboard,
                anchor: Some((-320, 1050)),
            })
        );

        // v4 WM_CONTEXTMENU from Shift+F10 / Apps key sends (-1, -1) -> keyboard, no anchor.
        let neg_one_wparam = 0xFFFF_FFFFusize;
        let ctx_lparam = (1isize << 16) | WM_CONTEXTMENU_CODE as isize;
        assert_eq!(
            classify_tray_trigger(neg_one_wparam, ctx_lparam),
            Some(TrayMenuTrigger {
                ask: TrayAsk::Menu,
                source: TrayTriggerSource::Keyboard,
                anchor: None,
            })
        );

        // Pointer right-click uses cursor fallback (anchor None) or explicit coords.
        assert_eq!(
            classify_tray_trigger(0, WM_RBUTTONUP_CODE as isize),
            Some(TrayMenuTrigger {
                ask: TrayAsk::Menu,
                source: TrayTriggerSource::Pointer,
                anchor: None,
            })
        );
        assert_eq!(classify_tray_trigger(0, 0x0200), None);

        // Icon rect midpoint handles negative coordinates cleanly.
        assert_eq!(anchor_from_rect(-200, 1000, -176, 1024), (-188, 1012));

        // Post-menu focus decisions.
        assert_eq!(
            decide_post_menu_focus(TrayTriggerSource::Keyboard, None, true, true),
            PostMenuFocusAction::NotifyIconSetFocus
        );
        assert_eq!(
            decide_post_menu_focus(TrayTriggerSource::Pointer, None, true, true),
            PostMenuFocusAction::RestorePrevious
        );
        assert_eq!(
            decide_post_menu_focus(
                TrayTriggerSource::Pointer,
                Some(TrayCommand::Pause),
                true,
                true,
            ),
            PostMenuFocusAction::RestorePrevious
        );
        // If user clicked another app (host no longer foreground), never steal focus back.
        assert_eq!(
            decide_post_menu_focus(TrayTriggerSource::Pointer, None, false, true),
            PostMenuFocusAction::None
        );
        assert_eq!(
            decide_post_menu_focus(TrayTriggerSource::Keyboard, None, false, true),
            PostMenuFocusAction::None
        );
        // Quit and OpenLogFolder do not restore previous foreground.
        assert_eq!(
            decide_post_menu_focus(
                TrayTriggerSource::Pointer,
                Some(TrayCommand::OpenLogFolder),
                true,
                true,
            ),
            PostMenuFocusAction::None
        );
        assert_eq!(
            decide_post_menu_focus(
                TrayTriggerSource::Pointer,
                Some(TrayCommand::Quit),
                true,
                true,
            ),
            PostMenuFocusAction::None
        );
        assert_eq!(
            decide_post_menu_focus(TrayTriggerSource::Pointer, None, true, false),
            PostMenuFocusAction::None
        );
    }

    #[test]
    fn relaunch_decision_and_windows_hotkey_label_handle_all_cases() {
        use std::time::Duration;

        let timeout = Duration::from_secs(8);
        let step = |outcome, existing, elapsed| {
            classify_relaunch_step(outcome, existing, elapsed, timeout)
        };
        use ExistingInstance::{Acknowledged, NoWindow, Refused, Unanswered};
        use SingleInstanceOutcome::{Acquired, AlreadyRunning, Failed};

        assert_eq!(
            step(Acquired, NoWindow, Duration::ZERO),
            RelaunchStep::Start
        );
        assert_eq!(
            step(AlreadyRunning, Acknowledged, Duration::ZERO),
            RelaunchStep::ExitNotified
        );
        // An instance past its message loop still holds the mutex for a moment.
        assert_eq!(
            step(AlreadyRunning, NoWindow, Duration::from_millis(500)),
            RelaunchStep::Retry
        );
        assert_eq!(
            step(AlreadyRunning, NoWindow, timeout),
            RelaunchStep::ExitFailure(None)
        );
        // A window that does not take the request is not a running Onset: the launch must not
        // report success and leave the user with nothing on screen.
        for unconfirmed in [Refused, Unanswered] {
            assert_eq!(
                step(AlreadyRunning, unconfirmed, Duration::ZERO),
                RelaunchStep::Retry
            );
            assert_eq!(
                step(AlreadyRunning, unconfirmed, timeout),
                RelaunchStep::ExitFailure(None)
            );
        }
        assert_eq!(
            step(Failed(6), NoWindow, Duration::ZERO),
            RelaunchStep::ExitFailure(Some(6))
        );

        assert_eq!(
            windows_hotkey_label(&inflect_core::HotkeyBinding::right_control()),
            "Right Ctrl"
        );
        assert_eq!(
            windows_hotkey_label(&inflect_core::HotkeyBinding::parse("LeftOption+Space").unwrap()),
            "Left Alt + Space"
        );
        assert_eq!(
            format_shell_log_line(1234, "bar", "line one\nline two\r\n"),
            "1234 [bar] line one line two\n"
        );
    }

    #[test]
    fn tray_menu_has_sentence_case_labels_disabled_status_and_correct_pause_toggle() {
        let ready = build_tray_snapshot(&base_ctx());
        assert_eq!(ready.status_label, "Ready");
        assert_eq!(ready.tooltip, "Onset · Ready");
        assert_eq!(
            ready.menu,
            vec![
                TrayMenuItem::Status("Ready".to_owned()),
                TrayMenuItem::Separator,
                TrayMenuItem::Action {
                    command: TrayCommand::Pause,
                    label: "Pause Onset",
                    enabled: true,
                },
                mode_submenu(1, true),
                TrayMenuItem::Action {
                    command: TrayCommand::OpenLogFolder,
                    label: "Open log folder",
                    enabled: true,
                },
                TrayMenuItem::Separator,
                TrayMenuItem::Action {
                    command: TrayCommand::OpenWindow,
                    label: "Open Onset",
                    enabled: true,
                },
                TrayMenuItem::Action {
                    command: TrayCommand::Quit,
                    label: "Quit Onset",
                    enabled: true,
                },
            ]
        );

        let paused = build_tray_snapshot(&TrayStatusContext {
            paused: true,
            hotkey_armed: false,
            ..base_ctx()
        });
        assert_eq!(paused.status_label, "Paused");
        assert_eq!(paused.tooltip, "Onset · Paused");
        assert!(paused.menu.contains(&TrayMenuItem::Action {
            command: TrayCommand::Resume,
            label: "Resume Onset",
            enabled: true,
        }));

        // When shortcut hook failed at startup, Resume Onset lets the user retry arming.
        let hook_failed = build_tray_snapshot(&TrayStatusContext {
            hotkey_armed: false,
            hotkey_error: Some("Hook refused. Check security software.".to_owned()),
            ..base_ctx()
        });
        assert_eq!(
            hook_failed.status_label,
            "Shortcut unavailable: Hook refused"
        );
        assert_eq!(
            hook_failed.tooltip,
            "Onset · Shortcut unavailable: Hook refused"
        );
        assert!(hook_failed.menu.contains(&TrayMenuItem::Action {
            command: TrayCommand::Resume,
            label: "Resume Onset",
            enabled: true,
        }));

        // When engine itself failed to initialize, Pause is disabled, Quit stays enabled.
        let broken = build_tray_snapshot(&TrayStatusContext {
            engine_available: false,
            logs_available: false,
            hotkey_armed: false,
            startup_error: Some("settings.json is corrupt.\nCheck disk.".to_owned()),
            ..base_ctx()
        });
        assert_eq!(broken.status_label, "Error: settings.json is corrupt");
        assert!(broken.menu.contains(&TrayMenuItem::Action {
            command: TrayCommand::Pause,
            label: "Pause Onset",
            enabled: false,
        }));
        assert!(broken.menu.contains(&TrayMenuItem::Action {
            command: TrayCommand::OpenLogFolder,
            label: "Open log folder",
            enabled: false,
        }));
        assert!(broken.menu.contains(&TrayMenuItem::Action {
            command: TrayCommand::Quit,
            label: "Quit Onset",
            enabled: true,
        }));
    }

    const EXE: &str = r"C:\Users\Émile\AppData\Local\Programs\Onset\Onset.exe";

    fn text_value(kind: u32, text: &str, nul: bool) -> RegValue {
        let mut data: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        if nul {
            data.extend([0, 0]);
        }
        RegValue { kind, data }
    }

    fn sz(text: &str) -> RegValue {
        text_value(REG_SZ_CODE, text, true)
    }

    fn approved(first: u8) -> RegValue {
        let mut data = vec![first, 0, 0, 0];
        data.extend(if first & 1 == 1 { [0x5a; 8] } else { [0; 8] });
        RegValue {
            kind: REG_BINARY_CODE,
            data,
        }
    }

    #[derive(Default)]
    struct FakeRegistry {
        run: std::cell::RefCell<Option<RegValue>>,
        approved: Option<RegValue>,
        run_read_fails: bool,
        approved_read_fails: bool,
        write_fails: bool,
        delete_fails: bool,
        writes: std::cell::RefCell<Vec<String>>,
    }

    impl FakeRegistry {
        fn with_run(run: Option<RegValue>) -> Self {
            Self {
                run: std::cell::RefCell::new(run),
                ..Self::default()
            }
        }
    }

    fn denied() -> io::Error {
        io::Error::from(io::ErrorKind::PermissionDenied)
    }

    impl SignInRegistry for FakeRegistry {
        fn read_run_value(&self) -> io::Result<Option<RegValue>> {
            if self.run_read_fails {
                return Err(denied());
            }
            Ok(self.run.borrow().clone())
        }

        fn read_startup_approved(&self) -> io::Result<Option<RegValue>> {
            if self.approved_read_fails {
                return Err(denied());
            }
            Ok(self.approved.clone())
        }

        fn write_run_value(&self, data: &str) -> io::Result<()> {
            if self.write_fails {
                return Err(denied());
            }
            self.writes.borrow_mut().push(data.to_owned());
            *self.run.borrow_mut() = Some(sz(data));
            Ok(())
        }

        fn delete_run_value(&self) -> io::Result<()> {
            if self.delete_fails {
                return Err(denied());
            }
            *self.run.borrow_mut() = None;
            Ok(())
        }
    }

    #[test]
    fn sign_in_item_is_checked_only_when_the_run_value_starts_this_onset_exe() {
        let quoted = format!("\"{EXE}\"");
        let mut cut_short = sz(&quoted).data;
        cut_short.truncate(cut_short.len() - 3);
        let runs: [(Option<RegValue>, bool, &str); 13] = [
            (None, false, "no Run value"),
            (Some(sz(&quoted)), true, "the value setup writes"),
            (
                Some(sz(&quoted.to_uppercase())),
                true,
                "the same path in another case",
            ),
            (
                Some(text_value(REG_SZ_CODE, &quoted, false)),
                true,
                "text stored without its closing NUL",
            ),
            (
                Some(text_value(REG_EXPAND_SZ_CODE, &quoted, true)),
                true,
                "the same text as REG_EXPAND_SZ",
            ),
            (Some(sz(EXE)), false, "the path without quotes"),
            (
                Some(sz(&format!("{quoted} --hidden"))),
                false,
                "the path with an argument",
            ),
            (
                Some(sz(r#""C:\Program Files\Onset\Onset.exe""#)),
                false,
                "another Onset.exe",
            ),
            (
                Some(sz(&quoted.replace('\\', "/"))),
                false,
                "the path with forward slashes",
            ),
            (
                Some(RegValue {
                    kind: REG_BINARY_CODE,
                    data: sz(&quoted).data,
                }),
                false,
                "the text stored as binary",
            ),
            (
                Some(RegValue {
                    kind: REG_SZ_CODE,
                    data: cut_short,
                }),
                false,
                "text cut in the middle of a character",
            ),
            (
                Some(RegValue {
                    kind: REG_SZ_CODE,
                    data: vec![0x00, 0xd8, 0, 0],
                }),
                false,
                "text that is not valid UTF-16",
            ),
            (Some(sz("")), false, "an empty value"),
        ];
        for (run, want, case) in runs {
            let registry = FakeRegistry::with_run(run);
            assert_eq!(
                start_at_sign_in_checked(&registry, Some(EXE)),
                want,
                "{case}"
            );
        }

        let setup_wrote = || FakeRegistry::with_run(Some(sz(&quoted)));
        let unreadable = FakeRegistry {
            run_read_fails: true,
            ..setup_wrote()
        };
        assert!(!start_at_sign_in_checked(&unreadable, Some(EXE)));
        assert!(!start_at_sign_in_checked(&setup_wrote(), None));

        // Windows' own switch. 2 is on and 3 is off as Settings and Task Manager write it; an odd
        // first byte is off. A missing entry or one in another form leaves the Run value in charge.
        let approvals: [(Option<RegValue>, bool, &str); 7] = [
            (None, true, "no StartupApproved entry"),
            (Some(approved(2)), true, "turned on"),
            (Some(approved(6)), true, "turned on, 6"),
            (Some(approved(3)), false, "turned off in Task Manager"),
            (Some(approved(7)), false, "turned off, 7"),
            (
                Some(RegValue {
                    kind: REG_BINARY_CODE,
                    data: Vec::new(),
                }),
                true,
                "an empty binary value",
            ),
            (
                Some(RegValue {
                    kind: 4,
                    data: vec![3, 0, 0, 0],
                }),
                true,
                "a DWORD, not the form Windows writes",
            ),
        ];
        for (entry, want, case) in approvals {
            let registry = FakeRegistry {
                approved: entry,
                ..setup_wrote()
            };
            assert_eq!(
                start_at_sign_in_checked(&registry, Some(EXE)),
                want,
                "{case}"
            );
        }
        let approval_unreadable = FakeRegistry {
            approved_read_fails: true,
            ..setup_wrote()
        };
        assert!(!start_at_sign_in_checked(&approval_unreadable, Some(EXE)));
    }

    #[test]
    fn choosing_the_sign_in_item_writes_the_quoted_path_or_deletes_it() {
        let quoted = format!("\"{EXE}\"");
        assert_eq!(run_value_data(EXE), quoted);

        // Turning it on writes exactly what setup writes, over a value for another Onset.exe too.
        for before in [None, Some(sz(r#""C:\Old\Onset.exe""#))] {
            let registry = FakeRegistry::with_run(before);
            assert!(set_start_at_sign_in(&registry, true, Some(EXE)).is_ok());
            assert_eq!(*registry.writes.borrow(), [quoted.as_str()]);
            assert_eq!(*registry.run.borrow(), Some(sz(&quoted)));
            assert!(start_at_sign_in_checked(&registry, Some(EXE)));
        }

        // Turning it off deletes the value; one that is already gone is no failure.
        for before in [Some(sz(&quoted)), None] {
            let registry = FakeRegistry::with_run(before);
            assert!(set_start_at_sign_in(&registry, false, Some(EXE)).is_ok());
            assert!(registry.writes.borrow().is_empty());
            assert_eq!(*registry.run.borrow(), None);
            assert!(!start_at_sign_in_checked(&registry, Some(EXE)));
        }

        let write_fails = FakeRegistry {
            write_fails: true,
            ..FakeRegistry::default()
        };
        let err = set_start_at_sign_in(&write_fails, true, Some(EXE)).unwrap_err();
        assert!(matches!(err, SignInError::Write(_)));
        assert_eq!(
            err.message(),
            "Could not set Onset to start when you sign in"
        );
        assert!(
            err.to_string().contains("Could not set Onset")
                && err.to_string().contains(&denied().to_string()),
            "the log line keeps the system's reason: {err}"
        );

        let delete_fails = FakeRegistry {
            delete_fails: true,
            ..FakeRegistry::with_run(Some(sz(&quoted)))
        };
        let err = set_start_at_sign_in(&delete_fails, false, Some(EXE)).unwrap_err();
        assert!(matches!(err, SignInError::Delete(_)));
        assert_eq!(
            err.message(),
            "Could not stop Onset from starting when you sign in"
        );
        assert_eq!(*delete_fails.run.borrow(), Some(sz(&quoted)));

        // Without the path of this Onset.exe there is nothing true to write.
        let no_path = FakeRegistry::default();
        let err = set_start_at_sign_in(&no_path, true, None).unwrap_err();
        assert!(matches!(err, SignInError::NoExePath));
        assert_eq!(
            err.message(),
            "Could not set Onset to start when you sign in"
        );
        assert!(no_path.writes.borrow().is_empty());

        // Windows has it turned off: the value is written, and the notice says where to turn it on.
        let turned_off = FakeRegistry {
            approved: Some(approved(3)),
            ..FakeRegistry::default()
        };
        let err = set_start_at_sign_in(&turned_off, true, Some(EXE)).unwrap_err();
        assert!(matches!(err, SignInError::TurnedOffInWindows));
        assert_eq!(
            err.message(),
            "Onset is off in Startup apps in Windows Settings"
        );
        assert_eq!(*turned_off.run.borrow(), Some(sz(&quoted)));
        assert!(!start_at_sign_in_checked(&turned_off, Some(EXE)));
    }

    #[test]
    fn tray_status_covers_all_engine_states_and_active_confirmations() {
        let cases = [
            (EngineStatus::NoModel, true, None, "No speech model"),
            (
                EngineStatus::NeedsPermission(PermissionKind::Microphone),
                true,
                None,
                "Microphone access is off",
            ),
            (
                EngineStatus::NeedsPermission(PermissionKind::Accessibility),
                true,
                None,
                "Accessibility is off",
            ),
            (
                EngineStatus::NeedsPermission(PermissionKind::InputMonitoring),
                true,
                None,
                "Input monitoring is off",
            ),
            (
                EngineStatus::LoadingModel(ModelId::new("cohere")),
                true,
                None,
                "Loading model…",
            ),
            (
                EngineStatus::Recording {
                    trigger: RecordingTrigger::Hold,
                },
                true,
                None,
                "Listening",
            ),
            (EngineStatus::Transcribing, true, None, "Transcribing…"),
            (EngineStatus::Polishing, true, None, "Rewriting…"),
            (EngineStatus::Delivering, true, None, "Inserting…"),
            (EngineStatus::Delivering, false, None, "Copying…"),
            (
                EngineStatus::Ready,
                true,
                Some(TrayConfirmation::Inserted(Some("Notepad".to_owned()))),
                "Inserted in Notepad",
            ),
            (
                EngineStatus::Ready,
                true,
                Some(TrayConfirmation::Inserted(None)),
                "Text inserted",
            ),
            (
                EngineStatus::Ready,
                true,
                Some(TrayConfirmation::Copied),
                "Copied to clipboard",
            ),
        ];
        for (status, paste_at_cursor, active_confirmation, expected) in cases {
            let label = tray_status_label(&TrayStatusContext {
                engine_status: Some(status),
                paste_at_cursor,
                active_confirmation,
                ..base_ctx()
            });
            assert_eq!(label, expected);
        }
    }

    #[test]
    fn encode_wide_fixed_terminates_and_never_splits_surrogate_pairs() {
        // 126 ASCII chars + 1 emoji (2 UTF-16 units) = 128 units; buffer holds 127 + NUL,
        // so the emoji must be omitted rather than writing a lone high surrogate at index 126.
        let mut s = "a".repeat(126);
        s.push('😀');
        let encoded = encode_wide_fixed::<TRAY_TIP_MAX_UTF16>(&s);
        assert_eq!(encoded[126], 0);
        assert_eq!(encoded[127], 0);
        let nul_pos = encoded.iter().position(|&u| u == 0).unwrap();
        assert_eq!(nul_pos, 126);
        assert_eq!(
            String::from_utf16(&encoded[..nul_pos]).unwrap(),
            "a".repeat(126)
        );

        // 125 ASCII chars + 1 emoji = 127 units + NUL: fits cleanly.
        let mut fits = "b".repeat(125);
        fits.push('😀');
        let encoded = encode_wide_fixed::<TRAY_TIP_MAX_UTF16>(&fits);
        assert_eq!(encoded[127], 0);
        assert_eq!(String::from_utf16(&encoded[..127]).unwrap(), fits);
    }

    #[test]
    fn single_instance_and_error_mode_classifications_handle_all_win32_outcomes() {
        assert_eq!(
            classify_mutex_result(true, 0),
            SingleInstanceOutcome::Acquired
        );
        assert_eq!(
            classify_mutex_result(true, ERROR_ALREADY_EXISTS_CODE),
            SingleInstanceOutcome::AlreadyRunning
        );
        assert_eq!(
            classify_mutex_result(false, ERROR_ACCESS_DENIED_CODE),
            SingleInstanceOutcome::AlreadyRunning
        );
        assert_eq!(
            classify_mutex_result(false, 8),
            SingleInstanceOutcome::Failed(8)
        );

        assert_eq!(merge_error_mode(0), 0x0003);
        assert_eq!(merge_error_mode(0x8000), 0x8003);
        assert_eq!(
            merge_error_mode(0x0001) & SUPPRESSED_ERROR_MODE_FLAGS,
            SUPPRESSED_ERROR_MODE_FLAGS
        );
    }

    #[test]
    fn icon_bitmap_conversion_flips_rows_unpremultiplies_and_word_aligns_mask() {
        // Test 20x20 (125% DPI): 20 bits requires 4-byte WORD-aligned mask stride, NOT 3 bytes.
        let pixmap = draw_pitch_icon(20, Theme::Dark).unwrap();
        let data = pixmap_to_icon_bitmap_data(&pixmap);
        assert_eq!((data.width, data.height), (20, 20));
        assert_eq!(data.mask_stride, 4);
        assert_eq!(data.mask_top_down.len(), 80);
        assert_eq!(data.bgra_bottom_up.len(), 400);
        // Top-left pixel (0, 0) is transparent -> mask bit 7 of byte 0 must be 1.
        assert_eq!(data.mask_top_down[0] & 0x80, 0x80);
        // Bottom-up color row for y=0 is row 19 -> pixel (0, 0) is at index 19*20.
        assert_eq!(data.bgra_bottom_up[19 * 20], [0, 0, 0, 0]);

        // Synthetic 2x2 image to verify vertical flip + unpremultiplication + BGR swap.
        let mut tiny = Pixmap::new(2, 2).unwrap();
        tiny.fill(Color::TRANSPARENT);
        // Top-left (0, 0): 50% alpha pure red -> premultiplied RGBA = (128, 0, 0, 128).
        tiny.pixels_mut()[0] = PremultipliedColorU8::from_rgba(128, 0, 0, 128).unwrap();
        // Bottom-right (1, 1): opaque blue -> RGBA = (0, 0, 255, 255).
        tiny.pixels_mut()[3] = PremultipliedColorU8::from_rgba(0, 0, 255, 255).unwrap();
        let converted = pixmap_to_icon_bitmap_data(&tiny);
        assert_eq!(converted.mask_stride, 2);
        // Bottom-up row 0 holds source y=1: [(1,0)=transparent, (1,1)=opaque blue in BGRA].
        assert_eq!(converted.bgra_bottom_up[0], [0, 0, 0, 0]);
        assert_eq!(converted.bgra_bottom_up[1], [255, 0, 0, 255]);
        // Bottom-up row 1 holds source y=0: [(0,0)=unpremultiplied red [0,0,255,128], (0,1)=transparent].
        assert_eq!(converted.bgra_bottom_up[2], [0, 0, 255, 128]);
        assert_eq!(converted.bgra_bottom_up[3], [0, 0, 0, 0]);
        // Mask top-down row 0: x=0 opaque (0), x=1 transparent (1) -> 0b0100_0000 = 0x40.
        assert_eq!(converted.mask_top_down[0], 0x40);
        // Mask top-down row 1: x=0 transparent (1), x=1 opaque (0) -> 0b1000_0000 = 0x80.
        assert_eq!(converted.mask_top_down[2], 0x80);
    }

    #[test]
    fn theme_metric_and_tray_trigger_helpers_handle_boundaries() {
        assert_eq!(theme_from_light_dword(Some(0), Theme::Light), Theme::Dark);
        assert_eq!(theme_from_light_dword(Some(1), Theme::Dark), Theme::Light);
        assert_eq!(theme_from_light_dword(None, Theme::Light), Theme::Light);
        assert_eq!(theme_from_light_dword(None, Theme::Dark), Theme::Dark);

        assert_eq!(icon_size_for_metric(0), 16);
        assert_eq!(icon_size_for_metric(-4), 16);
        assert_eq!(icon_size_for_metric(12), 16);
        assert_eq!(icon_size_for_metric(24), 24);
        assert_eq!(icon_size_for_metric(512), 128);
    }

    // Failure mode: a left click or Enter on the icon opens the menu and not the window, a right
    // click opens the window, or moving the pointer over the icon opens something.
    #[test]
    fn a_click_asks_for_the_window_and_a_right_click_for_the_menu() {
        let ask = |event: u32| {
            // With the icon's number in the high word, as `NOTIFYICON_VERSION_4` sends it.
            let lparam = (1 << 16) | event as isize;
            classify_tray_trigger(0, lparam).map(|trigger| trigger.ask)
        };
        for click in [WM_LBUTTONUP_CODE, NIN_SELECT_CODE, NIN_KEYSELECT_CODE] {
            assert_eq!(ask(click), Some(TrayAsk::Window), "{click:#x}");
        }
        for click in [WM_RBUTTONUP_CODE, WM_CONTEXTMENU_CODE] {
            assert_eq!(ask(click), Some(TrayAsk::Menu), "{click:#x}");
        }
        assert_eq!(ask(0x0200), None);
    }
}
