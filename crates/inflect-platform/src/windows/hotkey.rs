use crate::hotkey::state::{HotkeyConfig, PhysicalKey};
use crate::hotkey::tap_select::TapSignals;
use crate::monotonic_now_ns;
use crate::windows::INPUT_MARKER;
use crate::windows::hotkey_logic::{
    ACCEPT_INJECTED_ENV, ALTGR_DEFER_TIMER_MS, CallbackDeliveryGate, EnsureActiveOutcome,
    HID_USAGE_GENERIC_KEYBOARD, HID_USAGE_PAGE_GENERIC, HOLD_POLL_INTERVAL_MS, LayoutAltGrCache,
    LayoutLookup, RawInputClaimOutcome, RawInputOwnerRegistry, RawInputOwnership,
    RawInputRegistrationEntry, RawKeyboardPacket, RawLlKeyEvent, RetryUntilOkOnce,
    STOP_JOIN_TIMEOUT, SharedWindowsBinding, SystemNotice, WindowsHealthSignals,
    WindowsHotkeyHealth, WindowsHotkeyProcessor, classify_power_broadcast, classify_win_event,
    classify_wts_session_change, decode_ll_transition, deliver_event_batch,
    event_needs_layout_check, inspect_keyboard_raw_input_ownership, parse_accept_injected_env,
    plan_system_notice, wait_and_join_thread,
};
use crate::windows::keycodes::{
    VK_MENU_MASK, async_key_state_is_down, layout_has_altgr_with, physical_to_vk,
    validate_windows_binding,
};
use inflect_core::{
    HotkeyBinding, HotkeyEvent, HotkeyTapCheck, HotkeyTapHooks, HotkeyTapKind, HotkeyTapStats,
    InflectError, Result,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER, GetLastError, HINSTANCE, HWND, LPARAM,
    LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    HPOWERNOTIFY, RegisterSuspendResumeNotification, UnregisterSuspendResumeNotification,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VkKeyScanExW,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRegisteredRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD,
    RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow,
    GetMessageW, GetWindowThreadProcessId, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, KillTimer, MSG,
    PostMessageW, PostQuitMessage, PostThreadMessageW, RegisterClassExW, SetTimer,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WINEVENT_OUTOFCONTEXT, WM_APP, WM_CLOSE, WM_DESTROY, WM_INPUT, WM_INPUTLANGCHANGE,
    WM_POWERBROADCAST, WM_QUIT, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

const WM_APP_READY: u32 = WM_APP + 1;
const WM_APP_STOP: u32 = WM_APP + 2;
const WM_APP_DRAIN_EVENTS: u32 = WM_APP + 3;
const WM_APP_DRAIN_HOOKS: u32 = WM_APP + 4;
const WM_APP_BINDING_UPDATED: u32 = WM_APP + 5;
const WM_APP_ENSURE_ACTIVE: u32 = WM_APP + 6;
const WM_APP_WITNESS_REINSTALL: u32 = WM_APP + 7;
const WM_APP_MENU_MASK: u32 = WM_APP + 8;
const WM_APP_REFRESH_LAYOUT: u32 = WM_APP + 9;
const WM_APP_SYNC_ALTGR_TIMER: u32 = WM_APP + 10;

const HOLD_POLL_TIMER_ID: usize = 1;
const ALTGR_DEFER_TIMER_ID: usize = 2;

const ENSURE_ACTIVE_TIMEOUT: Duration = Duration::from_secs(2);
const WINDOW_TITLE_UTF16: &[u16] = &[0];

static RAW_INPUT_OWNER: RawInputOwnerRegistry = RawInputOwnerRegistry::new();

type TimestampedCallback = Arc<dyn Fn(HotkeyEvent, u64) + Send + Sync>;
type EnsureReplySlot = Arc<Mutex<Option<mpsc::SyncSender<Result<HotkeyTapCheck>>>>>;

fn window_class_utf16() -> &'static [u16] {
    static CLASS: OnceLock<Vec<u16>> = OnceLock::new();
    CLASS.get_or_init(|| "OnsetHotkeyListener\0".encode_utf16().collect())
}

struct LoopControlState {
    hwnd: HWND,
    thread_id: u32,
    loop_exited: bool,
    thread_done: bool,
}

// SAFETY: `HWND` is only passed to thread-safe `PostMessageW` while holding the mutex, and
// cleared to null before `DestroyWindow` or inside `WM_DESTROY` so it can never be posted after
// handle destruction/recycling.
unsafe impl Send for LoopControlState {}

struct LoopExitState {
    stop_requested: AtomicBool,
    control: Mutex<LoopControlState>,
    done_cv: Condvar,
}

impl LoopExitState {
    fn new() -> Self {
        Self {
            stop_requested: AtomicBool::new(false),
            control: Mutex::new(LoopControlState {
                hwnd: ptr::null_mut(),
                thread_id: 0,
                loop_exited: false,
                thread_done: false,
            }),
            done_cv: Condvar::new(),
        }
    }

    fn set_thread_id(&self, thread_id: u32) {
        let mut control = self.control.lock().unwrap_or_else(|e| e.into_inner());
        control.thread_id = thread_id;
    }

    fn set_hwnd(&self, hwnd: HWND) {
        let mut control = self.control.lock().unwrap_or_else(|e| e.into_inner());
        control.hwnd = hwnd;
    }

    fn invalidate_hwnd(&self) {
        let mut control = self.control.lock().unwrap_or_else(|e| e.into_inner());
        control.hwnd = ptr::null_mut();
    }

    fn is_loop_exited(&self) -> bool {
        let control = self.control.lock().unwrap_or_else(|e| e.into_inner());
        control.loop_exited || control.hwnd.is_null()
    }

    fn post_if_alive(&self, msg: u32) -> bool {
        let control = self.control.lock().unwrap_or_else(|e| e.into_inner());
        if control.loop_exited || control.hwnd.is_null() {
            return false;
        }
        unsafe { PostMessageW(control.hwnd, msg, 0, 0) != 0 }
    }

    fn mark_loop_exited(&self) {
        let mut control = self.control.lock().unwrap_or_else(|e| e.into_inner());
        control.hwnd = ptr::null_mut();
        control.loop_exited = true;
    }

    fn mark_thread_done(&self) {
        let mut control = self.control.lock().unwrap_or_else(|e| e.into_inner());
        control.hwnd = ptr::null_mut();
        control.loop_exited = true;
        if !control.thread_done {
            control.thread_done = true;
            self.done_cv.notify_all();
        }
    }

    fn wake_and_wait_done(&self, step: Duration) -> bool {
        self.stop_requested.store(true, Ordering::Release);
        let mut control = self.control.lock().unwrap_or_else(|e| e.into_inner());
        if control.thread_done {
            return true;
        }
        if !control.loop_exited {
            if !control.hwnd.is_null() {
                let _ = unsafe { PostMessageW(control.hwnd, WM_APP_STOP, 0, 0) };
            } else if control.thread_id != 0 {
                let _ = unsafe { PostThreadMessageW(control.thread_id, WM_QUIT, 0, 0) };
            }
        }
        if step.is_zero() {
            return control.thread_done;
        }
        let (next, _) = self
            .done_cv
            .wait_timeout(control, step)
            .unwrap_or_else(|e| e.into_inner());
        control = next;
        control.thread_done
    }
}

