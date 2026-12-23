//! Resident Windows application shell (`Onset.exe`): message loop, tray host window,
//! recording bar host, non-blocking shutdown on Quit and Windows session end.

use crate::dialogs;
use crate::first_run::{PROCESSOR_TOO_OLD, Processor};
use crate::menu_lists::{Microphones, SpeechModels};
use crate::menu_reader::{MenuReader, MenuSource};
use crate::model_setup::{Msg, Setup, load_memory};
use crate::model_thread::ModelThread;
use crate::model_work::WindowsModelWork;
use crate::observer::{HostSignals, QueuedEvent, UiMailbox, WM_APP_OBSERVER, WindowObserver};
use crate::presenter::{
    AppEvent, AppPresenter, BarAction, PresenterEffects, TimerAction, TimerId, user_error_message,
};
use crate::process::{
    InstanceAcquire, SHOW_EXISTING_ACK, acquire_or_notify_existing, append_shell_log,
    disable_power_throttling, enable_per_monitor_dpi_v2, install_panic_hook,
    open_folder_in_explorer, open_page, read_windows_themes, suppress_error_dialogs, to_wide,
};
use crate::recent::{RecentList, menu_read_wait, recent_menu_items, text_to_copy};
use crate::recent_source::{EngineRecentSource, copy_to_clipboard};
use crate::settings_menu::{
    LAUNCH_AT_LOGIN_ID, ListRead, MenuLists, MenuSettings, SettingChange, SettingsState,
    SettingsSubmenu, apply_setting_change,
};
use crate::shutdown::{NORMAL_QUIT_TIMEOUT, ShutdownBeginGuard, ShutdownController};
use crate::sign_in::{CurrentUserRunValue, this_exe_path};
use crate::sounds::SoundWorker;
use crate::tray::{TrayIcon, WM_TRAY_CALLBACK, format_local_time, show_popup_menu};
use crate::tray_model::{
    SHOW_EXISTING_MESSAGE_NAME, TRAY_WINDOW_CLASS, TrayAsk, TrayCommand, TrayMenuItem,
    TrayMenuTrigger, classify_tray_trigger, set_start_at_sign_in, start_at_sign_in_checked,
    tray_menu_as_it_opens, windows_hotkey_label,
};
use crate::ui::host::{HostState, WindowCommand};
use crate::ui::model::Msg as WindowMsg;
use crate::ui::window::{Outside, WindowHandle};
use crate::update_model::{INITIAL_DELAY, UpdateState, update_menu_items};
use crate::update_work::{UpdateSource, WindowsUpdateWork};
use crate::updater::Updater;
use crate::win_sounds::spawn_windows_sound_worker;
use crate::{BarState, RecordingBar, Theme};
use inflect_core::{
    DataPaths, EngineObserver, HotkeyArmState, PermissionKind, SettingValue, Settings,
};
use inflect_engine::{Engine, LogMode};
use inflect_models::{
    ModelDownloader, ModelStore, recommended_llm_model, recommended_speech_model,
};
use inflect_update::REPO_RELEASES_URL;
use std::collections::VecDeque;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EndMenu, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, IsWindow, KillTimer,
    MSG, MSGFLT_ALLOW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetTimer, SetWindowLongPtrW, TranslateMessage, WM_APP, WM_CLOSE, WM_DPICHANGED, WM_ENDSESSION,
    WM_NCCREATE, WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};
use windows_sys::core::w;

/// What Onset remembers of its first start, in its local data folder.
const MEMORY_FILE: &str = "first-run.json";

const COPY_FAILED: &str = "Could not copy the dictation";

/// Posted after a signal is recorded so a blocked `GetMessageW` returns. It carries no state:
/// the signal itself lives in `HostSignals`, so dispatching the wake late or twice changes nothing.
const WM_APP_WAKE: u32 = WM_APP + 21;

/// Returns whether the wake was queued. If it was not, the signal still waits in `HostSignals`
/// and the next message of any kind picks it up.
fn post_wake(hwnd: HWND) -> bool {
    // SAFETY: Posts to our own host window.
    unsafe { PostMessageW(hwnd, WM_APP_WAKE, 0, 0) != 0 }
}

struct TrayWndContext {
    taskbar_created_msg: u32,
    show_existing_msg: u32,
    menu_pending: AtomicBool,
    signals: Arc<HostSignals>,
    shutdown: Arc<ShutdownController>,
}

struct TrayHostWindow {
    hwnd: HWND,
    ctx: *mut TrayWndContext,
    mailbox: Arc<UiMailbox>,
}

impl TrayHostWindow {
    fn new(
        mailbox: Arc<UiMailbox>,
        signals: Arc<HostSignals>,
        shutdown: Arc<ShutdownController>,
    ) -> io::Result<Self> {
        let class_name = to_wide(TRAY_WINDOW_CLASS);
        let show_msg_name = to_wide(SHOW_EXISTING_MESSAGE_NAME);
        // SAFETY: Registers the hidden top-level host window class and custom broadcasts.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let show_existing_msg = unsafe { RegisterWindowMessageW(show_msg_name.as_ptr()) };
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let class = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        // SAFETY: `class` has valid function pointer and NUL-terminated class name.
        if unsafe { RegisterClassW(&class) } == 0
            && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS
        {
            return Err(io::Error::last_os_error());
        }

        let ctx = Box::into_raw(Box::new(TrayWndContext {
            taskbar_created_msg,
            show_existing_msg,
            menu_pending: AtomicBool::new(false),
            signals,
            shutdown: Arc::clone(&shutdown),
        }));

        // Hidden top-level window (NOT HWND_MESSAGE) so Windows delivers TaskbarCreated,
        // WM_QUERYENDSESSION, WM_ENDSESSION, WM_SETTINGCHANGE, and FindWindowW lookups.
        // SAFETY: `ctx` stays valid until `TrayHostWindow::drop` clears `GWLP_USERDATA` and
        // destroys the window.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                w!("Onset"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ctx.cast(),
            )
        };
        if hwnd.is_null() {
            let err = io::Error::last_os_error();
            // SAFETY: `CreateWindowExW` failed so `ctx` is unshared and must be reclaimed.
            unsafe {
                drop(Box::from_raw(ctx));
            }
            return Err(err);
        }

        // Allow Explorer's `TaskbarCreated` and a second launch's activation message through UIPI
        // if Onset is ever run elevated.
        if taskbar_created_msg != 0 {
            // SAFETY: `hwnd` is our own valid window; null `pChangeFilterStruct` is documented.
            unsafe {
                let _ = ChangeWindowMessageFilterEx(
                    hwnd,
                    taskbar_created_msg,
                    MSGFLT_ALLOW,
                    ptr::null_mut(),
                );
            }
        }
        if show_existing_msg != 0 {
            // SAFETY: `hwnd` is our own valid window; null `pChangeFilterStruct` is documented.
            unsafe {
                let _ = ChangeWindowMessageFilterEx(
                    hwnd,
                    show_existing_msg,
                    MSGFLT_ALLOW,
                    ptr::null_mut(),
                );
            }
        }

        mailbox.set_hwnd(hwnd);
        shutdown.set_tray_hwnd(hwnd);
        Ok(Self { hwnd, ctx, mailbox })
    }

    fn hwnd(&self) -> HWND {
        self.hwnd
    }

    fn clear_menu_pending(&self) {
        // SAFETY: `self.ctx` remains valid for the entire lifetime of `self`.
        unsafe {
            (*self.ctx).menu_pending.store(false, Ordering::Release);
        }
    }
}

