//! The window itself, on a thread of its own with its own message loop. It opens when it is asked
//! for and the thread ends when it is closed. Onset stays in the tray.
//!
//! Many Win32 calls send messages back to the window before they return. So a message becomes an
//! `Event`, and one that arrives while another is handled waits for it.

use super::access::{FirstTree, Requests, target, tree};
use super::canvas::{Color, Rect};
use super::direct2d::Direct2d;
use super::frame::view;
use super::history::app_of;
use super::host::{HostState, WindowCommand};
use super::model::{Effect, Model, Msg, PAGE_SCROLL, SEARCH_FIELD};
use super::motion::Motion;
use super::node::{Act, Content, Field, Layout, MenuLine, Paper, lay_out};
use super::paint::paint;
use super::place::{Area, Place, on_screen};
use super::system::{Look, WindowsClock, allow_dark_menus, choose, dress, wheel_lines, work_area};
use super::text_field::{FieldLook, TextField, WM_FIELD_KEY, colorref, is_held};
use super::work::{Job, Worker};
use crate::observer::{QueuedEvent, UiMailbox};
use crate::presenter::AppEvent;
use crate::process::{append_shell_log, open_page, to_wide};
use crate::recent_source::copy_to_clipboard;
use accesskit::{Action, ActionRequest};
use accesskit_windows::Adapter;
use inflect_core::copy::WAIT_FOR_DICTATION;
use inflect_core::tokens::{colors, layout};
use inflect_engine::Engine;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;
use windows::Win32::Foundation::{HWND as ComHwnd, LPARAM as ComLparam, WPARAM as ComWparam};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, HDC, InvalidateRect,
    PAINTSTRUCT, ScreenToClient, SetBkColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{SetScrollInfo, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SHIFT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

/// The class of the window. `scripts/wine` finds it by this name.
pub const WINDOW_CLASS: &str = "Onset.Window";

/// Where the window was, in Onset's local data folder.
const PLACE_FILE: &str = "window.json";

/// Something waits in the inbox.
const WM_MAIL: u32 = WM_APP + 40;

/// The window has a fault and closes, once nothing is in the middle of anything.
const WM_BROKEN: u32 = WM_APP + 42;

/// The number of the icon in the resources of Onset.exe, which `build.rs` puts there.
const EXE_ICON: usize = 1;

const FRAME_TIMER: usize = 1;
/// The timers of `Effect::After` count up from here.
const FIRST_AFTER_TIMER: usize = 2;
const FRAME_MS: u32 = 16;

const WINDOW_FAILED: &str = "Could not open the window";
const WINDOW_BROKE: &str = "The window had a problem and closed. Dictation still works.";
const COPY_FAILED: &str = "Could not copy the dictation";
const PAGE_FAILED: &str = "Could not open the web page";

const STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_VSCROLL;

/// What the window needs from the rest of Onset.
pub struct Outside {
    pub engine: Option<Engine>,
    pub mailbox: Arc<UiMailbox>,
    pub origin: Instant,
    /// Whether a dictation goes on. The clipboard is its own meanwhile.
    pub dictating: Arc<AtomicBool>,
    pub logs_dir: Option<PathBuf>,
}

impl Outside {
    fn tell(&self, event: AppEvent) {
        self.mailbox.push(QueuedEvent {
            event,
            at: self.origin.elapsed(),
        });
    }

    fn log(&self, line: &str) {
        append_shell_log(self.logs_dir.as_deref(), "window", line);
    }

    fn place_file(&self) -> Option<PathBuf> {
        Some(self.engine.as_ref()?.paths().local_root().join(PLACE_FILE))
    }
}

enum Mail {
    Msg(Msg),
    Front,
    Close,
    Access(ActionRequest),
    #[cfg(test)]
    Fault,
}

#[derive(Default)]
struct Waiting {
    mails: VecDeque<Mail>,
    hwnd: usize,
    closed: bool,
}

#[derive(Default)]
struct Inbox(Mutex<Waiting>);

impl Inbox {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns whether the window will still read it.
    fn send(&self, mail: Mail) -> bool {
        let mut waiting = self.lock();
        if waiting.closed {
            return false;
        }
        waiting.mails.push_back(mail);
        if waiting.hwnd != 0 {
            // SAFETY: The handle is of a window that is open: it is taken out of `waiting`
            // before the window is destroyed.
            unsafe { PostMessageW(waiting.hwnd as HWND, WM_MAIL, 0, 0) };
        }
        true
    }

    fn close(&self) {
        *self.lock() = Waiting {
            closed: true,
            ..Waiting::default()
        };
    }
}

/// The open window, as the thread of the tray sees it.
pub struct WindowHandle(Arc<Inbox>);

impl WindowHandle {
    /// Opens the window in front of the others.
    pub fn open(outside: Outside, host: HostState) -> std::io::Result<Self> {
        let inbox = Arc::new(Inbox::default());
        let mine = Arc::clone(&inbox);
        thread::Builder::new()
            .name("inflect-window".to_owned())
            .spawn(move || {
                // The tray and the dictations go on without the window.
                let ran = catch_unwind(AssertUnwindSafe(|| run(&mine, &outside, host)));
                mine.close();
                let why = match ran {
                    Ok(Ok(End::Closed)) => return,
                    Ok(Ok(End::Broken)) | Err(_) => WINDOW_BROKE,
                    Ok(Err(err)) => {
                        outside.log(&format!("{WINDOW_FAILED}: {err}"));
                        WINDOW_FAILED
                    }
                };
                outside.tell(AppEvent::ActionError(why.to_owned()));
            })?;
        Ok(Self(inbox))
    }

    /// Whether the window is still open to read `msg`.
    pub fn send(&self, msg: Msg) -> bool {
        self.0.send(Mail::Msg(msg))
    }

    pub fn is_open(&self) -> bool {
        !self.0.lock().closed
    }

    /// Brings the window in front of the others, unless it was closed.
    pub fn front(&self) -> bool {
        self.0.send(Mail::Front)
    }
}

impl Drop for WindowHandle {
    fn drop(&mut self) {
        self.0.send(Mail::Close);
    }
}

/// How the window went.
enum End {
    Closed,
    Broken,
}

fn run(inbox: &Arc<Inbox>, outside: &Outside, host: HostState) -> windows::core::Result<End> {
    // SAFETY: This thread's own apartment, left again below, after everything made in it is gone.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let ran = run_in_apartment(inbox, outside, host);
    // SAFETY: Pairs with the call above.
    unsafe { CoUninitialize() };
    ran
}

fn run_in_apartment(
    inbox: &Arc<Inbox>,
    outside: &Outside,
    host: HostState,
) -> windows::core::Result<End> {
    allow_dark_menus();
    let place_file = outside.place_file();
    let last = place_file.as_deref().and_then(Place::load);
    let work = work_area(last.map(|last| (last.x, last.y)));
    let shared = Shared::default();
    let hwnd = create(&shared, work)?;
    let ran = catch_unwind(AssertUnwindSafe(|| {
        stay_open(&shared, hwnd, inbox, outside, host, place_file, last, work)
    }));
    // It uses `shared`, so it cannot outlive it.
    if !shared.gone.get() {
        shared.close(hwnd);
    }
    match ran {
        Ok(ran) => ran?,
        Err(_) => return Ok(End::Broken),
    }
    Ok(if shared.broken.get() {
        End::Broken
    } else {
        End::Closed
    })
}

#[allow(clippy::too_many_arguments)]
fn stay_open(
    shared: &Shared,
    hwnd: HWND,
    inbox: &Arc<Inbox>,
    outside: &Outside,
    host: HostState,
    place_file: Option<PathBuf>,
    last: Option<Place>,
    work: Area,
) -> windows::core::Result<()> {
    // SAFETY: Our own window.
    let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
    let place = on_screen(last, work, scale);
    // SAFETY: Our own window. It is not shown yet.
    unsafe {
        SetWindowPos(
            hwnd,
            null_mut(),
            place.x,
            place.y,
            place.w,
            place.h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }

    let answers = Arc::clone(inbox);
    let worker = Worker::spawn(outside.engine.clone(), move |msg| {
        answers.send(Mail::Msg(msg));
    })?;
    let requests = Arc::clone(inbox);
    let adapter = Adapter::new(
        ComHwnd(hwnd),
        false,
        Requests(move |request| {
            requests.send(Mail::Access(request));
        }),
    );
    let page = Page::new(hwnd, outside, place_file, worker, Model::new(host), scale)?;
    shared.adapter.replace(Some(adapter));
    shared.page.replace(Some(page));
    shared.on(hwnd, Event::Open);

    // The first frame takes the longest. Made now, the window does not open empty.
    if let Some(page) = shared.page.borrow_mut().as_mut() {
        page.paint();
    }

    inbox.lock().hwnd = hwnd as usize;
    // SAFETY: Our own window. What was mailed before its handle was known is read after this.
    unsafe {
        PostMessageW(hwnd, WM_MAIL, 0, 0);
        let show = if last.is_some_and(|last| last.maximized) {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOWNORMAL
        };
        ShowWindow(hwnd, show);
        SetForegroundWindow(hwnd);
    }
    shared.inbox.replace(Some(Arc::clone(inbox)));

    let mut msg = MSG::default();
    // SAFETY: The message loop of this thread.
    unsafe {
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            // The window takes keys, not characters. The character of the key that opens a menu
            // would go to that menu and close it.
            if msg.hwnd != hwnd || msg.message != WM_KEYDOWN {
                TranslateMessage(&msg);
            }
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn create(shared: &Shared, work: Area) -> windows::core::Result<HWND> {
    let class_name = to_wide(WINDOW_CLASS);
    // SAFETY: Registers the class once for this process and creates one window of it. `shared`
    // lives until the message loop has ended, which is after the window is gone.
    unsafe {
        let instance = GetModuleHandleW(null());
        // The first icon of Onset.exe. An example that opens the window has none.
        let icon = |metric| {
            let side = GetSystemMetrics(metric);
            LoadImageW(
                instance,
                EXE_ICON as *const u16,
                IMAGE_ICON,
                side,
                side,
                LR_SHARED,
            )
        };
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: icon(SM_CXICON),
            hIconSm: icon(SM_CXSMICON),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(windows::core::Error::from_thread());
        }
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            w!("Onset"),
            STYLE,
            work.x,
            work.y,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            std::ptr::from_ref(shared).cast(),
        );
        if hwnd.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        Ok(hwnd)
    }
}

enum Event {
    Open,
    Mail(Mail),
    Size,
    /// Moving or sizing by hand is over.
    Placed,
    Scale(f32),
    Look,
    Active,
    WindowFocus,
    FieldFocus(HWND),
    FieldBlur(HWND),
    Typed(HWND),
    Key(u16),
    FieldKey(u16),
    Move(f32, f32),
    Down(f32, f32),
    Up(f32, f32),
    Leave,
    Wheel(f32, f32, f32),
    Scroll(SCROLLBAR_COMMAND),
    /// A right click, or the menu key.
    Context(Option<(f32, f32)>),
    Timer(usize),
    Send(Msg),
    Close,
}

/// What has to wait until the page is free again, because it sends messages of its own.
#[derive(Default)]
struct After {
    menu: Option<(Rect, Vec<MenuLine>)>,
    close: bool,
}

#[derive(Default)]
struct Shared {
    page: RefCell<Option<Page>>,
    adapter: RefCell<Option<Adapter>>,
    inbox: RefCell<Option<Arc<Inbox>>>,
    events: RefCell<VecDeque<Event>>,
    /// The paper and the two inks of a text field.
    field: Cell<Option<(isize, u32, u32)>>,
    /// A fault left the page half done. Nothing is asked of it any more.
    broken: Cell<bool>,
    /// Windows has taken the window down.
    gone: Cell<bool>,
}

impl Shared {
    fn on(&self, hwnd: HWND, event: Event) {
        self.events.borrow_mut().push_back(event);
        loop {
            let after = {
                // Taken means that the page is handling another event, and gets to this one next.
                let Ok(mut page) = self.page.try_borrow_mut() else {
                    return;
                };
                let Some(page) = page.as_mut() else {
                    return;
                };
                let Some(event) = self.events.borrow_mut().pop_front() else {
                    break;
                };
                let after = page.on(event);
                let look = &page.field_look;
                self.field
                    .set(Some((look.brush as isize, look.paper, look.ink)));
                after
            };
            if after.close {
                self.close(hwnd);
                return;
            }
            if let Some((part, lines)) = after.menu {
                let scale = self.page.borrow().as_ref().map_or(1.0, |page| page.scale);
                let chosen = choose(hwnd, pixels(part, scale), &lines);
                if let Some(msg) = chosen.and_then(|at| lines.into_iter().nth(at)?.msg) {
                    self.events.borrow_mut().push_back(Event::Send(msg));
                }
            }
        }
        self.read_out();
    }

    /// Tells a screen reader what changed.
    fn read_out(&self) {
        let events = {
            let (Ok(mut page), Ok(mut adapter)) =
                (self.page.try_borrow_mut(), self.adapter.try_borrow_mut())
            else {
                return;
            };
            let (Some(page), Some(adapter)) = (page.as_mut(), adapter.as_mut()) else {
                return;
            };
            if !std::mem::take(&mut page.unread) {
                return;
            }
            adapter.update_if_active(|| page.tree())
        };
        // This can ask the window something, so both are free again.
        if let Some(events) = events {
            events.raise();
        }
    }

    fn focused(&self, focused: bool) {
        let events = match self.adapter.try_borrow_mut() {
            Ok(mut adapter) => adapter
                .as_mut()
                .and_then(|adapter| adapter.update_window_focus_state(focused)),
            Err(_) => None,
        };
        if let Some(events) = events {
            events.raise();
        }
    }

    fn close(&self, hwnd: HWND) {
        let inbox = self.inbox.try_borrow_mut();
        if let Some(inbox) = inbox.ok().and_then(|mut it| it.take()) {
            inbox.close();
        }
        // The text fields go before the window they are in.
        let page = self.page.try_borrow_mut().ok().and_then(|mut it| it.take());
        drop(page);
        let adapter = self.adapter.try_borrow_mut();
        let adapter = adapter.ok().and_then(|mut it| it.take());
        drop(adapter);
        // SAFETY: Our own window.
        unsafe { DestroyWindow(hwnd) };
    }

    fn end(&self) {
        self.gone.set(true);
        // SAFETY: Ends the message loop of this thread.
        unsafe { PostQuitMessage(0) };
    }

    fn paint(&self, hwnd: HWND) {
        let mut place = PAINTSTRUCT::default();
        // SAFETY: Between the two calls Direct2D draws on the same window.
        unsafe {
            BeginPaint(hwnd, &mut place);
            if let Ok(mut page) = self.page.try_borrow_mut()
                && let Some(page) = page.as_mut()
            {
                page.paint();
                page.shown = true;
            }
            EndPaint(hwnd, &place);
        }
    }

    /// The colour of the page, until the page itself is there.
    fn erase(&self, hwnd: HWND, dc: HDC) {
        let dark = match self.page.try_borrow() {
            Ok(page) => page
                .as_ref()
                .filter(|page| !page.shown)
                .map(|page| page.look.dark),
            Err(_) => None,
        };
        if let Some(dark) = dark {
            let mut inside = RECT::default();
            // SAFETY: Fills our own window and gives the brush back.
            unsafe {
                let brush = CreateSolidBrush(colorref(Color::of(colors::CANVAS, dark, 1.0)));
                GetClientRect(hwnd, &mut inside);
                FillRect(dc, &inside, brush);
                DeleteObject(brush);
            }
        }
    }

    /// The answer to a screen reader that asks for the window.
    fn object(&self, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let answer = {
            let mut adapter = self.adapter.try_borrow_mut().ok()?;
            let first = match self.page.try_borrow() {
                Ok(page) => page.as_ref().map(Page::tree),
                Err(_) => None,
            };
            adapter.as_mut()?.handle_wm_getobject(
                ComWparam(w),
                ComLparam(l),
                &mut FirstTree(first),
            )?
        };
        let result: windows::Win32::Foundation::LRESULT = answer.into();
        Some(result.0)
    }
}

fn pixels(rect: Rect, scale: f32) -> Area {
    let px = |v: f32| (v * scale).round() as i32;
    Area {
        x: px(rect.x),
        y: px(rect.y),
        w: px(rect.right()) - px(rect.x),
        h: px(rect.bottom()) - px(rect.y),
    }
}

/// Two signed numbers that Windows packs into one.
fn both(l: LPARAM) -> (i32, i32) {
    (i32::from(l as i16), i32::from((l >> 16) as i16))
}

/// A panic that leaves a window procedure ends the process, and the dictation with it. Here it ends
/// the window alone.
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: `Shared` is given when the window is created and outlives it.
    let shared = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Shared).as_ref() };
    if let Some(shared) = shared.filter(|shared| shared.broken.get()) {
        match msg {
            WM_BROKEN => shared.close(hwnd),
            WM_DESTROY => shared.end(),
            // SAFETY: Windows' own answer.
            _ => return unsafe { DefWindowProcW(hwnd, msg, w, l) },
        }
        return 0;
    }
    match catch_unwind(AssertUnwindSafe(|| answer(hwnd, msg, w, l, shared))) {
        Ok(result) => result,
        Err(_) => {
            if let Some(shared) = shared {
                shared.broken.set(true);
            }
            // SAFETY: Our own window. The page may still be in the middle of something further up.
            unsafe { PostMessageW(hwnd, WM_BROKEN, 0, 0) };
            0
        }
    }
}

