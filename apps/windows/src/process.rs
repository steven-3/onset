//! Thin Win32 process setup, single-instance mutex, crash log writer, theme lookup, and shell helpers.

use crate::Theme;
use crate::shutdown::NORMAL_QUIT_TIMEOUT;
use crate::tray_model::{
    ExistingInstance, RelaunchStep, SHOW_EXISTING_MESSAGE_NAME, SINGLE_INSTANCE_MUTEX_NAME,
    SingleInstanceOutcome, TRAY_WINDOW_CLASS, classify_mutex_result, classify_relaunch_step,
    format_shell_log_line, merge_error_mode, theme_from_light_dword,
};
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, GetLastError, HANDLE, LRESULT};
use windows_sys::Win32::System::Diagnostics::Debug::{GetErrorMode, SetErrorMode};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    ProcessPowerThrottling, SetProcessInformation,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, RegisterWindowMessageW,
    SMTO_ABORTIFHUNG, SW_SHOWNORMAL, SendMessageTimeoutW,
};
use windows_sys::core::w;

const PERSONALIZE_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const CRASH_LOG_FILENAME: &str = "onset-crash.log";
/// How long a new launch waits for an instance that is quitting. It must outlast that
/// instance's whole quit budget, or a quick relaunch gives up just before the mutex is free.
const RELAUNCH_WAIT_TIMEOUT: Duration = NORMAL_QUIT_TIMEOUT.saturating_add(Duration::from_secs(3));
/// How long one "show yourself" request may wait for the running instance to answer.
const SHOW_EXISTING_REPLY_TIMEOUT_MS: u32 = 500;
/// The running instance's answer to the "show yourself" request while it is active.
pub(crate) const SHOW_EXISTING_ACK: LRESULT = 1;
const RELAUNCH_POLL_INTERVAL: Duration = Duration::from_millis(50);

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn crash_log_path(logs_dir: Option<&Path>) -> PathBuf {
    match logs_dir {
        Some(dir) => dir.join(CRASH_LOG_FILENAME),
        None => std::env::temp_dir().join(CRASH_LOG_FILENAME),
    }
}

/// Append one timestamped diagnostic line to `<logs>/onset-crash.log`. Never panics.
pub fn append_shell_log(logs_dir: Option<&Path>, category: &str, message: &str) {
    let path = crash_log_path(logs_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let line = format_shell_log_line(epoch_ms(), category, message);
        let _ = file.write_all(line.as_bytes());
        let _ = file.flush();
    }
}

/// Install a process-wide panic hook that appends crash details to `<logs>/onset-crash.log`.
pub fn install_panic_hook(logs_dir: Option<PathBuf>) {
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed");
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown".to_owned());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_owned()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_owned()
        };
        let detail = format!("thread={thread_name} at={location} msg={payload}");
        append_shell_log(logs_dir.as_deref(), "panic", &detail);
    }));
}

/// Suppress modal critical-error and crash dialogs before any DLL load or helper launch.
pub fn suppress_error_dialogs() {
    // SAFETY: Process-wide error mode suppresses modal DLL-not-found and crash dialogs.
    unsafe {
        let current = GetErrorMode();
        SetErrorMode(merge_error_mode(current));
    }
}

/// Opt the resident app process out of Windows EcoQoS / execution-speed power throttling.
pub fn disable_power_throttling() {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    let size = u32::try_from(size_of::<PROCESS_POWER_THROTTLING_STATE>())
        .expect("PROCESS_POWER_THROTTLING_STATE fits in u32");
    // SAFETY: `GetCurrentProcess` returns the current process pseudo-handle and `state`
    // matches `ProcessPowerThrottling`.
    unsafe {
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            ptr::from_ref(&state).cast(),
            size,
        );
    }
}