struct LoopExitGuard(Arc<LoopExitState>);

impl Drop for LoopExitGuard {
    fn drop(&mut self) {
        self.0.mark_thread_done();
    }
}

struct ReadyHook {
    tap_kind: HotkeyTapKind,
}

enum StartupFailure {
    HookInstall { code: u32, err: InflectError },
    Other(InflectError),
}

struct RunningHook {
    exit_state: Arc<LoopExitState>,
    ensure_slot: EnsureReplySlot,
    thread: JoinHandle<()>,
    binding: HotkeyBinding,
    shared_binding: Arc<SharedWindowsBinding>,
    callback: TimestampedCallback,
    delivery_gate: Arc<CallbackDeliveryGate>,
    tap_kind: HotkeyTapKind,
    signals: Arc<TapSignals>,
    health_signals: Arc<WindowsHealthSignals>,
}

struct ThreadHookState {
    hwnd: HWND,
    hinstance: HINSTANCE,
    hook: HHOOK,
    desktop_win_event: HWINEVENTHOOK,
    foreground_win_event: HWINEVENTHOOK,
    power_notify: HPOWERNOTIFY,
    wts_registered: bool,
    raw_input_registered: bool,
    hold_timer_active: bool,
    altgr_timer_active: bool,
    processor: WindowsHotkeyProcessor,
    shared_binding: Arc<SharedWindowsBinding>,
    callback: TimestampedCallback,
    delivery_gate: Arc<CallbackDeliveryGate>,
    signals: Arc<TapSignals>,
    health_signals: Arc<WindowsHealthSignals>,
    hooks: HotkeyTapHooks,
    exit_state: Arc<LoopExitState>,
    ensure_slot: EnsureReplySlot,
    startup_ready: Option<(
        mpsc::SyncSender<std::result::Result<ReadyHook, StartupFailure>>,
        ReadyHook,
    )>,
    pending_events: VecDeque<(HotkeyEvent, u64)>,
    drain_events_posted: bool,
    drain_hooks_posted: bool,
    witness_reinstall_pending: bool,
    witness_reinstall_posted: bool,
    pending_menu_mask: bool,
    menu_mask_posted: bool,
    pending_layout_refresh: bool,
    layout_refresh_posted: bool,
    altgr_timer_sync_posted: bool,
    layout_cache: LayoutAltGrCache,
}

impl ThreadHookState {
    fn ensure_aux_registrations(&mut self) {
        if self.hwnd.is_null() {
            return;
        }

        let os_raw_ownership = query_keyboard_raw_input_ownership(self.hwnd);
        match os_raw_ownership {
            Some(RawInputOwnership::OwnedBySelf) => {
                self.raw_input_registered = true;
                self.health_signals.set_raw_input_registered(true);
                self.health_signals.set_witness_is_raw_input_target(true);
            }
            Some(RawInputOwnership::OwnedByOther(_)) => {
                self.raw_input_registered = false;
                self.health_signals.set_raw_input_registered(false);
                self.health_signals.set_witness_is_raw_input_target(false);
            }
            Some(RawInputOwnership::Unregistered) => {
                let hwnd = self.hwnd;
                let outcome = RAW_INPUT_OWNER.try_claim(
                    hwnd as usize,
                    RawInputOwnership::Unregistered,
                    || {
                        let rid = RAWINPUTDEVICE {
                            usUsagePage: HID_USAGE_PAGE_GENERIC,
                            usUsage: HID_USAGE_GENERIC_KEYBOARD,
                            dwFlags: RIDEV_INPUTSINK,
                            hwndTarget: hwnd,
                        };
                        let ok = unsafe {
                            RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32)
                                != 0
                        };
                        if !ok {
                            let _err = unsafe { GetLastError() };
                        }
                        ok
                    },
                );
                let live = matches!(
                    outcome,
                    RawInputClaimOutcome::Claimed | RawInputClaimOutcome::AlreadyOwnedBySelf
                );
                self.raw_input_registered = live;
                self.health_signals.set_raw_input_registered(live);
                self.health_signals.set_witness_is_raw_input_target(live);
            }
            None => {
                self.health_signals
                    .set_raw_input_registered(self.raw_input_registered);
                self.health_signals
                    .set_witness_is_raw_input_target(self.raw_input_registered);
            }
        }

        if !self.wts_registered {
            let ok =
                unsafe { WTSRegisterSessionNotification(self.hwnd, NOTIFY_FOR_THIS_SESSION) != 0 };
            if !ok {
                let _err = unsafe { GetLastError() };
            }
            self.wts_registered = ok;
            self.health_signals.set_wts_session_registered(ok);
        }

        if self.power_notify == 0 {
            let handle = unsafe {
                RegisterSuspendResumeNotification(self.hwnd, DEVICE_NOTIFY_WINDOW_HANDLE)
            };
            if handle == 0 {
                let _err = unsafe { GetLastError() };
            }
            self.power_notify = handle;
            self.health_signals.set_power_notify_registered(handle != 0);
        }

        if self.desktop_win_event.is_null() {
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_DESKTOPSWITCH,
                    EVENT_SYSTEM_DESKTOPSWITCH,
                    ptr::null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if hook.is_null() {
                let _err = unsafe { GetLastError() };
            }
            self.desktop_win_event = hook;
            self.health_signals
                .set_desktop_win_event_registered(!hook.is_null());
        }