fn answer(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, shared: Option<&Shared>) -> LRESULT {
    // SAFETY, for the whole function: every call is about this window or about a message that
    // Windows gave.
    let otherwise = || unsafe { DefWindowProcW(hwnd, msg, w, l) };
    if msg == WM_NCCREATE {
        unsafe {
            let made = l as *const CREATESTRUCTW;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*made).lpCreateParams as isize);
        }
        return otherwise();
    }
    let Some(shared) = shared else {
        return otherwise();
    };
    let scale = || unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    let point = |(x, y): (i32, i32)| (x as f32 / scale(), y as f32 / scale());
    let on_page = |at: (i32, i32)| {
        let mut at = POINT { x: at.0, y: at.1 };
        unsafe { ScreenToClient(hwnd, &mut at) };
        point((at.x, at.y))
    };
    let event = match msg {
        WM_PAINT => {
            shared.paint(hwnd);
            return 0;
        }
        WM_ERASEBKGND => {
            shared.erase(hwnd, w as HDC);
            return 1;
        }
        WM_GETOBJECT => return shared.object(w, l).unwrap_or_else(otherwise),
        WM_GETMINMAXINFO => {
            let side = |size: f32| (size * scale()) as i32;
            unsafe {
                (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: side(layout::WINDOW_MIN_WIDTH),
                    y: side(layout::WINDOW_MIN_HEIGHT),
                };
            }
            return 0;
        }
        WM_CTLCOLOREDIT => {
            let Some((brush, paper, ink)) = shared.field.get() else {
                return otherwise();
            };
            unsafe {
                SetBkColor(w as _, paper);
                SetTextColor(w as _, ink);
            }
            return brush;
        }
        WM_DESTROY => {
            shared.end();
            return 0;
        }
        WM_MAIL => loop {
            let mail = {
                let inbox = shared.inbox.borrow();
                let Some(inbox) = inbox.as_ref() else {
                    return 0;
                };
                inbox.lock().mails.pop_front()
            };
            match mail {
                Some(mail) => shared.on(hwnd, Event::Mail(mail)),
                None => return 0,
            }
        },
        WM_SETFOCUS | WM_KILLFOCUS => {
            shared.focused(msg == WM_SETFOCUS);
            if msg == WM_KILLFOCUS {
                return 0;
            }
            Event::WindowFocus
        }
        WM_ACTIVATE => {
            if w as u16 != WA_INACTIVE as u16 {
                shared.on(hwnd, Event::Active);
            }
            return otherwise();
        }
        WM_SIZE if w as u32 != SIZE_MINIMIZED => Event::Size,
        WM_EXITSIZEMOVE => Event::Placed,
        WM_DPICHANGED => {
            unsafe {
                let to = &*(l as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    to.left,
                    to.top,
                    to.right - to.left,
                    to.bottom - to.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            Event::Scale(w as u16 as f32 / 96.0)
        }
        WM_SETTINGCHANGE => Event::Look,
        WM_COMMAND if l != 0 => match (w >> 16) as u32 {
            EN_SETFOCUS => Event::FieldFocus(l as HWND),
            EN_KILLFOCUS => Event::FieldBlur(l as HWND),
            EN_CHANGE => Event::Typed(l as HWND),
            _ => return 0,
        },
        // A key that is still down must not press what it has just brought up, such as the button
        // that deletes.
        WM_KEYDOWN if matches!(w as u16, VK_RETURN | VK_SPACE) && is_held(l) => return 0,
        WM_KEYDOWN => Event::Key(w as u16),
        WM_FIELD_KEY => Event::FieldKey(w as u16),
        WM_MOUSEMOVE => {
            let (x, y) = point(both(l));
            Event::Move(x, y)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(both(l));
            Event::Down(x, y)
        }
        WM_LBUTTONUP => {
            let (x, y) = point(both(l));
            Event::Up(x, y)
        }
        WM_MOUSELEAVE => Event::Leave,
        WM_MOUSEWHEEL => {
            let (x, y) = on_page(both(l));
            Event::Wheel(x, y, f32::from((w >> 16) as i16) / WHEEL_DELTA as f32)
        }
        WM_VSCROLL => Event::Scroll(i32::from(w as u16)),
        WM_CONTEXTMENU => {
            let at = both(l);
            Event::Context((at != (-1, -1)).then(|| on_page(at)))
        }
        WM_TIMER => Event::Timer(w),
        WM_CLOSE => Event::Close,
        _ => return otherwise(),
    };
    shared.on(hwnd, event);
    0
}

/// Everything that is on the window, and what the pointer and the keyboard are at.
struct Page {
    hwnd: HWND,
    mailbox: Arc<UiMailbox>,
    origin: Instant,
    dictating: Arc<AtomicBool>,
    logs_dir: Option<PathBuf>,
    place_file: Option<PathBuf>,
    place: Option<Place>,
    worker: Worker,
    model: Model,
    layout: Layout,
    offsets: HashMap<String, f32>,
    draw: Direct2d,
    motion: Motion,
    look: Look,
    // The fields use the font of the look, so they go first.
    fields: Vec<TextField>,
    field_look: FieldLook,
    size: (u32, u32),
    scale: f32,
    /// The part the keyboard is at.
    focus: Option<String>,
    /// What had the focus before a sheet opened.
    before_sheet: Option<String>,
    pointer: Option<(f32, f32)>,
    /// The part under the pointer, and the row it is in.
    hovered: Vec<String>,
    pressed: Option<String>,
    wanted_icons: HashSet<String>,
    after: HashMap<usize, Msg>,
    next_timer: usize,
    /// A screen reader does not know the latest page.
    unread: bool,
    /// It was drawn while the window could be seen.
    shown: bool,
    draw_failed: bool,
}

impl Page {
    fn new(
        hwnd: HWND,
        outside: &Outside,
        place_file: Option<PathBuf>,
        worker: Worker,
        model: Model,
        scale: f32,
    ) -> windows::core::Result<Self> {
        let look = Look::now();
        dress(hwnd, look.dark);
        let size = client_size(hwnd);
        let mut motion = Motion::default();
        motion.reduced = look.still;
        let draw = Direct2d::new(ComHwnd(hwnd), size, scale, look.text)?;
        let field_look = FieldLook::new(draw.text_font(), look.dark, scale * look.text);
        Ok(Self {
            hwnd,
            mailbox: Arc::clone(&outside.mailbox),
            origin: outside.origin,
            dictating: Arc::clone(&outside.dictating),
            logs_dir: outside.logs_dir.clone(),
            place_file,
            place: None,
            worker,
            model,
            layout: Layout::default(),
            offsets: HashMap::new(),
            draw,
            motion,
            look,
            fields: Vec::new(),
            field_look,
            size,
            scale,
            focus: None,
            before_sheet: None,
            pointer: None,
            hovered: Vec::new(),
            pressed: None,
            wanted_icons: HashSet::new(),
            after: HashMap::new(),
            next_timer: FIRST_AFTER_TIMER,
            unread: true,
            shown: false,
            draw_failed: false,
        })
    }

    fn on(&mut self, event: Event) -> After {
        let mut after = After::default();
        match event {
            Event::Open => {
                let load = self.model.load();
                self.carry_out(load);
                self.worker.ask(Job::Words);
                self.lay_out();
            }
            Event::Mail(Mail::Msg(msg)) | Event::Send(msg) => self.send(msg),
            Event::Mail(Mail::Front) => {
                // SAFETY: Our own window, which the person has just asked for.
                unsafe {
                    if IsIconic(self.hwnd) != 0 {
                        ShowWindow(self.hwnd, SW_RESTORE);
                    }
                    SetForegroundWindow(self.hwnd);
                }
            }
            Event::Mail(Mail::Access(request)) => self.access(&request, &mut after),
            #[cfg(test)]
            Event::Mail(Mail::Fault) => panic!("a fault made by a test"),
            Event::Mail(Mail::Close) | Event::Close => {
                self.save_place();
                after.close = true;
            }
            Event::Size => {
                self.size = client_size(self.hwnd);
                self.draw.resize(self.size, self.scale, self.look.text);
                self.lay_out();
                self.note_place();
            }
            Event::Placed => {
                self.note_place();
                self.save_place();
            }
            Event::Scale(scale) => {
                self.scale = scale;
                self.size = client_size(self.hwnd);
                self.dress();
                // Windows sized the window for the new scale before it told that scale.
                self.note_place();
            }
            Event::Look => {
                let look = Look::now();
                if look != self.look {
                    self.look = look;
                    self.motion.reduced = look.still;
                    self.dress();
                }
            }
            Event::Active => {
                self.tell(WindowCommand::Refresh);
                // An audio driver that is asked for its devices could hold up a dictation.
                if !self.dictating.load(Ordering::Acquire) {
                    self.worker.ask(Job::Lists);
                    self.worker.ask(Job::Words);
                    self.worker.ask(Job::Apps);
                }
            }
            // Windows gives the keyboard back to the window, not to the field it was in.
            Event::WindowFocus => {
                if let Some(field) = self.focus.as_deref().and_then(|id| self.field(id)) {
                    // SAFETY: Our own control.
                    unsafe { SetFocus(field.hwnd()) };
                }
            }
            Event::FieldFocus(field) => {
                if let Some(id) = self.field_id(field) {
                    self.motion.ring = Some(id.clone());
                    self.focus = Some(id);
                    self.changed();
                }
            }
            Event::FieldBlur(field) => {
                if self.motion.ring == self.field_id(field) {
                    self.motion.ring = None;
                    self.changed();
                }
            }
            Event::Typed(field) => self.typed(field),
            Event::Key(key) => self.key(key, &mut after),
            Event::FieldKey(key) => self.field_key(key, &mut after),
            Event::Move(x, y) => {
                if self.pointer.is_none() {
                    self.watch_leave();
                }
                self.pointer = Some((x, y));
                self.look_under_pointer();
            }
            Event::Leave => {
                self.pointer = None;
                self.look_under_pointer();
            }
            Event::Down(x, y) => self.down(x, y),
            Event::Up(x, y) => self.up(x, y, &mut after),
            Event::Wheel(x, y, notches) => {
                if let Some(area) = self.layout.scroll_at(x, y) {
                    let (id, page) = (area.id.clone(), area.rect.h);
                    let step = wheel_lines().map_or(page, |lines| lines * layout::NAV_ROW);
                    self.scroll_by(&id, -notches * step);
                }
            }
            Event::Scroll(command) => self.scroll_bar(command),
            Event::Context(at) => self.context(at, &mut after),
            Event::Timer(FRAME_TIMER) => {
                if !self.motion.advance(self.origin.elapsed()) {
                    // SAFETY: Our own timer.
                    unsafe { KillTimer(self.hwnd, FRAME_TIMER) };
                }
                self.redraw();
            }
            Event::Timer(id) => {
                // SAFETY: Our own timer.
                unsafe { KillTimer(self.hwnd, id) };
                if let Some(msg) = self.after.remove(&id) {
                    self.send(msg);
                }
            }
        }
        after
    }

    fn tell(&self, command: WindowCommand) {
        self.mailbox.push(QueuedEvent {
            event: AppEvent::Window(command),
            at: self.origin.elapsed(),
        });
    }

    fn send(&mut self, msg: Msg) {
        let has_history = matches!(msg, Msg::History { .. });
        let effects = self.model.update(msg);
        if has_history {
            self.ask_for_icons();
        }
        let mut focus = None;
        for effect in effects {
            match effect {
                Effect::Focus(id) => focus = Some(id),
                effect => self.carry_out(effect),
            }
        }
        self.lay_out();
        if let Some(id) = focus {
            self.focus_on(Some(id.to_owned()), true);
        } else if is_sheet_open(&self.layout) {
            self.focus_in_sheet();
        }
    }

    /// The keyboard and a screen reader start in a sheet that has opened. The first part of a
    /// question is its Cancel.
    fn focus_in_sheet(&mut self) {
        let focus = self.focus.as_deref();
        if self
            .layout
            .reachable()
            .any(|item| item.enabled && !item.id.is_empty() && Some(item.id.as_str()) == focus)
        {
            return;
        }
        let first = self.layout.next_focus(None, false);
        let first = first.map(|item| item.id.clone());
        let shows = self.motion.ring.is_some();
        self.focus_on(first, shows);
    }

    fn carry_out(&mut self, effect: Effect) {
        match effect {
            Effect::LoadHistory { search, limit } => {
                self.worker.ask(Job::History { search, limit });
            }
            Effect::Copy { id, words, secret } => {
                if self.dictating.load(Ordering::Acquire) {
                    return;
                }
                let done = match copy_to_clipboard(&words, secret) {
                    Ok(()) => Msg::Copied(id),
                    Err(err) => {
                        self.log(&format!("{COPY_FAILED}: {err}"));
                        Msg::Failed(COPY_FAILED.to_owned())
                    }
                };
                self.send(done);
            }
            Effect::Delete(id) => self.worker.ask(Job::Delete(id)),
            Effect::Learn { id, edited } => self.worker.ask(Job::Learn { id, edited }),
            Effect::LoadWords => self.worker.ask(Job::Words),
            Effect::LoadLists => self.worker.ask(Job::Lists),
            Effect::LoadApps => self.worker.ask(Job::Apps),
            Effect::Edit(edit) => {
                // A save on the engine's thread would hold up the words that are being said.
                if self.dictating.load(Ordering::Acquire) {
                    self.send(Msg::Edited(Err(WAIT_FOR_DICTATION.to_owned())));
                } else {
                    self.worker.ask(Job::Edit(edit));
                }
            }
            Effect::Try {
                mode,
                words,
                number,
            } => self.worker.ask(Job::Try {
                mode,
                words,
                number,
            }),
            Effect::Test { id, number } => self.worker.ask(Job::Test { id, number }),
            Effect::Ask(command) => self.tell(command),
            Effect::Browse(page) => {
                if let Err(err) = open_page(page) {
                    self.log(&err.to_string());
                    self.send(Msg::Failed(PAGE_FAILED.to_owned()));
                }
            }
            Effect::After(wait, msg) => {
                let id = self.next_timer;
                self.next_timer += 1;
                self.after.insert(id, msg);
                // SAFETY: Our own window.
                unsafe { SetTimer(self.hwnd, id, wait.as_millis() as u32, None) };
            }
            Effect::ToTop(id) => {
                self.offsets.remove(id);
            }
            Effect::Focus(id) => self.focus_on(Some(id.to_owned()), true),
        }
    }

    fn log(&self, line: &str) {
        append_shell_log(self.logs_dir.as_deref(), "window", line);
    }

    fn ask_for_icons(&mut self) {
        let side = (layout::APP_ICON * self.scale).round() as u32;
        for app in self.model.entries.iter().filter_map(app_of) {
            if self.wanted_icons.insert(app.to_owned()) {
                self.worker.ask(Job::AppIcon {
                    app: app.to_owned(),
                    side,
                });
            }
        }
    }

    // Laying out and drawing

    /// Makes the page anew from the model, and brings everything that Windows draws in line.
    fn lay_out(&mut self) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let page = lay_out(
            view(&self.model, &WindowsClock),
            w / self.scale,
            h / self.scale,
            &self.offsets,
            &mut self.draw,
        );
        self.draw.end_layout();
        let was_over = is_sheet_open(&self.layout);
        let is_over = is_sheet_open(&page);
        self.slide_switches(&page);
        self.layout = page;
        self.offsets = self
            .layout
            .scrolls
            .iter()
            .map(|area| (area.id.clone(), area.offset))
            .collect();
        self.put_fields();
        if was_over != is_over {
            if is_over {
                self.before_sheet = self.focus.take();
            } else {
                let before = self.before_sheet.take();
                let ring = before.clone().filter(|_| self.motion.ring.is_some());
                self.focus_on(before, false);
                self.motion.ring = ring;
            }
        }
        self.set_scroll_bar();
        self.look_under_pointer();
        self.changed();
    }

    /// The page is not what was drawn and read out last.
    fn changed(&mut self) {
        self.unread = true;
        self.redraw();
    }

    fn redraw(&self) {
        // SAFETY: Our own window.
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    fn paint(&mut self) {
        let Self {
            draw,
            layout,
            look,
            motion,
            ..
        } = self;
        match draw.frame(|on| paint(layout, look.dark, motion, on)) {
            Ok(true) => self.draw_failed = false,
            // The connection to the screen was lost. The next frame makes a new one.
            Ok(false) => self.redraw(),
            Err(err) => {
                if !std::mem::replace(&mut self.draw_failed, true) {
                    self.log(&format!("Could not draw the window: {err}"));
                }
            }
        }
    }

    /// After the theme, the text size or the density changed.
    fn dress(&mut self) {
        dress(self.hwnd, self.look.dark);
        self.draw.resize(self.size, self.scale, self.look.text);
        let look = FieldLook::new(
            self.draw.text_font(),
            self.look.dark,
            self.scale * self.look.text,
        );
        for field in &self.fields {
            field.set_look(&look);
        }
        self.field_look = look;
        self.lay_out();
    }

    fn animate(&mut self) {
        self.redraw();
        // SAFETY: Our own window. A timer that runs starts again.
        unsafe { SetTimer(self.hwnd, FRAME_TIMER, FRAME_MS, None) };
    }

    fn slide_switches(&mut self, next: &Layout) {
        let mut slides = false;
        self.motion.advance(self.origin.elapsed());
        for item in &next.items {
            let Paper::Switch { on } = item.paper else {
                continue;
            };
            let was = self.layout.item(&item.id).map(|before| before.paper);
            if was == Some(Paper::Switch { on: !on }) {
                self.motion.switch(&item.id, on);
                slides = true;
            }
        }
        if slides {
            self.animate();
        }
    }

    // Text fields

    fn field(&self, id: &str) -> Option<&TextField> {
        self.fields.iter().find(|field| field.id == id)
    }

    fn field_id(&self, hwnd: HWND) -> Option<String> {
        let field = self.fields.iter().find(|field| field.hwnd() == hwnd)?;
        Some(field.id.to_owned())
    }

    /// Makes, moves and removes Windows' text fields as the page has them.
    fn put_fields(&mut self) {
        let on_page: Vec<(Field, Rect, Rect)> = self
            .layout
            .reachable()
            .filter_map(|item| match &item.content {
                Content::Field(field) => Some((field.clone(), item.rect, item.clip)),
                _ => None,
            })
            .collect();
        self.fields
            .retain(|field| on_page.iter().any(|(it, ..)| it.id == field.id));
        for (shown, rect, clip) in on_page {
            if self.field(shown.id).is_none() {
                match TextField::new(self.hwnd, &shown, &self.field_look) {
                    Ok(field) => self.fields.push(field),
                    Err(err) => {
                        self.log(&format!("Could not make a text field: {err}"));
                        continue;
                    }
                }
            }
            if let Some(field) = self.field(shown.id) {
                field.set_text(&shown.value);
                field.put(pixels(rect, self.scale), pixels(clip, self.scale));
            }
        }
    }

    fn typed(&mut self, hwnd: HWND) {
        let Some(field) = self.fields.iter().find(|field| field.hwnd() == hwnd) else {
            return;
        };
        let (id, text) = (field.id, field.text());
        // The change may be the one that `set_text` made.
        let is_shown = self.layout.items.iter().any(|item| {
            matches!(&item.content, Content::Field(field) if field.id == id && field.value == text)
        });
        if !is_shown {
            self.send(Msg::Typed(id, text));
        }
    }

    // Keyboard

    /// Moves the keyboard to a part. The ring shows when it was moved there by a key.
    fn focus_on(&mut self, id: Option<String>, by_key: bool) {
        let id = id.filter(|id| {
            self.layout
                .reachable()
                .any(|item| item.id == *id && item.enabled)
        });
        self.motion.ring = id.clone().filter(|_| by_key);
        self.focus.clone_from(&id);
        let field = id.as_deref().and_then(|id| self.field(id));
        if let Some(field) = field.filter(|_| by_key) {
            field.select_all();
        }
        let to = field.map_or(self.hwnd, TextField::hwnd);
        // SAFETY: Our own window or a control in it. The field answers with `EN_SETFOCUS`.
        unsafe {
            if GetForegroundWindow() == self.hwnd {
                SetFocus(to);
            }
        }
        if let Some(rect) = id
            .and_then(|id| self.layout.item(&id))
            .map(|item| item.rect)
            && by_key
        {
            self.reveal(rect);
        }
        self.changed();
    }

    fn key(&mut self, key: u16, after: &mut After) {
        // SAFETY: Reads the state of a key at the time of this message.
        let is_down = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
        let page = self.layout.scrolls.last().map(|area| area.rect.h);
        let mut scroll = |by: f32| {
            if let Some(id) = self.layout.scrolls.last().map(|area| area.id.clone()) {
                self.scroll_by(&id, by);
            }
        };
        match key {
            VK_TAB => {
                let next = self
                    .layout
                    .next_focus(self.focus.as_deref(), is_down(VK_SHIFT))
                    .map(|item| item.id.clone());
                self.focus_on(next, true);
            }
            VK_RETURN | VK_SPACE => {
                let at = self
                    .layout
                    .reachable()
                    .find(|item| {
                        self.focus.as_deref() == Some(&item.id)
                            && item.act.is_some()
                            && item.enabled
                    })
                    .map(|item| item.id.clone());
                match at {
                    Some(id) => self.act(&id, after),
                    None if key == VK_RETURN => self.press_main(after),
                    None => {}
                }
            }
            VK_ESCAPE => self.escape(),
            VK_UP => scroll(-layout::NAV_ROW),
            VK_DOWN => scroll(layout::NAV_ROW),
            VK_PRIOR => scroll(-page.unwrap_or_default()),
            VK_NEXT => scroll(page.unwrap_or_default()),
            VK_HOME => scroll(f32::MIN),
            VK_END => scroll(f32::MAX),
            _ if key == u16::from(b'F')
                && is_down(VK_CONTROL)
                && self.field(SEARCH_FIELD).is_some() =>
            {
                self.focus_on(Some(SEARCH_FIELD.to_owned()), true);
            }
            _ => {}
        }
    }

    fn field_key(&mut self, key: u16, after: &mut After) {
        match key {
            VK_RETURN => self.press_main(after),
            key => self.key(key, after),
        }
    }

    /// Enter in a sheet presses its main button.
    fn press_main(&mut self, after: &mut After) {
        let main = self
            .layout
            .reachable()
            .find(|item| item.paper == Paper::Main && item.enabled)
            .map(|item| item.id.clone());
        if let Some(id) = main
            && is_sheet_open(&self.layout)
        {
            self.act(&id, after);
        }
    }

    fn escape(&mut self) {
        if is_sheet_open(&self.layout) {
            self.send(Msg::CloseSheet);
        } else if !self.model.search.is_empty() && self.field(SEARCH_FIELD).is_some() {
            self.send(Msg::Typed(SEARCH_FIELD, String::new()));
        }
    }

    // Pointer

    fn watch_leave(&self) {
        let mut watch = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        // SAFETY: Our own window.
        unsafe { TrackMouseEvent(&mut watch) };
    }

    fn look_under_pointer(&mut self) {
        let under: Vec<String> = self.pointer.map_or_else(Vec::new, |(x, y)| {
            self.layout
                .under(x, y)
                .map(|item| item.id.clone())
                .filter(|id| !id.is_empty())
                .collect()
        });
        // A part that is held down keeps the pointer.
        let under = match &self.pressed {
            Some(held) if under.last() != Some(held) => Vec::new(),
            _ => under,
        };
        if under == self.hovered {
            return;
        }
        self.motion.advance(self.origin.elapsed());
        for id in self.hovered.iter().filter(|id| !under.contains(id)) {
            self.motion.set_hover(id, false);
        }
        for id in under.iter().filter(|id| !self.hovered.contains(id)) {
            self.motion.set_hover(id, true);
        }
        self.hovered = under;
        self.animate();
    }

    fn down(&mut self, x: f32, y: f32) {
        let id = self.layout.hit(x, y).map(|item| item.id.clone());
        self.focus_on(id.clone(), false);
        if let Some(id) = &id {
            self.motion.advance(self.origin.elapsed());
            self.motion.set_press(id, true);
            self.animate();
            // SAFETY: Our own window. `up` gives the pointer back.
            unsafe { SetCapture(self.hwnd) };
        }
        self.pressed = id;
    }

    fn up(&mut self, x: f32, y: f32, after: &mut After) {
        let Some(held) = self.pressed.take() else {
            return;
        };
        // SAFETY: Gives back what `down` took.
        unsafe { ReleaseCapture() };
        self.motion.advance(self.origin.elapsed());
        self.motion.set_press(&held, false);
        self.animate();
        if self.layout.hit(x, y).is_some_and(|item| item.id == held) {
            self.act(&held, after);
        }
        self.look_under_pointer();
    }

    fn act(&mut self, id: &str, after: &mut After) {
        let Some(item) = self.layout.item(id).filter(|item| item.enabled) else {
            return;
        };
        match item.act.clone() {
            Some(Act::Do(msg)) => self.send(msg),
            Some(Act::Menu(lines)) => after.menu = Some((item.rect, lines)),
            None => {}
        }
    }

    fn context(&mut self, at: Option<(f32, f32)>, after: &mut After) {
        let (x, y) = match at {
            Some(at) => at,
            None => {
                let Some(item) = self.focus.as_deref().and_then(|id| self.layout.item(id)) else {
                    return;
                };
                (item.rect.x, item.rect.y + item.rect.h / 2.0)
            }
        };
        let lines = self.layout.context_at(x, y);
        if !lines.is_empty() {
            after.menu = Some((Rect::new(x, y, 0.0, 0.0), lines.to_vec()));
        }
    }

    // Scrolling

    fn scroll_by(&mut self, id: &str, by: f32) {
        let now = self.offsets.get(id).copied().unwrap_or_default();
        self.scroll_to(id, now + by);
    }

    fn scroll_to(&mut self, id: &str, offset: f32) {
        self.offsets.insert(id.to_owned(), offset);
        self.lay_out();
    }

    /// Scrolls as little as shows all of `rect`.
    fn reveal(&mut self, rect: Rect) {
        let area = self
            .layout
            .scrolls
            .iter()
            .rfind(|area| rect.x >= area.rect.x && rect.right() <= area.rect.right() + 0.5);
        let Some(area) = area else {
            return;
        };
        // The title above the page is in the same column and does not scroll.
        if rect.bottom() <= area.rect.y && area.offset == 0.0 {
            return;
        }
        let (above, below) = (area.rect.y - rect.y, rect.bottom() - area.rect.bottom());
        let by = if above > 0.0 { -above } else { below.max(0.0) };
        if by != 0.0 && self.is_in_scroll(rect) {
            let id = area.id.clone();
            self.scroll_by(&id, by);
        }
    }

    /// Whether the part at `rect` moves when the page scrolls.
    fn is_in_scroll(&self, rect: Rect) -> bool {
        let Some(at) = self.layout.items.iter().rposition(|item| item.clips) else {
            return false;
        };
        self.layout.items[at..self.layout.items[at].end]
            .iter()
            .any(|item| item.rect == rect)
    }

    fn page_scroll(&self) -> Option<&super::node::Scroll> {
        self.layout
            .scrolls
            .iter()
            .find(|area| area.id == PAGE_SCROLL)
    }

    /// Windows' own scroll bar, at the edge of the window, shows where the page is.
    fn set_scroll_bar(&self) {
        let px = |v: f32| (v * self.scale).round() as i32;
        let (content, page, offset) = self.page_scroll().map_or((0.0, 0.0, 0.0), |area| {
            (area.content, area.rect.h, area.offset)
        });
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMin: 0,
            nMax: px(content) - 1,
            // A page as high as its content has no bar.
            nPage: px(page).max(0) as u32,
            nPos: px(offset),
            nTrackPos: 0,
        };
        // SAFETY: Our own window. When the bar comes or goes, the new size comes as an event.
        unsafe { SetScrollInfo(self.hwnd, SB_VERT, &info, 1) };
    }

    fn scroll_bar(&mut self, command: SCROLLBAR_COMMAND) {
        let Some(page) = self.page_scroll().map(|area| area.rect.h) else {
            return;
        };
        match command {
            SB_LINEUP => self.scroll_by(PAGE_SCROLL, -layout::NAV_ROW),
            SB_LINEDOWN => self.scroll_by(PAGE_SCROLL, layout::NAV_ROW),
            SB_PAGEUP => self.scroll_by(PAGE_SCROLL, -page),
            SB_PAGEDOWN => self.scroll_by(PAGE_SCROLL, page),
            SB_THUMBTRACK => {
                let mut info = SCROLLINFO {
                    cbSize: size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_TRACKPOS,
                    ..Default::default()
                };
                // SAFETY: Reads the bar of our own window.
                unsafe { GetScrollInfo(self.hwnd, SB_VERT, &mut info) };
                self.scroll_to(PAGE_SCROLL, info.nTrackPos as f32 / self.scale);
            }
            _ => {}
        }
    }

    // Screen reader

    fn tree(&self) -> accesskit::TreeUpdate {
        // A field is a window of its own, and has the focus itself.
        let focus = self.focus.as_deref().filter(|id| self.field(id).is_none());
        tree(&self.layout, focus, self.scale)
    }

    fn access(&mut self, request: &ActionRequest, after: &mut After) {
        let Some((id, rect)) = target(&self.layout, request).map(|it| (it.id.clone(), it.rect))
        else {
            return;
        };
        match request.action {
            Action::Click => self.act(&id, after),
            Action::Focus => self.focus_on(Some(id), true),
            Action::ScrollIntoView => self.reveal(rect),
            _ => {}
        }
    }

    // Its place on the screen

    fn note_place(&mut self) {
        let mut at = RECT::default();
        // SAFETY: Our own window.
        let (is_large, is_hidden) = unsafe {
            GetWindowRect(self.hwnd, &mut at);
            (IsZoomed(self.hwnd) != 0, IsWindowVisible(self.hwnd) == 0)
        };
        if is_hidden {
            return;
        }
        if is_large {
            // The size from before stays, for when it is made smaller again.
            if let Some(place) = &mut self.place {
                place.maximized = true;
            }
            return;
        }
        self.place = Some(Place {
            x: at.left,
            y: at.top,
            width: (at.right - at.left) as f32 / self.scale,
            height: (at.bottom - at.top) as f32 / self.scale,
            maximized: false,
        });
    }

    fn save_place(&self) {
        if let (Some(path), Some(place)) = (&self.place_file, &self.place)
            && let Err(err) = place.save(path)
        {
            self.log(&format!("Could not remember the window's size: {err}"));
        }
    }
}

