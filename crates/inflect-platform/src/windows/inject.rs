use crate::windows::active_layout_has_altgr;
use crate::windows::clipboard::{ClipboardGuard, clipboard_sequence_number};
use crate::windows::clipboard_logic::{
    ClipboardContent, ClipboardOpenOutcome, ClipboardSnapshot, DEFAULT_RESTORE_DELAY,
    PASTEBOARD_ENV, RestoreCoordinator, RestoreWorkerOps, write_private_pasteboard,
};
use crate::windows::front_app::query_full_process_image_name;
use crate::windows::front_app_logic::executable_filename;
use crate::windows::input_logic::{
    ClipboardLock, DeliveryBackend, DeliveryConfig, ForegroundTarget, KeyAction,
    MODIFIER_POLL_INTERVAL, MODIFIER_RELEASE_TIMEOUT, ModifierSnapshot, SelfPrivilege,
    TargetTokenProbe, UipiAccess, deliver_with_backend, evaluate_uipi_access,
    paste_and_put_back_with_backend, send_actions_with, should_block_self_target,
};
use inflect_core::{DeliveryOutcome, PasteBehavior, Result};
use std::mem::{align_of, size_of};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, GetLastError, HANDLE, HWND,
};
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel, TokenUIAccess,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
};

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Owned Win32 handle obtained from `OpenProcess` / `OpenProcessToken`.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[derive(Debug, Default)]
struct Win32RestoreOps;

impl RestoreWorkerOps for Win32RestoreOps {
    fn try_with_clipboard(
        &self,
        f: impl FnOnce(ClipboardContent, &mut dyn FnMut(&ClipboardSnapshot) -> Result<()>),
    ) -> ClipboardOpenOutcome {
        let Ok(lock) = ClipboardGuard::open() else {
            return ClipboardOpenOutcome::Busy;
        };
        let mut restore = |snapshot: &ClipboardSnapshot| lock.restore_snapshot(snapshot);
        f(lock.content(), &mut restore);
        ClipboardOpenOutcome::Opened
    }
}

type Win32RestoreCoordinator = RestoreCoordinator<Win32RestoreOps>;

fn shared_coordinator() -> Arc<Win32RestoreCoordinator> {
    static COORDINATOR: OnceLock<Arc<Win32RestoreCoordinator>> = OnceLock::new();
    Arc::clone(COORDINATOR.get_or_init(|| Arc::new(RestoreCoordinator::new(Win32RestoreOps))))
}

struct Win32DeliveryBackend<'a> {
    coordinator: &'a Arc<Win32RestoreCoordinator>,
    allow_self_target: bool,
}

impl DeliveryBackend for Win32DeliveryBackend<'_> {
    fn inspect_foreground_target(&self) -> ForegroundTarget {
        inspect_foreground_target()
    }

    fn current_foreground_hwnd(&self) -> usize {
        // SAFETY: Passive query for the current foreground window handle.
        unsafe { GetForegroundWindow() as usize }
    }

    fn is_blocked_self_target(&self, hwnd: usize) -> bool {
        if self.allow_self_target || hwnd == 0 {
            return false;
        }
        let mut target_pid = 0u32;
        // SAFETY: Passive query; writes 0 if `hwnd` is no longer valid.
        unsafe {
            GetWindowThreadProcessId(hwnd as HWND, &mut target_pid);
        }
        should_block_self_target(target_pid, self_privilege().pid, self.allow_self_target)
    }

    fn clipboard_sequence_number(&self) -> u32 {
        clipboard_sequence_number()
    }

    fn active_layout_has_altgr(&self) -> bool {
        active_layout_has_altgr()
    }

    fn with_clipboard_lock<R>(&self, f: impl FnOnce(&dyn ClipboardLock) -> Result<R>) -> Result<R> {
        let guard = ClipboardGuard::open()?;
        f(&guard)
    }

    fn write_private_clipboard(&self, target: &Path, text: &str) -> Result<()> {
        write_private_pasteboard(target, text)
    }

    fn read_modifiers(&self) -> ModifierSnapshot {
        ModifierSnapshot::from_async_states(|vk| {
            // SAFETY: `GetAsyncKeyState` accepts any virtual-key code and reads global key state.
            unsafe { GetAsyncKeyState(i32::from(vk)) }
        })
    }

    fn sleep(&self, duration: Duration) {
        thread::sleep(duration);
    }

    fn send_key_sequence(&self, actions: &[KeyAction]) -> Result<()> {
        send_input_actions(actions)
    }

    fn arm_restore_worker(&self) {
        self.coordinator.arm_worker();
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Debug, Clone)]
pub struct WindowsTextInjector {
    restore_delay: Duration,
    coordinator: Arc<Win32RestoreCoordinator>,
    copy_board: Option<String>,
    pasteboard_base_dir: PathBuf,
    allow_self_target: bool,
}