        if self.foreground_win_event.is_null() {
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    ptr::null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if hook.is_null() {
                let _err = unsafe { GetLastError() };
            }
            self.foreground_win_event = hook;
            self.health_signals
                .set_foreground_win_event_registered(!hook.is_null());
        }
    }

    fn release_raw_input_if_owned(&mut self, hwnd: HWND) {
        if hwnd.is_null() {
            return;
        }
        let ownership = query_keyboard_raw_input_ownership(hwnd).unwrap_or({
            if self.raw_input_registered {
                RawInputOwnership::OwnedBySelf
            } else {
                RawInputOwnership::Unregistered
            }
        });
        RAW_INPUT_OWNER.release_if_owned(hwnd as usize, ownership, || {
            let remove = RAWINPUTDEVICE {
                usUsagePage: HID_USAGE_PAGE_GENERIC,
                usUsage: HID_USAGE_GENERIC_KEYBOARD,
                dwFlags: RIDEV_REMOVE,
                hwndTarget: ptr::null_mut(),
            };
            unsafe {
                RegisterRawInputDevices(&remove, 1, size_of::<RAWINPUTDEVICE>() as u32);
            }
        });
        self.raw_input_registered = false;
        self.health_signals.set_raw_input_registered(false);
        self.health_signals.set_witness_is_raw_input_target(false);
    }

    fn sync_hold_timer(&mut self) {
        if self.hwnd.is_null() {
            self.hold_timer_active = false;
            return;
        }
        let want_timer =
            self.processor.is_active() && !self.exit_state.stop_requested.load(Ordering::Acquire);
        if want_timer && !self.hold_timer_active {
            let id =
                unsafe { SetTimer(self.hwnd, HOLD_POLL_TIMER_ID, HOLD_POLL_INTERVAL_MS, None) };
            if id != 0 {
                self.hold_timer_active = true;
            }
        } else if !want_timer && self.hold_timer_active {
            unsafe { KillTimer(self.hwnd, HOLD_POLL_TIMER_ID) };
            self.hold_timer_active = false;
        }
    }

    fn sync_altgr_defer_timer(&mut self) {
        if self.hwnd.is_null() {
            self.altgr_timer_active = false;
            return;
        }
        let want_timer = self.processor.has_pending_deferred_lctrl()
            && !self.exit_state.stop_requested.load(Ordering::Acquire);
        if want_timer && !self.altgr_timer_active {
            let id =
                unsafe { SetTimer(self.hwnd, ALTGR_DEFER_TIMER_ID, ALTGR_DEFER_TIMER_MS, None) };
            if id != 0 {
                self.altgr_timer_active = true;
            }
        } else if !want_timer && self.altgr_timer_active {
            unsafe { KillTimer(self.hwnd, ALTGR_DEFER_TIMER_ID) };
            self.altgr_timer_active = false;
        }
    }

    fn cleanup_win32_resources(&mut self) {
        self.exit_state.mark_loop_exited();
        if self.hold_timer_active && !self.hwnd.is_null() {
            unsafe { KillTimer(self.hwnd, HOLD_POLL_TIMER_ID) };
            self.hold_timer_active = false;
        }
        if self.altgr_timer_active && !self.hwnd.is_null() {
            unsafe { KillTimer(self.hwnd, ALTGR_DEFER_TIMER_ID) };
            self.altgr_timer_active = false;
        }
        if !self.hook.is_null() {
            unsafe { UnhookWindowsHookEx(self.hook) };
            self.hook = ptr::null_mut();
        }
        if !self.desktop_win_event.is_null() {
            unsafe { UnhookWinEvent(self.desktop_win_event) };
            self.desktop_win_event = ptr::null_mut();
        }
        if !self.foreground_win_event.is_null() {
            unsafe { UnhookWinEvent(self.foreground_win_event) };
            self.foreground_win_event = ptr::null_mut();
        }
        if self.power_notify != 0 {
            unsafe { UnregisterSuspendResumeNotification(self.power_notify) };
            self.power_notify = 0;
        }
        if self.wts_registered && !self.hwnd.is_null() {
            unsafe { WTSUnRegisterSessionNotification(self.hwnd) };
            self.wts_registered = false;
        }
        let hwnd = self.hwnd;
        self.release_raw_input_if_owned(hwnd);
        if !self.hwnd.is_null() {
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = ptr::null_mut();
        }
        self.health_signals.clear_live_registrations();
    }
}

thread_local! {
    static HOOK_STATE: RefCell<Option<ThreadHookState>> = const { RefCell::new(None) };
}

fn with_state_mut<R>(f: impl FnOnce(&mut ThreadHookState) -> R) -> Option<R> {
    HOOK_STATE.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

fn query_keyboard_raw_input_ownership(hwnd: HWND) -> Option<RawInputOwnership> {
    let mut count: u32 = 0;
    let first = unsafe {
        GetRegisteredRawInputDevices(
            ptr::null_mut(),
            &mut count,
            size_of::<RAWINPUTDEVICE>() as u32,
        )
    };
    if first == 0 && count == 0 {
        return Some(RawInputOwnership::Unregistered);
    }
    if first == u32::MAX && unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return None;
    }
    if count == 0 {
        return Some(RawInputOwnership::Unregistered);
    }
    let mut devices = vec![unsafe { zeroed::<RAWINPUTDEVICE>() }; count as usize];
    let filled = unsafe {
        GetRegisteredRawInputDevices(
            devices.as_mut_ptr(),
            &mut count,
            size_of::<RAWINPUTDEVICE>() as u32,
        )
    };
    if filled == u32::MAX {
        return None;
    }
    devices.truncate(filled as usize);
    let entries: Vec<RawInputRegistrationEntry> = devices
        .into_iter()
        .map(|d| RawInputRegistrationEntry {
            usage_page: d.usUsagePage,
            usage: d.usUsage,
            hwnd_target: d.hwndTarget as usize,
        })
        .collect();
    Some(inspect_keyboard_raw_input_ownership(
        &entries,
        hwnd as usize,
    ))
}

pub struct WindowsHotkeyListener {
    config: HotkeyConfig,
    running: Option<RunningHook>,
    hooks: HotkeyTapHooks,
    last_startup_hook_error: Option<u32>,
}

impl std::fmt::Debug for WindowsHotkeyListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowsHotkeyListener")
            .field("config", &self.config)
            .field("running", &self.running.is_some())
            .finish()
    }
}

impl Default for WindowsHotkeyListener {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsHotkeyListener {
    pub fn new() -> Self {
        Self {
            config: HotkeyConfig::default(),
            running: None,
            hooks: HotkeyTapHooks::default(),
            last_startup_hook_error: None,
        }
    }

    pub fn with_config(config: HotkeyConfig) -> Self {
        Self {
            config,
            running: None,
            hooks: HotkeyTapHooks::default(),
            last_startup_hook_error: None,
        }
    }

    pub fn set_tap_hooks(&mut self, hooks: HotkeyTapHooks) {
        self.hooks = hooks;
    }

    pub fn start(
        &mut self,
        binding: &HotkeyBinding,
        callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        self.start_with_timestamps(binding, Arc::new(move |ev, _ts_ns| callback(ev)))
    }

    pub fn start_with_timestamps(
        &mut self,
        binding: &HotkeyBinding,
        callback: TimestampedCallback,
    ) -> Result<()> {
        let compiled = validate_windows_binding(binding)?;
        let accept_injected = accept_injected_from_env();

        self.stop()?;

        let shared_binding = Arc::new(SharedWindowsBinding::new(compiled));
        let signals = Arc::new(TapSignals::new());
        let health_signals = Arc::new(WindowsHealthSignals::new());
        let delivery_gate = Arc::new(CallbackDeliveryGate::new());
        let exit_state = Arc::new(LoopExitState::new());
        let ensure_slot: EnsureReplySlot = Arc::new(Mutex::new(None));

        let shared_for_thread = Arc::clone(&shared_binding);
        let cb_for_thread = Arc::clone(&callback);
        let delivery_gate_for_thread = Arc::clone(&delivery_gate);
        let signals_for_thread = Arc::clone(&signals);
        let health_for_thread = Arc::clone(&health_signals);
        let exit_for_thread = Arc::clone(&exit_state);
        let ensure_for_thread = Arc::clone(&ensure_slot);
        let hooks_for_thread = self.hooks.clone();
        let config = self.config;

        let (ready_tx, ready_rx) =
            mpsc::sync_channel::<std::result::Result<ReadyHook, StartupFailure>>(1);

        let thread = thread::Builder::new()
            .name("inflect-hotkey".to_owned())
            .spawn(move || {
                run_hook_thread(
                    compiled,
                    config,
                    accept_injected,
                    shared_for_thread,
                    cb_for_thread,
                    delivery_gate_for_thread,
                    signals_for_thread,
                    health_for_thread,
                    exit_for_thread,
                    ensure_for_thread,
                    hooks_for_thread,
                    ready_tx,
                );
            })
            .map_err(|err| InflectError::Io(format!("failed to spawn hotkey thread: {err}")))?;

        match ready_rx.recv() {
            Ok(Ok(ready)) => {
                self.last_startup_hook_error = None;
                self.running = Some(RunningHook {
                    exit_state,
                    ensure_slot,
                    thread,
                    binding: binding.clone(),
                    shared_binding,
                    callback,
                    delivery_gate,
                    tap_kind: ready.tap_kind,
                    signals,
                    health_signals,
                });
                Ok(())
            }
            Ok(Err(failure)) => {
                stop_message_loop(&exit_state, thread);
                match failure {
                    StartupFailure::HookInstall { code, err } => {
                        self.last_startup_hook_error = Some(code);
                        Err(err)
                    }
                    StartupFailure::Other(err) => Err(err),
                }
            }
            Err(_) => {
                stop_message_loop(&exit_state, thread);
                Err(InflectError::Io(
                    "hotkey listener thread exited before starting".to_owned(),
                ))
            }
        }
    }