impl Drop for TrayHostWindow {
    fn drop(&mut self) {
        // Clear the mailbox handle before destroying the window, also during unwinding, so no
        // new wake is aimed at it. A push that already read the handle can still post once.
        self.mailbox.clear_hwnd();
        // SAFETY: Clear user data before destroying the window so `tray_wnd_proc` cannot read
        // freed memory during destruction, then reclaim `Box<TrayWndContext>`.
        unsafe {
            if !self.hwnd.is_null() && IsWindow(self.hwnd) != 0 {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                DestroyWindow(self.hwnd);
            }
            if !self.ctx.is_null() {
                drop(Box::from_raw(self.ctx));
                self.ctx = ptr::null_mut();
            }
        }
    }
}

struct MenuPendingGuard<'a>(&'a TrayHostWindow);

impl Drop for MenuPendingGuard<'_> {
    fn drop(&mut self) {
        self.0.clear_menu_pending();
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = lparam as *const CREATESTRUCTW;
        if !cs.is_null() {
            // SAFETY: `lpCreateParams` is the `TrayWndContext` pointer passed to `CreateWindowExW`.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            }
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_QUERYENDSESSION {
        // Allow Windows logoff / restart / shutdown without blocking.
        return 1;
    }

    // SAFETY: Reads pointer installed in `WM_NCCREATE` and cleared before `TrayHostWindow::drop`.
    let ctx_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayWndContext };
    if ctx_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ctx_ptr` is non-null and valid while `GWLP_USERDATA` points to it.
    let ctx = unsafe { &*ctx_ptr };

    if ctx.taskbar_created_msg != 0 && msg == ctx.taskbar_created_msg {
        ctx.signals.mark_taskbar_created();
        let _ = post_wake(hwnd);
        return 0;
    }

    if ctx.show_existing_msg != 0 && msg == ctx.show_existing_msg {
        // A second launch reads this reply. Zero, which is also what a window without its
        // context answers, tells it that this instance is on its way out.
        if ctx.shutdown.is_started() {
            return 0;
        }
        ctx.signals.mark_show_existing();
        // Without a wake an idle loop may not act on the request, so do not promise it. The
        // second launch asks again.
        return if post_wake(hwnd) {
            SHOW_EXISTING_ACK
        } else {
            0
        };
    }

    match msg {
        WM_APP_OBSERVER => {
            ctx.signals.mark_observer_wake();
            0
        }
        WM_APP_WAKE => 0,
        WM_TIMER => {
            ctx.signals.mark_timer(wparam);
            0
        }
        WM_TRAY_CALLBACK => {
            if !ctx.shutdown.is_started()
                && let Some(trigger) = classify_tray_trigger(wparam, lparam)
                && !ctx.menu_pending.swap(true, Ordering::AcqRel)
            {
                ctx.signals.mark_open_menu(trigger);
                let _ = post_wake(hwnd);
            }
            0
        }
        WM_SETTINGCHANGE => {
            ctx.signals.mark_theme_changed();
            let _ = post_wake(hwnd);
            0
        }
        WM_DPICHANGED => {
            ctx.signals.mark_dpi_changed();
            let _ = post_wake(hwnd);
            0
        }
        WM_ENDSESSION => {
            if wparam != 0 {
                ctx.shutdown.begin_endsession_shutdown();
                unsafe {
                    EndMenu();
                    PostQuitMessage(0);
                }
            }
            0
        }
        WM_CLOSE => {
            // Shut down now, not when the loop gets to `WM_QUIT`: a second launch that asks
            // in between must be refused so it waits for the mutex and starts.
            ctx.shutdown.begin_shutdown();
            unsafe {
                // A tray menu that is open would otherwise stay up over a deleted icon.
                EndMenu();
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

struct OpenWindow {
    handle: WindowHandle,
    /// What it was told last.
    knows: HostState,
}

struct AppHost {
    // Field drop order matters: `_shutdown_guard` runs first on unwind so the bar hides,
    // `NIM_DELETE` runs, and the mailbox closes while `tray_window` is still valid.
    _shutdown_guard: ShutdownBeginGuard,
    bar: Option<RecordingBar>,
    tray: TrayIcon,
    tray_window: TrayHostWindow,
    engine: Option<Engine>,
    /// The engine's observer, kept to give it a new sounds setting.
    observer: Option<Arc<WindowObserver>>,
    /// The sound thread ends when this drops.
    _sound_worker: Option<SoundWorker>,
    /// Reads the menu's recent dictations. `None` without an engine.
    recent: Option<MenuReader<RecentList>>,
    microphones: Option<MenuReader<ListRead>>,
    speech_models: Option<MenuReader<ListRead>>,
    updater: Option<Updater>,
    /// Asks for the models and downloads them. `None` without an engine.
    models: Option<ModelThread>,
    /// The engine's settings when it was last asked, for the menu during a dictation.
    settings: Settings,
    start_at_sign_in: bool,
    window: Option<OpenWindow>,
    /// What the window asked for, until the events that came before it are handled.
    asked: VecDeque<WindowCommand>,
    logs_dir: Option<PathBuf>,
    presenter: AppPresenter,
    mailbox: Arc<UiMailbox>,
    signals: Arc<HostSignals>,
    shutdown: Arc<ShutdownController>,
    drain_buf: VecDeque<QueuedEvent>,
    origin: Instant,
    bar_theme: Theme,
    tray_theme: Theme,
    timer_error_logged: bool,
    bar_error_logged: bool,
    bar_failed: bool,
}

impl AppHost {
    fn dispatch_event(&mut self, event: AppEvent, at: Duration) {
        // A session end can arrive inside any shell call below. After it, the bar is hidden and
        // the icon is deleted, and nothing here may bring them back.
        if self.shutdown.is_started() {
            return;
        }
        let effects = self.presenter.handle(event, at);
        self.apply_effects(effects);
    }

    fn apply_effects(&mut self, effects: PresenterEffects) {
        let mut failed_timers = Vec::new();
        for action in effects.timers {
            match action {
                TimerAction::Set { id, delay, .. } => {
                    let ms = delay.as_millis().clamp(1, u128::from(u32::MAX)) as u32;
                    // SAFETY: Sets or replaces the timer on our own GUI-thread tray host window.
                    let ok = unsafe { SetTimer(self.tray_window.hwnd(), id.0, ms, None) };
                    if ok == 0 {
                        failed_timers.push(id);
                        if !self.timer_error_logged {
                            self.timer_error_logged = true;
                            let err = io::Error::last_os_error();
                            append_shell_log(
                                self.logs_dir.as_deref(),
                                "timer",
                                &format!("SetTimer failed for id {}: {err}", id.0),
                            );
                        }
                    }
                }
                TimerAction::Cancel(id) => {
                    // SAFETY: Kills the timer on our own GUI-thread tray host window.
                    unsafe {
                        KillTimer(self.tray_window.hwnd(), id.0);
                    }
                }
            }
        }

        match effects.bar {
            BarAction::Unchanged => {}
            BarAction::Show(state) => self.show_bar_state(state),
            BarAction::Hide => {
                if let Some(bar) = self.bar.as_mut() {
                    bar.hide();
                }
            }
        }

        if effects.tray_changed {
            self.tray
                .set_tooltip(&self.presenter.tray_snapshot().tooltip);
        }

        for id in failed_timers {
            let now = self.origin.elapsed();
            self.dispatch_event(AppEvent::TimerSetupFailed(id), now);
        }

        if effects.retry_hotkey_arm {
            self.retry_hotkey_arm();
        }

        if let Some(msg) = effects.models
            && let Some(models) = &self.models
        {
            models.send(msg);
        }
        if let Some(dialog) = effects.dialog {
            dialogs::show(dialog, Arc::clone(&self.mailbox), self.origin);
        }

        if effects.refresh_recent {
            if let Some(recent) = &self.recent {
                recent.ask();
            }
            if let Some(window) = &self.window {
                window.handle.send(WindowMsg::HistoryChanged);
            }
        }
    }

    fn show_bar_state(&mut self, state: BarState) {
        if self.shutdown.is_started() {
            return;
        }
        let Some(bar) = self.bar.as_mut() else {
            return;
        };
        match bar.show(state, self.bar_theme) {
            Ok(()) => self.note_bar_presented(),
            Err(err) => {
                bar.hide();
                self.record_bar_failure(&format!("RecordingBar::show failed: {err}"));
            }
        }
    }

    /// Clears the bar failure only once a frame has reached the screen. A frame that is merely
    /// queued behind the frame timer proves nothing yet.
    fn note_bar_presented(&mut self) {
        if self.bar_failed && self.bar.as_ref().is_some_and(RecordingBar::is_presented) {
            self.bar_failed = false;
            self.bar_error_logged = false;
            let now = self.origin.elapsed();
            self.dispatch_event(AppEvent::BarRecovered, now);
        }
    }

    fn record_bar_failure(&mut self, detail: &str) {
        self.bar_failed = true;
        if !self.bar_error_logged {
            self.bar_error_logged = true;
            append_shell_log(self.logs_dir.as_deref(), "bar", detail);
        }
        let now = self.origin.elapsed();
        self.dispatch_event(AppEvent::BarFailed(detail.to_owned()), now);
    }

    fn handle_bar_message(&mut self, msg: &MSG) {
        let outcome = match self.bar.as_mut() {
            Some(bar) => bar.handle_message(msg),
            None => return,
        };
        match outcome {
            Ok(true) => self.handle_stop_clicked(),
            Ok(false) => self.note_bar_presented(),
            Err(err) => {
                if let Some(bar) = self.bar.as_mut() {
                    bar.hide();
                }
                self.record_bar_failure(&format!("RecordingBar::handle_message failed: {err}"));
            }
        }
    }

    fn drain_observer_events(&mut self) {
        let mut events = std::mem::take(&mut self.drain_buf);
        self.mailbox.drain_into(&mut events);
        while let Some(queued) = events.pop_front() {
            if let AppEvent::Window(command) = queued.event {
                self.asked.push_back(command);
                continue;
            }
            let failed = matches!(queued.event, AppEvent::EngineError(_));
            self.dispatch_event(queued.event, queued.at);
            // The speech model may not have loaded. The menu then offers to get it again.
            if failed && let Some(models) = &self.models {
                models.look();
            }
        }
        self.drain_buf = events;
        while let Some(command) = self.asked.pop_front() {
            if self.shutdown.is_started() {
                return;
            }
            match command {
                WindowCommand::Refresh => self.refresh(),
                WindowCommand::Set(change) => self.change_setting(&change),
                WindowCommand::Run(command) => self.run_command(command),
            }
        }
    }

    fn process_pending_signals(&mut self, include_menu: bool) {
        let mut pending_menu: Option<TrayMenuTrigger> = None;
        while self.signals.has_pending(include_menu) || !self.mailbox.is_empty() {
            if self.shutdown.is_started() {
                return;
            }
            let drained = self
                .signals
                .take_all(include_menu && pending_menu.is_none());
            if drained.taskbar_created {
                self.tray.reinstall();
            }
            if drained.theme_changed {
                self.refresh_themes();
            } else if drained.dpi_changed {
                self.tray.refresh_icon(self.tray_theme);
            }
            if drained.observer_wake || !self.mailbox.is_empty() {
                self.drain_observer_events();
            }
            for timer_id in drained.fired_timers {
                self.handle_timer(timer_id);
            }
            if drained.show_existing {
                self.show_window();
            }
            if drained.open_menu {
                pending_menu = Some(drained.menu_trigger.unwrap_or_default());
            }
            if self.shutdown.is_started() {
                return;
            }
            if !include_menu {
                continue;
            }
            if let Some(trigger) = pending_menu.take() {
                self.handle_open_menu(trigger);
                if self.shutdown.is_started() {
                    return;
                }
            }
        }
    }

    fn handle_timer(&mut self, id: usize) {
        let now = self.origin.elapsed();
        self.dispatch_event(AppEvent::TimerFired(TimerId(id)), now);
    }

    fn handle_stop_clicked(&mut self) {
        let Some(engine) = &self.engine else {
            return;
        };
        if let Err(err) = engine.end_dictation() {
            let msg = user_error_message(&err);
            append_shell_log(
                self.logs_dir.as_deref(),
                "action",
                &format!("end_dictation failed: {msg}"),
            );
            let now = self.origin.elapsed();
            self.dispatch_event(AppEvent::ActionError(msg), now);
        }
    }

    /// Reads what may have changed since the menu or the window last showed it.
    fn refresh(&mut self) {
        // Setup, Windows' own Settings or the user may have changed it.
        self.start_at_sign_in =
            start_at_sign_in_checked(&CurrentUserRunValue::onset(), this_exe_path().as_deref());
        // The engine's own settings, not the file's. During a dictation it is not asked: the items
        // are disabled and keep their last marks.
        if !self.presenter.is_session_in_progress()
            && let Some(settings) = self.engine.as_ref().map(Engine::settings)
        {
            self.show_settings(settings);
            if let Some(models) = &self.models {
                // Another program may have added or removed one. The next menu shows it.
                models.look();
            }
        }
        // The person may have just changed Windows' microphone switch. Asked only while Onset says
        // that dictation cannot work, so it holds up none.
        if self.presenter.status_may_be_old()
            && let Some(status) = self.engine.as_ref().map(Engine::status)
        {
            let now = self.origin.elapsed();
            let mic_switch = inflect_platform::windows::microphone_switch();
            self.dispatch_event(AppEvent::StatusRead { status, mic_switch }, now);
        }
    }

    /// Opens the window, or brings it to the front. Not during a dictation: its words go to the
    /// window that is in front.
    fn show_window(&mut self) {
        if self.presenter.is_session_in_progress()
            || self.window.as_ref().is_some_and(|it| it.handle.front())
        {
            return;
        }
        self.refresh();
        let knows = self.host_state();
        let outside = Outside {
            engine: self.engine.clone(),
            mailbox: Arc::clone(&self.mailbox),
            origin: self.origin,
            dictating: self
                .observer
                .as_ref()
                .map_or_else(Arc::default, |observer| observer.dictating()),
            logs_dir: self.logs_dir.clone(),
        };
        match WindowHandle::open(outside, knows.clone()) {
            Ok(handle) => self.window = Some(OpenWindow { handle, knows }),
            Err(err) => append_shell_log(
                self.logs_dir.as_deref(),
                "window",
                &format!("Could not start its thread: {err}"),
            ),
        }
    }

    fn host_state(&self) -> HostState {
        let update = self
            .updater
            .as_ref()
            .map_or(UpdateState::Idle, Updater::state);
        self.presenter
            .host_state(&self.settings, self.start_at_sign_in, update)
    }

    /// Tells the window what changed since it was last told.
    fn update_window(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        if !window.handle.is_open() {
            self.window = None;
            return;
        }
        let now = self.host_state();
        if let Some(window) = &mut self.window
            && window.knows != now
        {
            window.handle.send(WindowMsg::Host(Box::new(now.clone())));
            window.knows = now;
        }
    }

    fn handle_open_menu(&mut self, trigger: TrayMenuTrigger) {
        let dictating = self.presenter.is_session_in_progress();
        if trigger.ask == TrayAsk::Window && !dictating {
            self.tray_window.clear_menu_pending();
            self.show_window();
            return;
        }
        self.refresh();
        let shown_modes = self.presenter.menu_settings().clone();
        // Read as the menu opens too, so a dictation saved a moment ago, or one another Onset
        // process added or deleted, shows as it is. The menu keeps its lists while it is open.
        let (recent, lists) = self.read_lists(dictating);
        let mut settings_menu = SettingsSubmenu::new(&SettingsState {
            settings: &self.settings,
            editable: self.presenter.settings_editable(),
            start_at_sign_in: self.start_at_sign_in,
            lists: &lists,
        });
        if self.models.is_some() {
            settings_menu.add_rewriting_model(self.presenter.models(), !dictating);
        }
        let mut middle = vec![settings_menu.item.clone()];
        // Setup has read whether Onset starts at sign-in, and writes that back.
        if self.presenter.is_installing()
            && let [TrayMenuItem::Submenu { enabled, .. }] = middle.as_mut_slice()
        {
            *enabled = false;
        }
        if let Some(updater) = &self.updater {
            middle.push(TrayMenuItem::Separator);
            middle.extend(update_menu_items(&updater.state(), dictating));
        }
        let chosen = {
            let _pending_guard = MenuPendingGuard(&self.tray_window);
            let recent_items = recent.as_ref().map_or_else(Vec::new, |list| {
                recent_menu_items(list.as_ref(), dictating, &format_local_time)
            });
            let items =
                tray_menu_as_it_opens(&self.presenter.tray_snapshot().menu, recent_items, middle);
            show_popup_menu(self.tray_window.hwnd(), &items, trigger)
        };
        if chosen == Some(TrayCommand::Quit) {
            // Before the catch-up below: nothing queued during the menu may still run, and a
            // second launch must be refused from this moment on.
            self.shutdown.begin_shutdown();
            // SAFETY: Ends the message loop of this thread.
            unsafe {
                PostQuitMessage(0);
            }
            return;
        }
        // Catch up on any observer events, timers, or shell broadcasts dispatched during the
        // modal menu loop before acting on the command (including cancellation).
        self.process_pending_signals(false);
        if self.shutdown.is_started() {
            return;
        }
        let Some(command) = chosen else {
            return;
        };
        match command {
            TrayCommand::SelectMode(slot) => {
                if let Some(mode_id) = shown_modes.mode_id_at(slot) {
                    self.change_setting(&SettingChange::mode(mode_id.clone()));
                }
            }
            TrayCommand::ChangeSetting(slot) => {
                if let Some(change) = settings_menu.change_at(slot) {
                    self.change_setting(change);
                }
            }
            TrayCommand::CopyDictation(slot) => {
                self.copy_dictation(recent.flatten().as_ref(), slot);
            }
            command => self.run_command(command),
        }
    }

    /// Does what the menu or the window asked for, when it needs nothing that only the menu knows.
    fn run_command(&mut self, command: TrayCommand) {
        match command {
            TrayCommand::StopDictation => self.handle_stop_clicked(),
            TrayCommand::Pause => self.pause(),
            TrayCommand::Resume => self.resume(),
            TrayCommand::OpenWindow => self.show_window(),
            TrayCommand::CheckForUpdates => {
                if let Some(updater) = &self.updater {
                    updater.check_now();
                }
            }
            TrayCommand::RestartToUpdate => self.restart_to_update(),
            TrayCommand::OpenReleases => {
                self.open_releases();
                self.process_pending_signals(false);
            }
            TrayCommand::OpenLogFolder => {
                self.open_log_folder();
                // `ShellExecuteW` may pump messages; act on any signals recorded during it.
                self.process_pending_signals(false);
            }
            TrayCommand::DownloadModel(role) => {
                let now = self.origin.elapsed();
                self.dispatch_event(AppEvent::ModelChosen(role), now);
            }
            TrayCommand::CancelDownload(role) => {
                if let Some(models) = &self.models {
                    models.send(Msg::Cancel(role));
                }
            }
            TrayCommand::OpenMicrophoneSettings => {
                self.open_microphone_settings();
                self.process_pending_signals(false);
            }
            // The menu knows what these stand for, and has done them.
            TrayCommand::SelectMode(_)
            | TrayCommand::ChangeSetting(_)
            | TrayCommand::CopyDictation(_)
            | TrayCommand::Quit => {}
        }
    }

    /// The recent dictations, when there is a reader of them, and the lists the settings choose
    /// from. All are asked for at once and share one short wait. During a dictation nothing is
    /// waited for, and neither the audio devices nor the models folder is read.
    fn read_lists(&self, dictating: bool) -> (Option<Option<RecentList>>, MenuLists) {
        let recent = self.recent.as_ref().map(|reader| (reader, reader.ask()));
        let ask = |reader: &Option<MenuReader<ListRead>>| {
            reader.as_ref().filter(|_| !dictating).map(MenuReader::ask)
        };
        let (microphones, speech_models) = (ask(&self.microphones), ask(&self.speech_models));
        let deadline = Instant::now() + menu_read_wait(dictating);
        let list = |reader: &Option<MenuReader<ListRead>>, ask| {
            let reader = reader.as_ref()?;
            match ask {
                Some(ask) => reader.wait_for(ask, deadline),
                None => reader.last(),
            }
        };
        (
            recent.map(|(reader, ask)| reader.wait_for(ask, deadline)),
            MenuLists {
                microphones: list(&self.microphones, microphones),
                speech_models: list(&self.speech_models, speech_models),
            },
        )
    }

    /// Puts what the menu and the confirmation after a dictation take from `settings` in place.
    fn show_settings(&mut self, settings: Settings) {
        let now = self.origin.elapsed();
        self.dispatch_event(
            AppEvent::MenuSettingsRead {
                menu: MenuSettings::from_settings(&settings),
                paste_at_cursor: settings.paste.paste_at_cursor,
                hotkey_label: windows_hotkey_label(&settings.hotkey),
            },
            now,
        );
        if let Some(updater) = &self.updater {
            updater.settings_changed(settings.updates);
        }
        self.settings = settings;
    }

    /// Asked after the catch-up above: a dictation that started while the menu was open wins.
    fn restart_to_update(&mut self) {
        if self.presenter.is_session_in_progress() {
            return;
        }
        if self
            .updater
            .as_ref()
            .is_some_and(Updater::restart_to_update)
        {
            let now = self.origin.elapsed();
            self.dispatch_event(AppEvent::UpdateInstalling, now);
        }
    }

    fn open_releases(&mut self) {
        if self.presenter.is_session_in_progress() {
            return;
        }
        if let Err(err) = open_page(REPO_RELEASES_URL) {
            let msg = err.to_string();
            append_shell_log(self.logs_dir.as_deref(), "action", &msg);
            let now = self.origin.elapsed();
            self.dispatch_event(AppEvent::ActionError(msg), now);
        }
    }

    fn open_microphone_settings(&mut self) {
        let Some(engine) = &self.engine else {
            return;
        };
        if let Err(err) = engine.open_permission_settings(PermissionKind::Microphone) {
            append_shell_log(self.logs_dir.as_deref(), "action", &err.to_string());
            let now = self.origin.elapsed();
            self.dispatch_event(
                AppEvent::ActionError("Could not open Windows Settings".to_owned()),
                now,
            );
        }
    }

    /// Changes one setting of the running engine, which saves it. Asked after the catch-up above:
    /// when a dictation started while the menu was open, nothing changes. What a dictation uses,
    /// such as the microphone or the model, changes from the next one on.
    fn change_setting(&mut self, change: &SettingChange) {
        if let (LAUNCH_AT_LOGIN_ID, SettingValue::Bool(on)) = (change.id, &change.value) {
            self.change_start_at_sign_in(*on);
            return;
        }
        let Some(engine) = &self.engine else {
            return;
        };
        match apply_setting_change(engine, change, self.presenter.is_session_in_progress()) {
            Ok(Some(settings)) => {
                if let Some(observer) = &self.observer {
                    observer.set_sounds_enabled(settings.sounds);
                }
                self.show_settings(settings);
                if matches!(change.value, SettingValue::Shortcut(_)) {
                    let now = self.origin.elapsed();
                    self.dispatch_event(AppEvent::ShortcutChanged, now);
                }
            }
            Ok(None) => {}
            Err(err) => {
                let msg = user_error_message(&err);
                append_shell_log(
                    self.logs_dir.as_deref(),
                    "action",
                    &format!("settings update failed: {msg}"),
                );
                let now = self.origin.elapsed();
                self.dispatch_event(AppEvent::ActionError(msg), now);
            }
        }
    }

    /// Copies the words the menu showed at `slot`, at once. Read after the catch-up above, so a
    /// dictation that started while the menu was open keeps the clipboard to itself.
    fn copy_dictation(&mut self, shown: Option<&RecentList>, slot: usize) {
        let Some(text) = text_to_copy(shown, slot, self.presenter.is_session_in_progress()) else {
            return;
        };
        if let Err(err) = copy_to_clipboard(text, false) {
            append_shell_log(
                self.logs_dir.as_deref(),
                "recent",
                &format!("{COPY_FAILED}: {err}"),
            );
            let now = self.origin.elapsed();
            self.dispatch_event(AppEvent::ActionError(COPY_FAILED.to_owned()), now);
        }
    }

    fn retry_hotkey_arm(&mut self) {
        if self.shutdown.is_started() {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let now = self.origin.elapsed();
        match engine.start() {
            Ok(()) => {
                engine.log_hotkey_arm_state(HotkeyArmState::Armed, None);
                self.dispatch_event(AppEvent::HotkeyArmSucceeded, now);
            }
            Err(err) => {
                let msg = user_error_message(&err);
                engine.log_hotkey_arm_state(HotkeyArmState::Failed, Some(msg.clone()));
                self.dispatch_event(AppEvent::HotkeyArmRetryFailed(msg), now);
            }
        }
    }

    fn resume(&mut self) {
        // The menu can stay open across a retry that already armed the shortcut.
        if self.presenter.is_listening() {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let now = self.origin.elapsed();
        match engine.start() {
            Ok(()) => {
                engine.log_hotkey_arm_state(HotkeyArmState::Armed, None);
                let status = engine.status();
                let paste_at_cursor = engine.settings().paste.paste_at_cursor;
                self.dispatch_event(
                    AppEvent::Resumed {
                        status,
                        paste_at_cursor,
                    },
                    now,
                );
            }
            Err(err) => {
                let msg = user_error_message(&err);
                engine.log_hotkey_arm_state(HotkeyArmState::Failed, Some(msg.clone()));
                self.dispatch_event(AppEvent::HotkeyArmFailed(msg), now);
            }
        }
    }

    fn pause(&mut self) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let now = self.origin.elapsed();
        match engine.stop() {
            Ok(()) => {
                engine.log_hotkey_arm_state(HotkeyArmState::Paused, None);
                self.dispatch_event(AppEvent::Paused, now);
            }
            Err(err) => {
                let msg = user_error_message(&err);
                append_shell_log(
                    self.logs_dir.as_deref(),
                    "action",
                    &format!("engine.stop failed: {msg}"),
                );
                self.dispatch_event(AppEvent::ActionError(msg), now);
            }
        }
    }

    fn change_start_at_sign_in(&mut self, enable: bool) {
        let exe = this_exe_path();
        if let Err(err) =
            set_start_at_sign_in(&CurrentUserRunValue::onset(), enable, exe.as_deref())
        {
            append_shell_log(
                self.logs_dir.as_deref(),
                "action",
                &format!("start at sign-in: {err}"),
            );
            let now = self.origin.elapsed();
            self.dispatch_event(AppEvent::ActionError(err.message().to_owned()), now);
        }
        self.start_at_sign_in =
            start_at_sign_in_checked(&CurrentUserRunValue::onset(), exe.as_deref());
    }

    fn open_log_folder(&mut self) {
        let Some(dir) = &self.logs_dir else {
            return;
        };
        if let Err(err) = open_folder_in_explorer(dir) {
            let msg = err.to_string();
            append_shell_log(
                self.logs_dir.as_deref(),
                "action",
                &format!("open_log_folder failed: {msg}"),
            );
            let now = self.origin.elapsed();
            self.dispatch_event(AppEvent::ActionError(msg), now);
        }
    }

    fn refresh_themes(&mut self) {
        let (bar_theme, tray_theme) = read_windows_themes();
        let bar_changed = bar_theme != self.bar_theme;
        self.bar_theme = bar_theme;
        self.tray_theme = tray_theme;
        self.tray.refresh_icon(tray_theme);
        if bar_changed && let Some(state) = self.presenter.visible_bar().cloned() {
            self.show_bar_state(state);
        }
    }

    fn cancel_all_timers(&self) {
        let hwnd = self.tray_window.hwnd();
        for id in self.presenter.active_timer_ids() {
            // SAFETY: Best-effort cleanup of every armed presenter timer on exit.
            unsafe {
                KillTimer(hwnd, id.0);
            }
        }
    }
}

/// Where updates and models come from, and what the processor can do. `examples/` give others.
pub struct Sources {
    pub updates: UpdateSource,
    pub downloader: ModelDownloader,
    pub processor: Processor,
}

impl Sources {
    pub fn shipped() -> Self {
        Self {
            updates: UpdateSource::shipped(),
            downloader: ModelDownloader::new(),
            processor: Processor::detect(),
        }
    }
}

/// Entry point for `Onset.exe`.
pub fn run() -> ExitCode {
    run_with(Sources::shipped())
}

pub fn run_with(sources: Sources) -> ExitCode {
    // 1. Process-wide hardening before anything can load DLLs, create windows, or start a helper.
    suppress_error_dialogs();
    disable_power_throttling();
    enable_per_monitor_dpi_v2();

    let paths_result = DataPaths::resolve();
    let logs_dir = paths_result.as_ref().ok().map(DataPaths::logs_dir);
    install_panic_hook(logs_dir.clone());

    // 2. Single-instance guard: surface an active instance, wait if an old one is exiting,
    //    or log and exit with failure if the mutex cannot be created.
    let _instance = match acquire_or_notify_existing(logs_dir.as_deref()) {
        InstanceAcquire::Primary(guard) => guard,
        InstanceAcquire::NotifiedExisting => return ExitCode::SUCCESS,
        InstanceAcquire::Failed => return ExitCode::FAILURE,
    };

    let mailbox = Arc::new(UiMailbox::new());
    let shutdown = Arc::new(ShutdownController::new(
        Arc::clone(&mailbox),
        logs_dir.clone(),
    ));

    // Catch unwinding panics in the main loop so shutdown still runs and the process exits cleanly.
    // Panics inside an `extern "system"` window procedure still abort per Rust FFI rules.
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run_inner(
            paths_result,
            logs_dir.clone(),
            Arc::clone(&mailbox),
            Arc::clone(&shutdown),
            sources,
        )
    }));
    shutdown.begin_shutdown();
    // The only wait for the shutdown worker. `RELAUNCH_WAIT_TIMEOUT` is derived from this budget.
    if !shutdown.is_endsession() && !shutdown.wait_pumping(NORMAL_QUIT_TIMEOUT) {
        append_shell_log(
            logs_dir.as_deref(),
            "shutdown",
            "Exiting before the engine finished shutting down",
        );
    }

    match outcome {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(err)) => {
            append_shell_log(
                logs_dir.as_deref(),
                "startup",
                &format!("run_inner failed: {err}"),
            );
            ExitCode::FAILURE
        }
        Err(_) => ExitCode::FAILURE,
    }
}

/// Starts a thread that reads one of the menu's lists. Without it the menu says it has none, and
/// dictation is not touched.
fn start_reader<L: Clone + Send + 'static>(
    thread_name: &str,
    source: impl MenuSource<List = L>,
    logs_dir: Option<&Path>,
) -> Option<MenuReader<L>> {
    match MenuReader::spawn(thread_name, source) {
        Ok(reader) => Some(reader),
        Err(err) => {
            append_shell_log(
                logs_dir,
                "menu",
                &format!("Could not start {thread_name}: {err}"),
            );
            None
        }
    }
}

fn start_models(
    engine: &Engine,
    store: ModelStore,
    mailbox: &Arc<UiMailbox>,
    origin: Instant,
) -> inflect_core::Result<ModelThread> {
    let (speech, rewrite) = (recommended_speech_model()?, recommended_llm_model()?);
    let memory_path = engine.paths().local_root().join(MEMORY_FILE);
    let setup = Setup::new(
        speech.id.0.clone(),
        load_memory(&memory_path),
        speech.size_bytes,
        rewrite.size_bytes,
    );
    let work = WindowsModelWork {
        engine: engine.clone(),
        store,
        speech,
        rewrite,
        memory_path,
        mailbox: Arc::clone(mailbox),
        origin,
    };
    Ok(ModelThread::spawn(work, setup)?)
}

enum StartupOutcome {
    EngineStarted {
        engine: Engine,
        observer: Arc<WindowObserver>,
        sound_worker: Option<SoundWorker>,
        settings: Box<Settings>,
        hotkey_label: String,
        arm_result: Result<(), String>,
    },
    Failed(String),
    ProcessorTooOld,
}

fn run_inner(
    paths_result: inflect_core::Result<DataPaths>,
    logs_dir: Option<PathBuf>,
    mailbox: Arc<UiMailbox>,
    shutdown: Arc<ShutdownController>,
    sources: Sources,
) -> io::Result<()> {
    let Sources {
        updates,
        downloader,
        processor,
    } = sources;
    let origin = Instant::now();
    let signals = Arc::new(HostSignals::default());

    // 3. Create host window first so observer posts and tray callbacks have a valid HWND.
    let tray_window = TrayHostWindow::new(
        Arc::clone(&mailbox),
        Arc::clone(&signals),
        Arc::clone(&shutdown),
    )?;

    // A close accepted while the window was being created has already completed the shutdown,
    // with no engine. Starting one now would leave it running behind a finished shutdown.
    if shutdown.is_started() {
        return Ok(());
    }

    // 4. Start the engine, attach the observer, and arm the shortcut before building UI.
    let startup = match paths_result {
        // The engine starts the speech helper, which would crash.
        _ if !processor.can_run_onset() => StartupOutcome::ProcessorTooOld,
        Ok(paths) => match Engine::new_with_log_mode(paths, LogMode::File) {
            Ok(engine) => {
                shutdown.set_engine(engine.clone());
                let settings = engine.settings();
                let hotkey_label = windows_hotkey_label(&settings.hotkey);

                let sound_worker = match spawn_windows_sound_worker(logs_dir.clone()) {
                    Ok(worker) => Some(worker),
                    Err(err) => {
                        append_shell_log(
                            logs_dir.as_deref(),
                            "sound",
                            &format!("Could not start sound thread: {err}"),
                        );
                        None
                    }
                };
                let sounds = sound_worker.as_ref().map(SoundWorker::handle);
                let observer = Arc::new(WindowObserver::new(
                    Arc::clone(&mailbox),
                    move || origin.elapsed(),
                    settings.sounds,
                    move |cue| {
                        if let Some(sounds) = &sounds {
                            sounds.play(cue);
                        }
                    },
                ));
                let engine_observer: Arc<dyn EngineObserver> = observer.clone();
                engine.set_observer(Some(engine_observer));

                // `engine.start()` emits the initial status to the observer; no extra
                // `engine.status()` model scan is needed before arming.
                let arm_result = match engine.start() {
                    Ok(()) => {
                        engine.log_hotkey_arm_state(HotkeyArmState::Armed, None);
                        Ok(())
                    }
                    Err(err) => {
                        let msg = user_error_message(&err);
                        engine.log_hotkey_arm_state(HotkeyArmState::Failed, Some(msg.clone()));
                        Err(msg)
                    }
                };
                StartupOutcome::EngineStarted {
                    engine,
                    observer,
                    sound_worker,
                    settings: Box::new(settings),
                    hotkey_label,
                    arm_result,
                }
            }
            Err(err) => StartupOutcome::Failed(user_error_message(&err)),
        },
        Err(err) => StartupOutcome::Failed(user_error_message(&err)),
    };

    // 5. Create the tray icon and recording bar after the shortcut is armed.
    let (bar_theme, tray_theme) = read_windows_themes();
    let presenter = AppPresenter::new(logs_dir.is_some());
    let (tray, tray_icon_err) = TrayIcon::new(
        tray_window.hwnd(),
        tray_theme,
        &presenter.tray_snapshot().tooltip,
        Arc::clone(&shutdown),
    );
    if let Some(err) = tray_icon_err {
        append_shell_log(
            logs_dir.as_deref(),
            "tray",
            &format!("Tray icon rasterization failed: {err}"),
        );
    }

    let (bar, bar_init_err) = match RecordingBar::new() {
        Ok(bar) => {
            shutdown.set_bar_hwnds(bar.hwnds());
            (Some(bar), None)
        }
        Err(err) => (None, Some(format!("RecordingBar::new failed: {err}"))),
    };

    let mut host = AppHost {
        _shutdown_guard: ShutdownBeginGuard(Arc::clone(&shutdown)),
        bar,
        tray,
        tray_window,
        engine: None,
        observer: None,
        _sound_worker: None,
        recent: None,
        microphones: None,
        speech_models: None,
        updater: None,
        models: None,
        settings: Settings::default(),
        start_at_sign_in: false,
        window: None,
        asked: VecDeque::new(),
        logs_dir,
        presenter,
        mailbox: Arc::clone(&mailbox),
        signals: Arc::clone(&signals),
        shutdown: Arc::clone(&shutdown),
        drain_buf: VecDeque::new(),
        origin,
        bar_theme,
        tray_theme,
        timer_error_logged: false,
        bar_error_logged: false,
        bar_failed: false,
    };

    match startup {
        StartupOutcome::EngineStarted {
            engine,
            observer,
            sound_worker,
            settings,
            hotkey_label,
            arm_result,
        } => {
            let logs_dir = host.logs_dir.as_deref();
            let source = EngineRecentSource {
                engine: engine.clone(),
            };
            host.recent = start_reader("inflect-recent", source, logs_dir);
            if let Some(recent) = &host.recent {
                // So the first menu need not wait for its first read.
                recent.ask();
            }
            host.microphones = start_reader("inflect-mics", Microphones, logs_dir);
            let models = SpeechModels::new(engine.paths().clone());
            host.speech_models = start_reader("inflect-models", models, logs_dir);
            let build = updates.build;
            let work = WindowsUpdateWork {
                source: updates,
                engine: engine.clone(),
                dictating: observer.dictating(),
                mailbox: Arc::clone(&host.mailbox),
                shutdown: Arc::clone(&host.shutdown),
                origin,
            };
            host.updater = match Updater::spawn(work, build, settings.updates, INITIAL_DELAY) {
                Ok(updater) => Some(updater),
                Err(err) => {
                    append_shell_log(
                        logs_dir,
                        "update",
                        &format!("Could not start the update thread: {err}"),
                    );
                    None
                }
            };
            let store = ModelStore::with_downloader(engine.paths().clone(), downloader);
            host.models = match start_models(&engine, store, &host.mailbox, origin) {
                Ok(models) => Some(models),
                Err(err) => {
                    append_shell_log(
                        logs_dir,
                        "models",
                        &format!("Could not look after the models: {err}"),
                    );
                    None
                }
            };
            host.observer = Some(observer);
            host._sound_worker = sound_worker;
            host.engine = Some(engine);
            host.dispatch_event(
                AppEvent::EngineReady {
                    paste_at_cursor: settings.paste.paste_at_cursor,
                    hotkey_label,
                },
                origin.elapsed(),
            );
            host.show_settings(*settings);
            match arm_result {
                Ok(()) => host.dispatch_event(AppEvent::HotkeyArmSucceeded, origin.elapsed()),
                Err(msg) => host.dispatch_event(AppEvent::HotkeyArmFailed(msg), origin.elapsed()),
            }
        }
        StartupOutcome::ProcessorTooOld => {
            append_shell_log(
                host.logs_dir.as_deref(),
                "startup",
                &format!("{PROCESSOR_TOO_OLD}: {processor:?}"),
            );
            host.dispatch_event(AppEvent::ProcessorTooOld, origin.elapsed());
        }
        StartupOutcome::Failed(msg) => {
            append_shell_log(
                host.logs_dir.as_deref(),
                "startup",
                &format!("Engine startup failed: {msg}"),
            );
            host.dispatch_event(AppEvent::StartupError(msg), origin.elapsed());
        }
    }

    if let Some(detail) = bar_init_err {
        host.record_bar_failure(&detail);
    }

    // 6. Warm the system font into memory once at the end of startup so the first key press
    //    does not pay a cold disk read on the GUI thread.
    if host.bar.is_some()
        && let Err(err) = crate::text::system_font()
    {
        host.record_bar_failure(&format!("System font load failed: {err}"));
    }

    // Standard Win32 GUI message loop; zero timer wakeups when idle.
    let mut msg = MSG::default();
    loop {
        host.process_pending_signals(true);
        if shutdown.is_started() {
            break;
        }
        host.update_window();
        // SAFETY: Standard Win32 thread message retrieval.
        let ret = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        // A session end or a close can be handled inside `GetMessageW`. The message it then
        // returns must not redraw the bar or reach the engine.
        if ret <= 0 || shutdown.is_started() {
            break;
        }
        host.handle_bar_message(&msg);
        // SAFETY: Standard Win32 message dispatch. `tray_wnd_proc` records deferred signals
        // without touching `AppHost`.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        host.process_pending_signals(true);
    }

    host.cancel_all_timers();
    if let Some(bar) = host.bar.as_mut() {
        bar.hide();
    }
    shutdown.begin_shutdown();
    // Release `AppHost`'s engine clone so dropping `host` never blocks on `EngineInner::drop`.
    host.engine = None;
    // Destroy host and bar windows before `run` waits on the shutdown worker. A quick relaunch
    // then finds the mutex held with no host window and retries, for `RELAUNCH_WAIT_TIMEOUT`.
    drop(host);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PM_REMOVE, PeekMessageW, SendMessageW, WM_CONTEXTMENU,
    };

    /// Dispatches the next queued `message` for `hwnd`, if there is one. Other messages stay.
    fn dispatch_queued(hwnd: HWND, message: u32) -> bool {
        let mut msg = MSG::default();
        // SAFETY: Standard non-blocking retrieval and dispatch on the thread that owns the window.
        unsafe {
            if PeekMessageW(&mut msg, hwnd, message, message, PM_REMOVE) == 0 {
                return false;
            }
            // `PeekMessageW` hands out `WM_QUIT` whatever the filter says.
            assert_eq!((msg.hwnd, msg.message), (hwnd, message));
            DispatchMessageW(&msg);
        }
        true
    }

    /// Dispatches everything queued on this thread. Tests may share a thread, so each one
    /// starts and ends with an empty queue.
    fn drain_thread_queue() {
        let mut msg = MSG::default();
        // SAFETY: Standard non-blocking retrieval and dispatch; `WM_QUIT` is only removed.
        unsafe {
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
    }

    struct Host {
        window: TrayHostWindow,
        signals: Arc<HostSignals>,
    }

    impl Host {
        fn new() -> Self {
            drain_thread_queue();
            let mailbox = Arc::new(UiMailbox::new());
            let signals = Arc::new(HostSignals::default());
            let shutdown = Arc::new(ShutdownController::new(Arc::clone(&mailbox), None));
            let window = TrayHostWindow::new(mailbox, Arc::clone(&signals), shutdown)
                .expect("host window is created");
            Self { window, signals }
        }

        fn send(&self, message: u32) -> LRESULT {
            // SAFETY: Sends to our own window on its own thread.
            unsafe { SendMessageW(self.window.hwnd(), message, 0, 0) }
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            drain_thread_queue();
        }
    }

    // Failure mode: the wake posted for a tray click is still queued when the menu opens. The
    // menu's own message loop dispatches it, and it asks for the menu again, so every click
    // opens the menu twice.
    #[test]
    fn one_tray_click_asks_for_one_menu() {
        let host = Host::new();
        let hwnd = host.window.hwnd();
        let click_at_10_10: WPARAM = (10 << 16) | 10;
        let context_menu_on_icon_1: LPARAM = (1 << 16) | WM_CONTEXTMENU as LPARAM;
        // SAFETY: Posts the tray callback to our own window, as Explorer does.
        let posted = unsafe {
            PostMessageW(
                hwnd,
                WM_TRAY_CALLBACK,
                click_at_10_10,
                context_menu_on_icon_1,
            )
        };
        assert_ne!(posted, 0, "the tray callback is posted");

        assert!(dispatch_queued(hwnd, WM_TRAY_CALLBACK));
        assert!(
            host.signals.take_all(true).open_menu,
            "the click asks for the menu"
        );
        // The menu closes. The wake the click left behind is dispatched only now.
        host.window.clear_menu_pending();
        assert!(dispatch_queued(hwnd, WM_APP_WAKE), "the click left a wake");
        drain_thread_queue();

        assert!(
            !host.signals.has_pending(true),
            "nothing asks for a second menu"
        );
    }

    // Failure mode: a signal is recorded from a sent message but nothing is posted, so a loop
    // blocked in `GetMessageW` sleeps on it until some unrelated message arrives.
    #[test]
    fn a_signal_recorded_from_a_sent_message_queues_a_wake() {
        let host = Host::new();

        host.send(WM_SETTINGCHANGE);

        assert!(host.signals.take_all(false).theme_changed);
        assert!(
            dispatch_queued(host.window.hwnd(), WM_APP_WAKE),
            "a wake for this window is queued"
        );
        assert!(
            !host.signals.has_pending(true),
            "the wake itself records nothing"
        );
    }

    // Failure mode: an instance that has accepted a close still tells a second launch "I am
    // running". The second launch exits, the first one finishes quitting, and nothing is left.
    #[test]
    fn an_instance_that_was_told_to_close_does_not_answer_a_second_launch() {
        let host = Host::new();
        let name = to_wide(SHOW_EXISTING_MESSAGE_NAME);
        // SAFETY: Valid NUL-terminated UTF-16 message name.
        let show_yourself = unsafe { RegisterWindowMessageW(name.as_ptr()) };
        assert_ne!(show_yourself, 0);

        assert_eq!(host.send(show_yourself), SHOW_EXISTING_ACK);
        assert!(host.signals.take_all(false).show_existing);

        host.send(WM_CLOSE);

        assert_eq!(
            host.send(show_yourself),
            0,
            "a closing instance stays silent"
        );
        assert!(!host.signals.take_all(false).show_existing);
    }
}
