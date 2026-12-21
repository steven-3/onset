//! Idempotent shutdown coordination across normal Quit, `WM_CLOSE`, `WM_ENDSESSION`, and unwinds.
//!
//! Splits immediate GUI teardown (hide bar, remove tray icon, close observer mailbox) from the
//! off-thread `engine.shutdown()` join so the window thread never blocks indefinitely.

use crate::RecordingBar;
use crate::observer::UiMailbox;
use crate::process::append_shell_log;
use crate::tray::TrayIcon;
use inflect_engine::Engine;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, TranslateMessage, WM_QUIT,
};

pub(crate) const NORMAL_QUIT_TIMEOUT: Duration = Duration::from_secs(5);
const ENDSESSION_TIMEOUT: Duration = Duration::from_secs(1);

/// Manual-reset kernel event signaled when the shutdown worker finishes `engine.shutdown()`.
/// Falls back to a condvar if `CreateEventW` fails.
struct ShutdownEvent {
    handle: usize,
    done: Mutex<bool>,
    condvar: Condvar,
}

impl ShutdownEvent {
    fn new() -> Self {
        // SAFETY: Unnamed manual-reset event initialized to nonsignaled.
        let raw = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        Self {
            handle: raw as usize,
            done: Mutex::new(false),
            condvar: Condvar::new(),
        }
    }

    fn signal(&self) {
        {
            let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
            *done = true;
        }
        self.condvar.notify_all();
        if self.handle != 0 {
            // SAFETY: `self.handle` is a live manual-reset event handle owned by `Self`.
            unsafe {
                SetEvent(self.handle as HANDLE);
            }
        }
    }

    fn is_signaled(&self) -> bool {
        *self.done.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait_bounded(&self, timeout: Duration) {
        if self.is_signaled() {
            return;
        }
        if self.handle != 0 {
            let ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
            // SAFETY: `self.handle` is a live event handle; waits up to `ms` without pumping.
            unsafe {
                let _ = WaitForSingleObject(self.handle as HANDLE, ms);
            }
            return;
        }
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + timeout;
        while !*done {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (guard, result) = self
                .condvar
                .wait_timeout(done, rem)
                .unwrap_or_else(|e| e.into_inner());
            done = guard;
            if result.timed_out() {
                break;
            }
        }
    }

    /// Pumps messages until the worker is done or `timeout` has passed. Returns whether the
    /// worker finished.
    fn wait_pumping(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut msg = MSG::default();
        loop {
            if self.is_signaled() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            // One message per pass, so a busy queue cannot outlast the deadline.
            // SAFETY: Standard Win32 non-blocking message pump on the GUI thread.
            if unsafe { PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if msg.message != WM_QUIT {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                continue;
            }
            // Measured after the peek, which can itself run sent messages.
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return self.is_signaled();
            };
            if self.handle != 0 {
                let ms = remaining.as_millis().min(u128::from(u32::MAX - 1)) as u32;
                let raw = self.handle as HANDLE;
                // SAFETY: `raw` is a live event handle. `MWMO_INPUTAVAILABLE` ensures we wake
                // even if input arrived before this wait call.
                let wait = unsafe {
                    MsgWaitForMultipleObjectsEx(1, &raw, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
                };
                // Anything but "a message is waiting" ends the wait: the event, the timeout,
                // or a failed wait that would otherwise spin.
                if wait != WAIT_OBJECT_0 + 1 {
                    return self.is_signaled();
                }
            } else {
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
        }
    }
}

/// Signals the event when the shutdown worker ends, including when it unwinds.
struct SignalWhenDone(Arc<ShutdownEvent>);

impl Drop for SignalWhenDone {
    fn drop(&mut self) {
        self.0.signal();
    }
}

impl Drop for ShutdownEvent {
    fn drop(&mut self) {
        if self.handle != 0 {
            // SAFETY: All Arc clones (main thread and worker) have dropped.
            unsafe {
                CloseHandle(self.handle as HANDLE);
            }
            self.handle = 0;
        }
    }
}

struct ShutdownState {
    engine: Option<Engine>,
    tray_hwnd: usize,
    bar_body_hwnd: usize,
    bar_stop_hwnd: usize,
    started: bool,
}

pub(crate) struct ShutdownController {
    state: Mutex<ShutdownState>,
    started_flag: AtomicBool,
    endsession_flag: AtomicBool,
    mailbox: Arc<UiMailbox>,
    done: Arc<ShutdownEvent>,
    logs_dir: Option<PathBuf>,
}

impl ShutdownController {
    pub(crate) fn new(mailbox: Arc<UiMailbox>, logs_dir: Option<PathBuf>) -> Self {
        Self {
            state: Mutex::new(ShutdownState {
                engine: None,
                tray_hwnd: 0,
                bar_body_hwnd: 0,
                bar_stop_hwnd: 0,
                started: false,
            }),
            started_flag: AtomicBool::new(false),
            endsession_flag: AtomicBool::new(false),
            mailbox,
            done: Arc::new(ShutdownEvent::new()),
            logs_dir,
        }
    }

    pub(crate) fn set_tray_hwnd(&self, hwnd: HWND) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.tray_hwnd = hwnd as usize;
    }

    pub(crate) fn set_bar_hwnds(&self, (body, stop): (HWND, HWND)) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.bar_body_hwnd = body as usize;
        guard.bar_stop_hwnd = stop as usize;
    }

    pub(crate) fn set_engine(&self, engine: Engine) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.engine = Some(engine);
    }