    pub fn validate_binding(&self, binding: &HotkeyBinding) -> Result<()> {
        validate_windows_binding(binding).map(|_| ())
    }

    pub fn update_binding(&mut self, binding: &HotkeyBinding) -> Result<()> {
        let compiled = validate_windows_binding(binding)?;
        let Some(running) = self.running.as_mut() else {
            return Ok(());
        };
        if running.exit_state.is_loop_exited() {
            return Err(InflectError::Io(
                "hotkey listener loop is no longer running".to_owned(),
            ));
        }
        let exit_state = &running.exit_state;
        running.shared_binding.try_publish(compiled, || {
            if exit_state.post_if_alive(WM_APP_BINDING_UPDATED) {
                Ok(())
            } else {
                Err(InflectError::Io(
                    "failed to notify hotkey listener of binding update".to_owned(),
                ))
            }
        })?;
        running.binding = binding.clone();
        Ok(())
    }

    pub fn stop(&mut self) -> Result<()> {
        if let Some(running) = self.running.take() {
            stop_message_loop(&running.exit_state, running.thread);
            emit_release_if_delivered_hold(
                &running.delivery_gate,
                &running.signals,
                &running.callback,
            );
        }
        Ok(())
    }

    pub fn ensure_active(&mut self) -> Result<HotkeyTapCheck> {
        let Some(running) = self.running.as_ref() else {
            return Ok(HotkeyTapCheck::NotRunning);
        };

        if !running.thread.is_finished() && !running.exit_state.is_loop_exited() {
            let (reply_tx, reply_rx) = mpsc::sync_channel::<Result<HotkeyTapCheck>>(1);
            *running
                .ensure_slot
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(reply_tx);
            if running.exit_state.post_if_alive(WM_APP_ENSURE_ACTIVE)
                && let Ok(Ok(check)) = reply_rx.recv_timeout(ENSURE_ACTIVE_TIMEOUT)
            {
                return Ok(check);
            }
        }

        let binding = running.binding.clone();
        let callback = Arc::clone(&running.callback);
        self.stop()?;
        self.start_with_timestamps(&binding, callback)?;
        let tap_kind = self
            .running
            .as_ref()
            .map(|r| r.tap_kind)
            .unwrap_or(HotkeyTapKind::Active);
        Ok(HotkeyTapCheck::Recreated { tap_kind })
    }

    pub fn is_listen_only(&self) -> Option<bool> {
        self.running
            .as_ref()
            .filter(|r| r.health_signals.keyboard_hook_live())
            .map(|r| r.tap_kind == HotkeyTapKind::ListenOnly)
    }

    pub fn received_event(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| r.signals.received_event())
    }

    pub fn reenable_count(&self) -> u64 {
        self.running
            .as_ref()
            .map_or(0, |r| r.signals.reenable_count())
    }

    pub fn tap_stats(&self) -> HotkeyTapStats {
        match self.running.as_ref() {
            Some(running) => HotkeyTapStats {
                tap_kind: running
                    .health_signals
                    .keyboard_hook_live()
                    .then_some(running.tap_kind),
                received_event: running.signals.received_event(),
                reenable_count: running.signals.reenable_count(),
            },
            None => HotkeyTapStats::default(),
        }
    }

    pub fn health(&self) -> WindowsHotkeyHealth {
        match self.running.as_ref() {
            Some(running) => running.health_signals.snapshot(),
            None => WindowsHotkeyHealth {
                last_hook_install_error: self.last_startup_hook_error,
                ..WindowsHotkeyHealth::default()
            },
        }
    }
}

impl Drop for WindowsHotkeyListener {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Reports whether the foreground thread's active keyboard layout maps characters through AltGr.
pub fn active_layout_has_altgr() -> bool {
    hkl_has_altgr(active_foreground_hkl())
}

fn active_foreground_hkl() -> HKL {
    unsafe {
        let fg = GetForegroundWindow();
        let thread_id = if !fg.is_null() {
            GetWindowThreadProcessId(fg, ptr::null_mut())
        } else {
            0
        };
        GetKeyboardLayout(thread_id)
    }
}

fn hkl_has_altgr(hkl: HKL) -> bool {
    if hkl.is_null() {
        return false;
    }
    layout_has_altgr_with(|ch| unsafe { VkKeyScanExW(ch, hkl) })
}

fn accept_injected_from_env() -> bool {
    let val = std::env::var(ACCEPT_INJECTED_ENV).ok();
    parse_accept_injected_env(val.as_deref())
}

fn epoch_now_ms() -> u64 {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn is_physical_key_down(key: PhysicalKey) -> bool {
    physical_to_vk(key).is_some_and(|vk| async_key_state_is_down(unsafe { GetAsyncKeyState(vk) }))
}

fn emit_release_if_delivered_hold(
    delivery_gate: &CallbackDeliveryGate,
    signals: &TapSignals,
    callback: &TimestampedCallback,
) -> bool {
    if let Some((ev, ts_ns)) =
        delivery_gate.take_stop_release(signals, monotonic_now_ns(), epoch_now_ms())
    {
        let _ = catch_unwind(AssertUnwindSafe(|| callback(ev, ts_ns)));
        true
    } else {
        false
    }
}

fn stop_message_loop(exit_state: &LoopExitState, thread: JoinHandle<()>) {
    let _ = wait_and_join_thread(thread, STOP_JOIN_TIMEOUT, |step| {
        exit_state.wake_and_wait_done(step)
    });
}

fn ensure_window_class_registered(hinstance: HINSTANCE) -> Result<()> {
    static CLASS_INIT: RetryUntilOkOnce = RetryUntilOkOnce::new();
    CLASS_INIT
        .get_or_try_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: ptr::null_mut(),
                hCursor: ptr::null_mut(),
                hbrBackground: ptr::null_mut(),
                lpszMenuName: ptr::null(),
                lpszClassName: window_class_utf16().as_ptr(),
                hIconSm: ptr::null_mut(),
            };
            let atom = unsafe { RegisterClassExW(&wc) };
            if atom != 0 {
                Ok(())
            } else {
                let err = unsafe { GetLastError() };
                if err == ERROR_CLASS_ALREADY_EXISTS {
                    Ok(())
                } else {
                    Err(err)
                }
            }
        })
        .map_err(|code| InflectError::Io(format!("RegisterClassExW failed (error {code})")))
}