impl Default for WindowsTextInjector {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsTextInjector {
    pub fn new() -> Self {
        Self {
            restore_delay: DEFAULT_RESTORE_DELAY,
            coordinator: shared_coordinator(),
            copy_board: std::env::var(PASTEBOARD_ENV)
                .ok()
                .filter(|name| !name.trim().is_empty()),
            pasteboard_base_dir: std::env::temp_dir(),
            allow_self_target: false,
        }
    }

    pub fn with_restore_delay(mut self, delay: Duration) -> Self {
        self.restore_delay = delay;
        self
    }

    /// Opt in to pasting into windows owned by the current process (for `paste-check.exe`).
    pub fn with_allow_self_target(mut self, allow: bool) -> Self {
        self.allow_self_target = allow;
        self
    }

    pub fn wait_for_pending_restore(&self) {
        self.coordinator.wait_idle();
    }

    pub fn deliver(&self, text: &str, behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        let is_private_copy = !behavior.paste_at_cursor && self.copy_board.is_some();
        self.with_backend(!is_private_copy, |backend, config| {
            deliver_with_backend(backend, &self.coordinator.state, text, behavior, config)
        })
    }

    pub fn paste_and_put_back(&self, text: &str) -> Result<DeliveryOutcome> {
        self.with_backend(true, |backend, config| {
            paste_and_put_back_with_backend(backend, &self.coordinator.state, text, config)
        })
    }

    fn with_backend(
        &self,
        uses_the_clipboard: bool,
        deliver: impl FnOnce(&Win32DeliveryBackend<'_>, &DeliveryConfig<'_>) -> Result<DeliveryOutcome>,
    ) -> Result<DeliveryOutcome> {
        let backend = Win32DeliveryBackend {
            coordinator: &self.coordinator,
            allow_self_target: self.allow_self_target,
        };
        let config = DeliveryConfig {
            restore_delay: self.restore_delay,
            modifier_timeout: MODIFIER_RELEASE_TIMEOUT,
            modifier_poll_interval: MODIFIER_POLL_INTERVAL,
            pasteboard_base_dir: &self.pasteboard_base_dir,
            pasteboard_env: self.copy_board.as_deref(),
        };
        let res = deliver(&backend, &config);
        if uses_the_clipboard {
            self.coordinator.notify_state_changed();
        }
        res
    }
}

fn send_input_actions(actions: &[KeyAction]) -> Result<()> {
    send_actions_with(actions, |batch| {
        let mut inputs = Vec::with_capacity(batch.len());
        for action in batch {
            // SAFETY: `MapVirtualKeyW` maps a virtual-key code to its hardware scan code.
            let scan = unsafe { MapVirtualKeyW(u32::from(action.vk), MAPVK_VK_TO_VSC) } as u16;
            let mut flags = 0u32;
            if action.key_up {
                flags |= KEYEVENTF_KEYUP;
            }
            if action.extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: action.vk,
                        wScan: scan,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: action.extra_info,
                    },
                },
            });
        }
        // SAFETY: `inputs` is a contiguous array of `INPUT` structs valid for `inputs.len()`.
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        } as usize;
        // `GetLastError` is only meaningful when `SendInput` returns 0.
        let last_err = if sent == 0 {
            Some(unsafe { GetLastError() })
        } else {
            None
        };
        (sent, last_err)
    })
}

pub fn check_foreground_uipi() -> UipiAccess {
    inspect_foreground_target().uipi
}

fn inspect_foreground_target() -> ForegroundTarget {
    // SAFETY: Passive query for the current foreground window handle.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return ForegroundTarget {
            hwnd: 0,
            exe_name: None,
            class_name: None,
            uipi: UipiAccess::Unknown,
        };
    }
    let class_name = window_class_name(hwnd);
    let mut target_pid = 0u32;
    // SAFETY: `target_pid` is valid writable storage.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut target_pid);
    }
    let self_priv = self_privilege();
    if target_pid == self_priv.pid {
        return ForegroundTarget {
            hwnd: hwnd as usize,
            exe_name: None,
            class_name,
            uipi: UipiAccess::Allowed,
        };
    }
    let (probe, exe_name) = probe_target_process(target_pid);
    ForegroundTarget {
        hwnd: hwnd as usize,
        exe_name,
        class_name,
        uipi: evaluate_uipi_access(self_priv, target_pid, probe),
    }
}