    pub(crate) fn is_started(&self) -> bool {
        self.started_flag.load(Ordering::Acquire)
    }

    pub(crate) fn is_endsession(&self) -> bool {
        self.endsession_flag.load(Ordering::Acquire)
    }

    /// Runs once: hides the bar, removes the tray icon, detaches the observer mailbox, and
    /// spawns a worker thread to run `engine.shutdown()`.
    pub(crate) fn begin_shutdown(&self) {
        let (engine, tray_hwnd, bar_body_hwnd, bar_stop_hwnd) = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.started {
                return;
            }
            guard.started = true;
            self.started_flag.store(true, Ordering::Release);
            (
                guard.engine.take(),
                guard.tray_hwnd,
                guard.bar_body_hwnd,
                guard.bar_stop_hwnd,
            )
        };

        // Immediate GUI teardown while window handles are still valid.
        RecordingBar::hide_by_hwnds(bar_body_hwnd as HWND, bar_stop_hwnd as HWND);
        if tray_hwnd != 0 {
            TrayIcon::remove_by_hwnd(tray_hwnd as HWND);
        }
        self.mailbox.close();

        let Some(engine) = engine else {
            self.done.signal();
            return;
        };

        // From here on the engine is torn down by `engine.shutdown()` on the worker and never by
        // a drop. Dropping the last handle joins the engine thread, and which thread holds the
        // last handle is a race between the worker and the window thread. Leaking one handle
        // settles it: the process is exiting, and the helpers end with their job objects.
        std::mem::forget(engine.clone());

        let done = SignalWhenDone(Arc::clone(&self.done));
        let logs_dir = self.logs_dir.clone();
        let spawn = std::thread::Builder::new()
            .name("onset-shutdown".to_owned())
            .spawn(move || {
                let _done = done;
                engine.set_observer(None);
                if let Err(err) = engine.shutdown() {
                    append_shell_log(
                        logs_dir.as_deref(),
                        "shutdown",
                        &format!("engine.shutdown failed: {err}"),
                    );
                }
            });
        // A failed spawn drops the closure, and with it `SignalWhenDone`, so nobody waits.
        if let Err(err) = spawn {
            append_shell_log(
                self.logs_dir.as_deref(),
                "shutdown",
                &format!("Failed to spawn shutdown worker: {err}"),
            );
        }
    }

    pub(crate) fn begin_endsession_shutdown(&self) {
        self.endsession_flag.store(true, Ordering::Release);
        self.begin_shutdown();
        self.done.wait_bounded(ENDSESSION_TIMEOUT);
    }

    /// Returns whether the shutdown worker finished within `timeout`.
    pub(crate) fn wait_pumping(&self, timeout: Duration) -> bool {
        self.done.wait_pumping(timeout)
    }
}

/// Ensures `begin_shutdown()` runs while `TrayHostWindow` is still valid, including on unwind.
pub(crate) struct ShutdownBeginGuard(pub(crate) Arc<ShutdownController>);

impl Drop for ShutdownBeginGuard {
    fn drop(&mut self) {
        self.0.begin_shutdown();
    }
}