#[allow(clippy::too_many_arguments)]
fn run_hook_thread(
    compiled: crate::hotkey::state::CompiledBinding,
    config: HotkeyConfig,
    accept_injected: bool,
    shared_binding: Arc<SharedWindowsBinding>,
    callback: TimestampedCallback,
    delivery_gate: Arc<CallbackDeliveryGate>,
    signals: Arc<TapSignals>,
    health_signals: Arc<WindowsHealthSignals>,
    exit_state: Arc<LoopExitState>,
    ensure_slot: EnsureReplySlot,
    hooks: HotkeyTapHooks,
    ready_tx: mpsc::SyncSender<std::result::Result<ReadyHook, StartupFailure>>,
) {
    let _exit_guard = LoopExitGuard(Arc::clone(&exit_state));

    // Raise priority so transcription CPU saturation cannot starve `WH_KEYBOARD_LL` past
    // `LowLevelHooksTimeout`. The thread blocks in `GetMessageW` while idle.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    exit_state.set_thread_id(unsafe { GetCurrentThreadId() });

    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    if let Err(err) = ensure_window_class_registered(hinstance) {
        let _ = ready_tx.send(Err(StartupFailure::Other(err)));
        return;
    }

    // Hidden top-level window (never shown, no taskbar icon) so it receives broadcast
    // `WM_POWERBROADCAST` messages as well as WTS session notices and Raw Input.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            window_class_utf16().as_ptr(),
            WINDOW_TITLE_UTF16.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        let code = unsafe { GetLastError() };
        let _ = ready_tx.send(Err(StartupFailure::Other(InflectError::Io(format!(
            "CreateWindowExW failed for hotkey listener (error {code})"
        )))));
        return;
    }
    exit_state.set_hwnd(hwnd);

    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hinstance, 0) };
    if hook.is_null() {
        let code = unsafe { GetLastError() };
        health_signals.record_hook_install_error(code);
        exit_state.mark_loop_exited();
        unsafe { DestroyWindow(hwnd) };
        let _ = ready_tx.send(Err(StartupFailure::HookInstall {
            code,
            err: InflectError::Deliver(format!(
                "SetWindowsHookExW(WH_KEYBOARD_LL) failed (error {code})"
            )),
        }));
        return;
    }
    health_signals.set_keyboard_hook_live(true);

    let cached_hkl = active_foreground_hkl();
    let cached_layout_has_altgr = hkl_has_altgr(cached_hkl);
    let processor =
        WindowsHotkeyProcessor::new(compiled, config, Arc::clone(&signals), accept_injected);
    let ready_payload = ReadyHook {
        tap_kind: HotkeyTapKind::Active,
    };

    let mut state = ThreadHookState {
        hwnd,
        hinstance,
        hook,
        desktop_win_event: ptr::null_mut(),
        foreground_win_event: ptr::null_mut(),
        power_notify: 0,
        wts_registered: false,
        raw_input_registered: false,
        hold_timer_active: false,
        altgr_timer_active: false,
        processor,
        shared_binding,
        callback,
        delivery_gate,
        signals,
        health_signals,
        hooks,
        exit_state: Arc::clone(&exit_state),
        ensure_slot,
        startup_ready: Some((ready_tx, ready_payload)),
        pending_events: VecDeque::with_capacity(8),
        drain_events_posted: false,
        drain_hooks_posted: false,
        witness_reinstall_pending: false,
        witness_reinstall_posted: false,
        pending_menu_mask: false,
        menu_mask_posted: false,
        pending_layout_refresh: false,
        layout_refresh_posted: false,
        altgr_timer_sync_posted: false,
        layout_cache: LayoutAltGrCache::new(cached_hkl as isize, cached_layout_has_altgr),
    };
    state.ensure_aux_registrations();

    HOOK_STATE.with(|cell| {
        *cell.borrow_mut() = Some(state);
    });

    // Post `WM_APP_READY` before entering `GetMessageW` so `start()` returns only once the loop
    // is actively pumping messages. Fail startup immediately if the post fails.
    if unsafe { PostMessageW(hwnd, WM_APP_READY, 0, 0) } == 0 {
        let code = unsafe { GetLastError() };
        exit_state.mark_loop_exited();
        HOOK_STATE.with(|cell| {
            if let Some(mut state) = cell.borrow_mut().take() {
                let ready_tx = state.startup_ready.take().map(|(tx, _)| tx);
                state.cleanup_win32_resources();
                if let Some(tx) = ready_tx {
                    let _ = tx.send(Err(StartupFailure::Other(InflectError::Io(format!(
                        "PostMessageW(WM_APP_READY) failed (error {code})"
                    )))));
                }
            }
        });
        return;
    }

    let mut msg: MSG = unsafe { zeroed() };
    while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        drain_stranded_work();
        if exit_state.stop_requested.load(Ordering::Acquire) {
            break;
        }
    }

    // Mark loop exited BEFORE destroying `hwnd` so no external thread can post to a recycled handle.
    exit_state.mark_loop_exited();
    HOOK_STATE.with(|cell| {
        if let Some(mut state) = cell.borrow_mut().take() {
            state.cleanup_win32_resources();
        }
    });
}

fn drain_stranded_work() {
    let flags = with_state_mut(|state| {
        state.sync_altgr_defer_timer();
        state.sync_hold_timer();
        (
            state.pending_menu_mask,
            !state.pending_events.is_empty(),
            state.pending_layout_refresh,
            state.witness_reinstall_pending,
        )
    });

    let Some((menu_mask, has_events, layout_refresh, witness_reinstall)) = flags else {
        return;
    };

    if menu_mask {
        drain_pending_menu_mask();
    }
    if has_events {
        drain_pending_events();
    }
    if layout_refresh {
        refresh_cached_layout();
    }
    drain_pending_hooks();
    if witness_reinstall {
        let _ = handle_reinstall_hook(true);
    }
}

fn drain_pending_events() {
    let drained = with_state_mut(|state| {
        state.drain_events_posted = false;
        state.sync_hold_timer();
        state.sync_altgr_defer_timer();
        if state.pending_events.is_empty() {
            return None;
        }
        let events: Vec<_> = state.pending_events.drain(..).collect();
        Some((
            events,
            Arc::clone(&state.callback),
            Arc::clone(&state.delivery_gate),
            Arc::clone(&state.exit_state),
        ))
    })
    .flatten();

    if let Some((events, callback, delivery_gate, exit_state)) = drained {
        deliver_event_batch(events, |(ev, ts_ns)| {
            let stopping = exit_state.stop_requested.load(Ordering::Acquire);
            if delivery_gate.should_deliver(ev.kind, stopping) {
                callback(ev, ts_ns);
            }
        });
    }
}