/// Enable process-wide Per-Monitor DPI Awareness v2 before creating any windows.
pub fn enable_per_monitor_dpi_v2() {
    // SAFETY: Process-wide DPI awareness configuration; failure (e.g. already set) is harmless.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Holds the named session mutex for the lifetime of the primary `Onset.exe` process.
pub struct SingleInstanceGuard(HANDLE);

impl SingleInstanceGuard {
    fn try_acquire() -> (SingleInstanceOutcome, Option<Self>) {
        let name = to_wide(SINGLE_INSTANCE_MUTEX_NAME);
        // SAFETY: Null security attributes, `bInitialOwner = 0`, valid NUL-terminated UTF-16 name.
        let handle = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
        // SAFETY: Immediately reads the thread's last error from `CreateMutexW`.
        let last_error = unsafe { GetLastError() };
        let outcome = classify_mutex_result(!handle.is_null(), last_error);
        match outcome {
            SingleInstanceOutcome::Acquired => (outcome, Some(Self(handle))),
            SingleInstanceOutcome::AlreadyRunning => {
                if !handle.is_null() {
                    // SAFETY: `handle` is a valid handle returned by `CreateMutexW`.
                    unsafe {
                        CloseHandle(handle);
                    }
                }
                (outcome, None)
            }
            SingleInstanceOutcome::Failed(_) => (outcome, None),
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid mutex handle owned exclusively by this guard.
            unsafe {
                CloseHandle(self.0);
            }
            self.0 = ptr::null_mut();
        }
    }
}

pub enum InstanceAcquire {
    Primary(SingleInstanceGuard),
    NotifiedExisting,
    Failed,
}

/// Acquire the single-instance mutex, ask an active first instance to show itself, or wait
/// briefly when an old instance is still finishing shutdown after Quit.
pub fn acquire_or_notify_existing(logs_dir: Option<&Path>) -> InstanceAcquire {
    let class_wide = to_wide(TRAY_WINDOW_CLASS);
    let show_msg_wide = to_wide(SHOW_EXISTING_MESSAGE_NAME);
    // SAFETY: Valid NUL-terminated UTF-16 message name.
    let show_msg = unsafe { RegisterWindowMessageW(show_msg_wide.as_ptr()) };
    let started = Instant::now();

    loop {
        let (outcome, guard) = SingleInstanceGuard::try_acquire();
        let existing = if outcome == SingleInstanceOutcome::AlreadyRunning {
            ask_existing_instance_to_show(&class_wide, show_msg)
        } else {
            ExistingInstance::NoWindow
        };

        match classify_relaunch_step(outcome, existing, started.elapsed(), RELAUNCH_WAIT_TIMEOUT) {
            RelaunchStep::Start => {
                return InstanceAcquire::Primary(guard.expect("acquired mutex must hold handle"));
            }
            RelaunchStep::ExitNotified => return InstanceAcquire::NotifiedExisting,
            RelaunchStep::Retry => {
                std::thread::sleep(RELAUNCH_POLL_INTERVAL);
            }
            RelaunchStep::ExitFailure(Some(code)) => {
                append_shell_log(
                    logs_dir,
                    "single-instance",
                    &format!("CreateMutexW failed with Win32 error {code}"),
                );
                return InstanceAcquire::Failed;
            }
            RelaunchStep::ExitFailure(None) => {
                // What the last probe saw. It does not prove why.
                let detail = match existing {
                    ExistingInstance::Unanswered if show_msg == 0 => {
                        "Another Onset is running and could not be asked to show itself"
                    }
                    ExistingInstance::Unanswered => {
                        "Another Onset is running and did not answer in time"
                    }
                    ExistingInstance::Refused => {
                        "Another Onset is running and declined to show itself. It is shutting \
                         down or is a different build"
                    }
                    ExistingInstance::NoWindow | ExistingInstance::Acknowledged => {
                        "Another Onset holds the instance lock and has no window. It is still \
                         starting or shutting down"
                    }
                };
                append_shell_log(logs_dir, "single-instance", detail);
                return InstanceAcquire::Failed;
            }
        }
    }
}

fn ask_existing_instance_to_show(class_wide: &[u16], show_msg: u32) -> ExistingInstance {
    // SAFETY: Valid NUL-terminated UTF-16 window class name.
    let existing = unsafe { FindWindowW(class_wide.as_ptr(), ptr::null()) };
    if existing.is_null() {
        return ExistingInstance::NoWindow;
    }
    if show_msg == 0 {
        return ExistingInstance::Unanswered;
    }
    let mut process = 0;
    // SAFETY: This process was started by the person a moment ago, so it may put a window in
    // front. It hands that on, or the window of the first instance would only blink in the
    // taskbar.
    unsafe {
        GetWindowThreadProcessId(existing, &mut process);
        AllowSetForegroundWindow(process);
    }
    let mut reply: usize = 0;
    // SAFETY: A bounded cross-process send. It returns early for a window Windows already
    // counts as hung, and `reply` is written only on success.
    let sent = unsafe {
        SendMessageTimeoutW(
            existing,
            show_msg,
            0,
            0,
            SMTO_ABORTIFHUNG,
            SHOW_EXISTING_REPLY_TIMEOUT_MS,
            &mut reply,
        )
    };
    if sent == 0 {
        ExistingInstance::Unanswered
    } else if reply as LRESULT == SHOW_EXISTING_ACK {
        ExistingInstance::Acknowledged
    } else {
        ExistingInstance::Refused
    }
}

pub(crate) struct OwnedRegKey(pub(crate) HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid registry key handle returned by `RegOpenKeyExW` or `RegCreateKeyExW`.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

fn read_personalize_dword(value_name: &str) -> Option<u32> {
    let subkey = to_wide(PERSONALIZE_SUBKEY);
    let mut hkey: HKEY = ptr::null_mut();
    // SAFETY: Read-only registry open on `HKEY_CURRENT_USER`.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let key = OwnedRegKey(hkey);

    let name = to_wide(value_name);
    let mut value_type: REG_VALUE_TYPE = 0;
    let mut raw = [0u8; 4];
    let mut byte_len = raw.len() as u32;
    // SAFETY: Reading a 4-byte REG_DWORD into `raw`.
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            ptr::null(),
            &mut value_type,
            raw.as_mut_ptr(),
            &mut byte_len,
        )
    };
    if rc != ERROR_SUCCESS || value_type != REG_DWORD || byte_len != 4 {
        return None;
    }
    Some(u32::from_ne_bytes(raw))
}

/// The theme of the taskbar, which Windows sets apart from the theme of apps.
pub fn read_tray_theme() -> Theme {
    theme_from_light_dword(read_personalize_dword("SystemUsesLightTheme"), Theme::Light)
}

/// The theme of apps, which the window follows.
pub fn read_app_theme() -> Theme {
    theme_from_light_dword(read_personalize_dword("AppsUseLightTheme"), Theme::Light)
}

/// Ensure the log directory exists and open it in File Explorer.
pub fn open_folder_in_explorer(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    shell_open(dir.as_os_str(), "log folder")
}

/// Opens `url` in the default browser.
pub fn open_page(url: &str) -> io::Result<()> {
    shell_open(OsStr::new(url), "web page")
}

fn shell_open(target: &OsStr, what: &str) -> io::Result<()> {
    let target: Vec<u16> = target.encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: Valid NUL-terminated UTF-16 verb and target.
    let rc = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            w!("open"),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if rc > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Could not open {what} (code {rc})"
        )))
    }
}