fn is_sheet_open(page: &Layout) -> bool {
    page.items.iter().any(|item| item.modal)
}

fn client_size(hwnd: HWND) -> (u32, u32) {
    let mut inside = RECT::default();
    // SAFETY: Our own window.
    unsafe { GetClientRect(hwnd, &mut inside) };
    (inside.right.max(1) as u32, inside.bottom.max(1) as u32)
}

#[cfg(test)]
mod tests {
    use super::super::model::Page as Shown;
    use super::super::modes::ModeMsg;
    use super::super::tests::{host, ready};
    use super::*;
    use std::time::Duration;
    use windows_sys::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources,
    };

    // Failure modes covered:
    // 1. A fault while a page is laid out or drawn ends Onset, and the dictation with it.
    // 2. After a fault the tray thinks the window is still open, so it never opens again.
    // 3. Every time the window opens it keeps fonts, brushes, bitmaps or windows.

    fn open() -> (WindowHandle, Arc<UiMailbox>) {
        let mailbox = Arc::new(UiMailbox::new());
        let outside = Outside {
            engine: None,
            mailbox: Arc::clone(&mailbox),
            origin: Instant::now(),
            dictating: Arc::default(),
            logs_dir: Some(std::env::temp_dir()),
        };
        (
            WindowHandle::open(outside, host(&ready())).unwrap(),
            mailbox,
        )
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(60), "never: {what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn is_up(window: &WindowHandle) -> bool {
        let waiting = window.0.lock();
        waiting.hwnd != 0 && waiting.mails.is_empty()
    }

    #[test]
    fn a_fault_closes_the_window_alone_and_it_opens_again() {
        let (window, mailbox) = open();
        until("open", || is_up(&window));
        assert!(window.0.send(Mail::Fault));
        until("closed", || !window.is_open());
        until("told", || {
            let mut events = VecDeque::new();
            mailbox.drain_into(&mut events);
            events.iter().any(|it| {
                matches!(&it.event, AppEvent::ActionError(why) if why.as_str() == WINDOW_BROKE)
            })
        });

        let (window, _) = open();
        until("open again", || is_up(&window));
        assert!(window.is_open());
    }

    #[test]
    fn a_window_that_was_closed_leaves_nothing_behind() {
        let held = || {
            // SAFETY: Counts what this process holds.
            unsafe {
                let process = GetCurrentProcess();
                GetGuiResources(process, GR_GDIOBJECTS) + GetGuiResources(process, GR_USEROBJECTS)
            }
        };
        let visit = || {
            let (window, _) = open();
            for page in Shown::ALL {
                window.send(Msg::Go(page));
            }
            window.send(Msg::Mode(ModeMsg::New));
            until("all pages", || is_up(&window));
            let inbox = Arc::clone(&window.0);
            drop(window);
            until("closed", || inbox.lock().closed);
        };
        // The first ones load fonts and libraries that stay.
        (0..3).for_each(|_| visit());
        let before = held();
        (0..12).for_each(|_| visit());
        // A window says that it is closed a moment before its thread has let go of everything.
        let start = Instant::now();
        let mut after = held();
        while after > before + 6 && start.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(20));
            after = held();
        }
        assert!(after <= before + 6, "{before} before, {after} after");
    }
}