fn drain_pending_hooks() {
    let pending = with_state_mut(|state| {
        state.drain_hooks_posted = false;
        let first = state.signals.take_pending_first_event();
        let reenable = state.signals.take_pending_reenable();
        if first.is_none() && reenable.is_none() {
            return None;
        }
        Some((first, reenable, state.hooks.clone()))
    })
    .flatten();

    if let Some((first, reenable, hooks)) = pending {
        if let Some(unit) = first
            && let Some(cb) = &hooks.on_first_event
        {
            let _ = catch_unwind(AssertUnwindSafe(|| cb(HotkeyTapKind::Active, unit)));
        }
        if let Some(count) = reenable
            && let Some(cb) = &hooks.on_reenable
        {
            let _ = catch_unwind(AssertUnwindSafe(|| cb(count)));
        }
    }
}

fn send_menu_mask_key() {
    let down = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_MENU_MASK,
                wScan: 0,
                dwFlags: 0,
                time: 0,
                dwExtraInfo: INPUT_MARKER,
            },
        },
    };
    let up = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_MENU_MASK,
                wScan: 0,
                dwFlags: KEYEVENTF_KEYUP,
                time: 0,
                dwExtraInfo: INPUT_MARKER,
            },
        },
    };
    let inputs = [down, up];
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        );
    }
}

fn drain_pending_menu_mask() {
    let should_send = with_state_mut(|state| {
        state.menu_mask_posted = false;
        let pending = state.pending_menu_mask;
        state.pending_menu_mask = false;
        pending && !state.exit_state.stop_requested.load(Ordering::Acquire)
    })
    .unwrap_or(false);

    if should_send {
        send_menu_mask_key();
    }
}

fn refresh_cached_layout() {
    let hkl = active_foreground_hkl();
    let hkl_key = hkl as isize;
    let needs_probe = with_state_mut(|state| {
        state.layout_refresh_posted = false;
        state.pending_layout_refresh = false;
        if hkl_key == 0 {
            return false;
        }
        matches!(
            state.layout_cache.check_hkl(hkl_key),
            LayoutLookup::NeedsRefresh
        )
    })
    .unwrap_or(false);

    if needs_probe {
        let has_altgr = hkl_has_altgr(hkl);
        let _ = with_state_mut(|state| {
            state.layout_cache.record_probed(hkl_key, has_altgr);
            if let Some(ev) = state.processor.on_layout_refreshed(has_altgr) {
                state.pending_events.push_back(ev);
            }
            state.sync_altgr_defer_timer();
            state.sync_hold_timer();
        });
    } else {
        let _ = with_state_mut(|state| {
            let has_altgr = state.layout_cache.current_has_altgr();
            if let Some(ev) = state.processor.on_layout_refreshed(has_altgr) {
                state.pending_events.push_back(ev);
            }
            state.sync_altgr_defer_timer();
            state.sync_hold_timer();
        });
    }
    drain_pending_events();
}

fn handle_altgr_defer_timer() {
    let _ = with_state_mut(|state| {
        if state.altgr_timer_active && !state.hwnd.is_null() {
            unsafe { KillTimer(state.hwnd, ALTGR_DEFER_TIMER_ID) };
            state.altgr_timer_active = false;
        }
        if !state.exit_state.stop_requested.load(Ordering::Acquire)
            && let Some(ev) = state.processor.flush_deferred_lctrl()
        {
            state.pending_events.push_back(ev);
        }
        state.sync_hold_timer();
    });
    drain_pending_events();
}

fn handle_reinstall_hook(from_witness: bool) -> Result<HotkeyTapCheck> {
    let extracted = with_state_mut(|state| {
        if from_witness {
            state.witness_reinstall_posted = false;
            state.witness_reinstall_pending = false;
            if !state.hook.is_null() && !state.processor.is_witness_reinstall_still_needed() {
                return None;
            }
        }
        Some((state.hook, state.hinstance))
    });

    let Some(maybe_pair) = extracted else {
        return Ok(HotkeyTapCheck::NotRunning);
    };
    let Some((old_hook, hinstance)) = maybe_pair else {
        return Ok(HotkeyTapCheck::AlreadyEnabled);
    };

    // Install the replacement BEFORE removing the existing hook so a failed install preserves the
    // working hook.
    let new_hook =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hinstance, 0) };
    if new_hook.is_null() {
        let code = unsafe { GetLastError() };
        let now_mono_ns = monotonic_now_ns();
        let now_mono_ms = now_mono_ns / 1_000_000;
        let now_epoch_ms = epoch_now_ms();
        let _ = with_state_mut(|state| {
            state.health_signals.record_hook_install_error(code);
            state
                .processor
                .record_hook_refresh_failed(from_witness, now_mono_ms);
            if state.hook.is_null() {
                state.health_signals.set_keyboard_hook_live(false);
                if let Some(release) = state.processor.reconcile(
                    now_mono_ns,
                    now_epoch_ms,
                    is_physical_key_down,
                    state.layout_cache.current_has_altgr(),
                    true,
                ) {
                    state.pending_events.push_back(release);
                }
                state.sync_altgr_defer_timer();
                state.sync_hold_timer();
            }
        });
        drain_pending_events();
        return Err(InflectError::Deliver(format!(
            "SetWindowsHookExW(WH_KEYBOARD_LL) reinstall failed (error {code})"
        )));
    }

    let hook_was_present = !old_hook.is_null();
    let _ = with_state_mut(|state| {
        state.hook = new_hook;
        state.health_signals.set_keyboard_hook_live(true);
    });
    let unhook_succeeded = hook_was_present && unsafe { UnhookWindowsHookEx(old_hook) != 0 };

    let now_mono_ns = monotonic_now_ns();
    let now_mono_ms = now_mono_ns / 1_000_000;
    let now_epoch_ms = epoch_now_ms();

    let check = with_state_mut(|state| {
        let outcome = state.processor.complete_hook_refresh(
            hook_was_present,
            unhook_succeeded,
            from_witness,
            now_mono_ms,
        );
        if let Some(release) = state.processor.reconcile(
            now_mono_ns,
            now_epoch_ms,
            is_physical_key_down,
            state.layout_cache.current_has_altgr(),
            false,
        ) {
            state.pending_events.push_back(release);
        }
        state.sync_altgr_defer_timer();
        state.sync_hold_timer();
        match outcome {
            EnsureActiveOutcome::AlreadyEnabled => HotkeyTapCheck::AlreadyEnabled,
            EnsureActiveOutcome::Reenabled { count } => HotkeyTapCheck::Reenabled { count },
        }
    })
    .unwrap_or(HotkeyTapCheck::AlreadyEnabled);

    drain_pending_events();
    drain_pending_hooks();
    Ok(check)
}