fn window_class_name(hwnd: HWND) -> Option<String> {
    let mut buf = [0u16; 128];
    // SAFETY: `buf` is writable for `buf.len()` UTF-16 units; the call returns the count written.
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    (len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn self_privilege() -> SelfPrivilege {
    static SELF_PRIV: OnceLock<SelfPrivilege> = OnceLock::new();
    *SELF_PRIV.get_or_init(|| {
        // SAFETY: Reading the current process ID and pseudo-handle.
        let pid = unsafe { GetCurrentProcessId() };
        let proc_handle = unsafe { GetCurrentProcess() };
        let mut token: HANDLE = ptr::null_mut();
        // SAFETY: Opening current process token with `TOKEN_QUERY`.
        if unsafe { OpenProcessToken(proc_handle, TOKEN_QUERY, &mut token) } == 0 {
            return SelfPrivilege {
                pid,
                integrity_rid: None,
                has_ui_access: false,
            };
        }
        let token = OwnedHandle(token);
        let integrity_rid = query_token_integrity_rid(token.0);
        let has_ui_access = query_token_ui_access(token.0);
        SelfPrivilege {
            pid,
            integrity_rid,
            has_ui_access,
        }
    })
}

fn probe_target_process(pid: u32) -> (TargetTokenProbe, Option<String>) {
    if pid == 0 {
        return (TargetTokenProbe::Unavailable, None);
    }
    // SAFETY: Passive query for process integrity via `PROCESS_QUERY_LIMITED_INFORMATION`.
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc_handle.is_null() {
        let err = unsafe { GetLastError() };
        let probe = if err == ERROR_ACCESS_DENIED {
            TargetTokenProbe::AccessDenied
        } else {
            TargetTokenProbe::Unavailable
        };
        return (probe, None);
    }
    let proc_handle = OwnedHandle(proc_handle);
    let exe_name = query_full_process_image_name(proc_handle.0)
        .and_then(|path| executable_filename(&path).map(str::to_ascii_lowercase));

    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: `proc_handle.0` is a valid process handle.
    if unsafe { OpenProcessToken(proc_handle.0, TOKEN_QUERY, &mut token) } == 0 {
        let err = unsafe { GetLastError() };
        let probe = if err == ERROR_ACCESS_DENIED {
            TargetTokenProbe::AccessDenied
        } else {
            TargetTokenProbe::Unavailable
        };
        return (probe, exe_name);
    }
    let token = OwnedHandle(token);

    let probe = match query_token_integrity_rid(token.0) {
        Some(rid) => TargetTokenProbe::Integrity(rid),
        None => TargetTokenProbe::Unavailable,
    };
    (probe, exe_name)
}

fn query_token_integrity_rid(token: HANDLE) -> Option<u32> {
    const {
        assert!(align_of::<u64>() >= align_of::<TOKEN_MANDATORY_LABEL>());
    }
    let mut needed = 0u32;
    // SAFETY: First call queries required buffer size for `TokenIntegrityLevel`.
    let sizing_ok =
        unsafe { GetTokenInformation(token, TokenIntegrityLevel, ptr::null_mut(), 0, &mut needed) };
    if sizing_ok != 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || needed == 0 {
        return None;
    }
    let words = (needed as usize).div_ceil(size_of::<u64>());
    let mut buf = vec![0u64; words];
    let buf_bytes = (words * size_of::<u64>()) as u32;
    // SAFETY: `buf` is at least 8-byte aligned and has `buf_bytes >= needed` bytes for
    // `TOKEN_MANDATORY_LABEL`.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            buf.as_mut_ptr().cast(),
            buf_bytes,
            &mut needed,
        )
    };
    if ok == 0 || (needed as usize) < size_of::<TOKEN_MANDATORY_LABEL>() {
        return None;
    }
    // SAFETY: `buf` meets `TOKEN_MANDATORY_LABEL`'s alignment and `GetTokenInformation` initialized
    // at least `size_of::<TOKEN_MANDATORY_LABEL>()` bytes.
    let label = unsafe { &*(buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()) };
    let sid = label.Label.Sid;
    if sid.is_null() {
        return None;
    }
    // SAFETY: `sid` belongs to `buf` and is valid for this function's scope.
    let count_ptr = unsafe { GetSidSubAuthorityCount(sid) };
    if count_ptr.is_null() {
        return None;
    }
    let count = unsafe { *count_ptr };
    if count == 0 {
        return None;
    }
    // SAFETY: `count - 1` is a valid sub-authority index for `sid`.
    let rid_ptr = unsafe { GetSidSubAuthority(sid, u32::from(count - 1)) };
    if rid_ptr.is_null() {
        return None;
    }
    Some(unsafe { *rid_ptr })
}

fn query_token_ui_access(token: HANDLE) -> bool {
    let mut ui_access = 0u32;
    let mut returned = 0u32;
    // SAFETY: `TokenUIAccess` writes a 4-byte `DWORD` into `ui_access`.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUIAccess,
            ptr::addr_of_mut!(ui_access).cast(),
            size_of::<u32>() as u32,
            &mut returned,
        )
    };
    ok != 0 && ui_access != 0
}