fn dispatch_system_notice(notice: SystemNotice) {
    let _ = with_state_mut(|state| {
        state.ensure_aux_registrations();
    });
    if plan_system_notice(notice).refresh_layout {
        refresh_cached_layout();
    }
    let now_mono_ns = monotonic_now_ns();
    let now_epoch_ms = epoch_now_ms();

    let actions = with_state_mut(|state| {
        let outcome = state.processor.handle_system_notice(
            notice,
            now_mono_ns,
            now_epoch_ms,
            is_physical_key_down,
            state.layout_cache.current_has_altgr(),
        );
        if let Some(release) = outcome.release_event {
            state.pending_events.push_back(release);
        }
        state.sync_altgr_defer_timer();
        state.sync_hold_timer();
        outcome.should_refresh_hook || state.hook.is_null()
    });

    if let Some(should_refresh_hook) = actions {
        drain_pending_events();
        if should_refresh_hook {
            let _ = handle_reinstall_hook(false);
        }
    }
}

fn handle_raw_input_message(lparam: LPARAM) {
    let mut raw: RAWINPUT = unsafe { zeroed() };
    let mut size = size_of::<RAWINPUT>() as u32;
    let copied = unsafe {
        GetRawInputData(
            lparam as HRAWINPUT,
            RID_INPUT,
            (&mut raw as *mut RAWINPUT).cast::<c_void>(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if copied == u32::MAX {
        return;
    }

    if raw.header.dwType != RIM_TYPEKEYBOARD {
        return;
    }
    let kbd = unsafe { raw.data.keyboard };
    let packet = RawKeyboardPacket {
        is_keyboard_type: true,
        has_device: !raw.header.hDevice.is_null(),
        vkey: kbd.VKey,
        make_code: kbd.MakeCode,
        flags: kbd.Flags,
    };

    let now_mono_ns = monotonic_now_ns();
    let now_epoch_ms = epoch_now_ms();
    let (post_hwnd, has_release, has_reenable) = with_state_mut(|state| {
        let outcome = state.processor.process_raw_keyboard_packet(
            packet,
            now_mono_ns,
            now_epoch_ms,
            is_physical_key_down,
        );
        let has_release = if let Some(release) = outcome.release_event {
            state.pending_events.push_back(release);
            true
        } else {
            false
        };
        let has_reenable = outcome.reenable_confirmed_count.is_some();
        state.sync_hold_timer();
        let post_hwnd = if outcome.should_reinstall_hook {
            state.witness_reinstall_pending = true;
            if !state.witness_reinstall_posted && !state.hwnd.is_null() {
                state.witness_reinstall_posted = true;
                Some(state.hwnd)
            } else {
                None
            }
        } else {
            None
        };
        (post_hwnd, has_release, has_reenable)
    })
    .unwrap_or((None, false, false));

    if has_release {
        drain_pending_events();
    }
    if has_reenable {
        drain_pending_hooks();
    }
    if let Some(hwnd) = post_hwnd
        && unsafe { PostMessageW(hwnd, WM_APP_WITNESS_REINSTALL, 0, 0) == 0 }
    {
        let _ = with_state_mut(|state| {
            state.witness_reinstall_posted = false;
        });
    }
}

fn handle_hold_poll_timer() {
    let now_mono_ns = monotonic_now_ns();
    let now_epoch_ms = epoch_now_ms();
    let _ = with_state_mut(|state| {
        if state.processor.is_active()
            && let Some(release) = state.processor.reconcile(
                now_mono_ns,
                now_epoch_ms,
                is_physical_key_down,
                state.layout_cache.current_has_altgr(),
                false,
            )
        {
            state.pending_events.push_back(release);
        }
        state.sync_hold_timer();
    });
    drain_pending_events();
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(notice) = classify_win_event(event) {
            dispatch_system_notice(notice);
        }
    }));
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| -> Option<LRESULT> {
        if code != HC_ACTION as i32 || lparam == 0 {
            return None;
        }
        let transition = decode_ll_transition(wparam)?;
        let kbd = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let raw_event = RawLlKeyEvent {
            transition,
            vk_code: kbd.vkCode,
            scan_code: kbd.scanCode,
            flags: kbd.flags,
            time_ms: kbd.time,
            extra_info: kbd.dwExtraInfo,
        };

        let fg_hkl = if event_needs_layout_check(raw_event) {
            Some(active_foreground_hkl() as isize)
        } else {
            None
        };

        let now_tick_ms = unsafe { GetTickCount() };
        let now_mono_ns = monotonic_now_ns();
        let now_epoch_ms = epoch_now_ms();

        let (
            swallow,
            post_events_hwnd,
            post_hooks_hwnd,
            post_menu_mask_hwnd,
            post_layout_hwnd,
            post_altgr_timer_hwnd,
        ) = with_state_mut(|state| {
            if state.exit_state.stop_requested.load(Ordering::Acquire) {
                state.processor.begin_stop();
            }
            if !state.processor.is_stopping()
                && let Some(release) = state.processor.try_refresh_binding(
                    &state.shared_binding,
                    now_mono_ns,
                    now_epoch_ms,
                )
            {
                state.pending_events.push_back(release);
            }

            let layout_lookup = match fg_hkl {
                Some(hkl) => state.layout_cache.check_hkl(hkl),
                None => LayoutLookup::Known {
                    has_altgr: state.layout_cache.current_has_altgr(),
                },
            };
            let post_layout_hwnd = if layout_lookup == LayoutLookup::NeedsRefresh {
                state.pending_layout_refresh = true;
                if !state.layout_refresh_posted && !state.hwnd.is_null() {
                    state.layout_refresh_posted = true;
                    Some(state.hwnd)
                } else {
                    None
                }
            } else {
                None
            };

            let processed = state.processor.process_ll_event_with_layout_lookup(
                raw_event,
                now_tick_ms,
                now_mono_ns,
                now_epoch_ms,
                layout_lookup,
            );
            if processed.ignored_injected_matched_binding {
                state.health_signals.record_ignored_injected_binding_event();
            }
            if processed.first_event_triggered {
                state
                    .health_signals
                    .record_first_event_time_source(processed.time_source);
            }
            for (ev, ts_ns) in processed.ordered_events().into_iter().flatten() {
                state.pending_events.push_back((ev, ts_ns));
            }
            if processed.needs_menu_mask {
                state.pending_menu_mask = true;
            }

            let hwnd = (!state.hwnd.is_null()).then_some(state.hwnd);
            let post_events_hwnd = if !state.pending_events.is_empty()
                && !state.drain_events_posted
                && let Some(h) = hwnd
            {
                state.drain_events_posted = true;
                Some(h)
            } else {
                None
            };
            let post_hooks_hwnd = if (processed.first_event_triggered
                || processed.reenable_confirmed_count.is_some())
                && !state.drain_hooks_posted
                && let Some(h) = hwnd
            {
                state.drain_hooks_posted = true;
                Some(h)
            } else {
                None
            };
            let post_menu_mask_hwnd = if state.pending_menu_mask
                && !state.menu_mask_posted
                && let Some(h) = hwnd
            {
                state.menu_mask_posted = true;
                Some(h)
            } else {
                None
            };
            let post_altgr_timer_hwnd = if (processed.arm_altgr_defer_timer
                || processed.cancel_altgr_defer_timer)
                && !state.altgr_timer_sync_posted
                && let Some(h) = hwnd
            {
                state.altgr_timer_sync_posted = true;
                Some(h)
            } else {
                None
            };

            (
                processed.decision.swallow,
                post_events_hwnd,
                post_hooks_hwnd,
                post_menu_mask_hwnd,
                post_layout_hwnd,
                post_altgr_timer_hwnd,
            )
        })
        .unwrap_or((false, None, None, None, None, None));

        // Dispatch callbacks, SendInput menu-masking, layout probes, and timers asynchronously on
        // the message loop so `WH_KEYBOARD_LL` never blocks.
        if let Some(hwnd) = post_menu_mask_hwnd
            && unsafe { PostMessageW(hwnd, WM_APP_MENU_MASK, 0, 0) == 0 }
        {
            let _ = with_state_mut(|state| state.menu_mask_posted = false);
        }
        if let Some(hwnd) = post_events_hwnd
            && unsafe { PostMessageW(hwnd, WM_APP_DRAIN_EVENTS, 0, 0) == 0 }
        {
            let _ = with_state_mut(|state| state.drain_events_posted = false);
        }
        if let Some(hwnd) = post_hooks_hwnd
            && unsafe { PostMessageW(hwnd, WM_APP_DRAIN_HOOKS, 0, 0) == 0 }
        {
            let _ = with_state_mut(|state| state.drain_hooks_posted = false);
        }
        if let Some(hwnd) = post_layout_hwnd
            && unsafe { PostMessageW(hwnd, WM_APP_REFRESH_LAYOUT, 0, 0) == 0 }
        {
            let _ = with_state_mut(|state| state.layout_refresh_posted = false);
        }
        if let Some(hwnd) = post_altgr_timer_hwnd
            && unsafe { PostMessageW(hwnd, WM_APP_SYNC_ALTGR_TIMER, 0, 0) == 0 }
        {
            let _ = with_state_mut(|state| state.altgr_timer_sync_posted = false);
        }

        swallow.then_some(1)
    }));

    match result {
        Ok(Some(swallow_lresult)) => swallow_lresult,
        _ => unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) },
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| -> Option<LRESULT> {
        match msg {
            WM_APP_READY => {
                let startup = with_state_mut(|state| {
                    let stop_requested = state.exit_state.stop_requested.load(Ordering::Acquire);
                    (state.startup_ready.take(), stop_requested)
                });
                if let Some((ready, stop_requested)) = startup {
                    if let Some((tx, payload)) = ready
                        && tx.send(Ok(payload)).is_err()
                    {
                        unsafe { PostQuitMessage(0) };
                        return Some(0);
                    }
                    if stop_requested {
                        unsafe { PostQuitMessage(0) };
                    }
                }
                Some(0)
            }
            WM_APP_STOP => {
                let _ = with_state_mut(|state| {
                    state
                        .exit_state
                        .stop_requested
                        .store(true, Ordering::Release);
                    state.processor.begin_stop();
                });
                unsafe { PostQuitMessage(0) };
                Some(0)
            }
            WM_CLOSE => {
                let _ = with_state_mut(|state| {
                    state
                        .exit_state
                        .stop_requested
                        .store(true, Ordering::Release);
                    state.processor.begin_stop();
                });
                unsafe { PostQuitMessage(0) };
                Some(0)
            }
            WM_DESTROY => {
                let startup_tx = with_state_mut(|state| {
                    state.exit_state.invalidate_hwnd();
                    state
                        .exit_state
                        .stop_requested
                        .store(true, Ordering::Release);
                    state.processor.begin_stop();
                    if state.wts_registered && !hwnd.is_null() {
                        unsafe { WTSUnRegisterSessionNotification(hwnd) };
                        state.wts_registered = false;
                        state.health_signals.set_wts_session_registered(false);
                    }
                    state.release_raw_input_if_owned(hwnd);
                    state.hold_timer_active = false;
                    state.altgr_timer_active = false;
                    state.hwnd = ptr::null_mut();
                    state.startup_ready.take().map(|(tx, _)| tx)
                })
                .flatten();
                if let Some(tx) = startup_tx {
                    let _ = tx.send(Err(StartupFailure::Other(InflectError::Io(
                        "hotkey listener window destroyed before startup completed".to_owned(),
                    ))));
                }
                unsafe { PostQuitMessage(0) };
                Some(0)
            }
            WM_APP_DRAIN_EVENTS => {
                drain_pending_events();
                Some(0)
            }
            WM_APP_DRAIN_HOOKS => {
                drain_pending_hooks();
                Some(0)
            }
            WM_APP_BINDING_UPDATED => {
                let now_mono_ns = monotonic_now_ns();
                let now_epoch_ms = epoch_now_ms();
                let _ = with_state_mut(|state| {
                    if let Some(release) = state.processor.refresh_binding(
                        &state.shared_binding,
                        now_mono_ns,
                        now_epoch_ms,
                    ) {
                        state.pending_events.push_back(release);
                    }
                    if let Some(release) = state.processor.reconcile(
                        now_mono_ns,
                        now_epoch_ms,
                        is_physical_key_down,
                        state.layout_cache.current_has_altgr(),
                        false,
                    ) {
                        state.pending_events.push_back(release);
                    }
                    state.sync_altgr_defer_timer();
                    state.sync_hold_timer();
                });
                drain_pending_events();
                Some(0)
            }
            WM_APP_ENSURE_ACTIVE => {
                let reply_tx = with_state_mut(|state| {
                    state.ensure_aux_registrations();
                    state
                        .ensure_slot
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take()
                })
                .flatten();
                let outcome = handle_reinstall_hook(false);
                if let Some(tx) = reply_tx {
                    let _ = tx.send(outcome);
                }
                Some(0)
            }
            WM_APP_WITNESS_REINSTALL => {
                let _ = handle_reinstall_hook(true);
                Some(0)
            }
            WM_APP_MENU_MASK => {
                drain_pending_menu_mask();
                Some(0)
            }
            WM_APP_REFRESH_LAYOUT => {
                refresh_cached_layout();
                Some(0)
            }
            WM_APP_SYNC_ALTGR_TIMER => {
                let _ = with_state_mut(|state| {
                    state.altgr_timer_sync_posted = false;
                    state.sync_altgr_defer_timer();
                });
                Some(0)
            }
            WM_INPUT => {
                handle_raw_input_message(lparam);
                None
            }
            WM_TIMER => {
                if wparam == HOLD_POLL_TIMER_ID {
                    handle_hold_poll_timer();
                    Some(0)
                } else if wparam == ALTGR_DEFER_TIMER_ID {
                    handle_altgr_defer_timer();
                    Some(0)
                } else {
                    None
                }
            }
            WM_POWERBROADCAST => {
                if let Some(notice) = classify_power_broadcast(wparam) {
                    dispatch_system_notice(notice);
                }
                Some(1)
            }
            WM_WTSSESSION_CHANGE => {
                if let Some(notice) = classify_wts_session_change(wparam) {
                    dispatch_system_notice(notice);
                }
                Some(0)
            }
            WM_INPUTLANGCHANGE => {
                refresh_cached_layout();
                None
            }
            _ => None,
        }
    }));

    match result {
        Ok(Some(lresult)) => lresult,
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
