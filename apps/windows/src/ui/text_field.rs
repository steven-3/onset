//! A text field is Windows' own edit control, so that typing, selecting, the clipboard, input
//! methods and screen readers work as everywhere. The box around it is drawn by the page.

use super::canvas::{Color, Type};
use super::node::{Field, FieldKind};
use super::place::Area;
use crate::process::to_wide;
use inflect_core::tokens::colors;
use std::io;
use std::ptr::{null, null_mut};
use windows::Win32::Foundation::HWND as ComHwnd;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{CAccPropServices, IAccPropServices, PROPID_ACC_NAME};
use windows::core::HSTRING;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CreateFontW, CreateRectRgn, CreateSolidBrush, DEFAULT_CHARSET, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, GetDC, HBRUSH, HFONT,
    InvalidateRect, ReleaseDC, SelectObject, SetBkMode, SetTextColor, SetWindowRgn, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{EM_SETMARGINS, EM_SETSEL};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_RETURN, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, EC_LEFTMARGIN, EC_RIGHTMARGIN,
    ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_PASSWORD, GWLP_USERDATA, GWLP_WNDPROC,
    GetClientRect, GetParent, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, WM_APP, WM_CHAR, WM_KEYDOWN, WM_KILLFOCUS, WM_PAINT, WM_PASTE, WM_SETFOCUS,
    WM_SETFONT, WM_SETTEXT, WM_UNDO, WNDPROC, WS_CHILD,
};
use windows_sys::core::w;

/// Sent to the window when Tab, Enter or Escape is pressed in a field, with the key.
pub const WM_FIELD_KEY: u32 = WM_APP + 41;

/// How the fields look now.
pub struct FieldLook {
    font: HFONT,
    pub brush: HBRUSH,
    pub paper: COLORREF,
    pub ink: COLORREF,
    pub muted: COLORREF,
}

pub fn colorref(color: Color) -> COLORREF {
    let part = |v: f32| (v * 255.0).round() as u32;
    part(color.r) | part(color.g) << 8 | part(color.b) << 16
}

impl FieldLook {
    pub fn new(family: &str, dark: bool, scale: f32) -> Self {
        let ink = |ink| colorref(Color::of(ink, dark, 1.0));
        let paper = ink(colors::INSET);
        let family = to_wide(family);
        // SAFETY: Makes one font and one brush, which `drop` gives back.
        unsafe {
            Self {
                font: CreateFontW(
                    -(Type::Help.size() * scale).round() as i32,
                    0,
                    0,
                    0,
                    i32::from(Type::Help.weight()),
                    0,
                    0,
                    0,
                    u32::from(DEFAULT_CHARSET),
                    0,
                    0,
                    u32::from(CLEARTYPE_QUALITY),
                    0,
                    family.as_ptr(),
                ),
                brush: CreateSolidBrush(paper),
                paper,
                ink: ink(colors::TEXT),
                muted: ink(colors::MUTED),
            }
        }
    }
}

impl Drop for FieldLook {
    fn drop(&mut self) {
        // SAFETY: Both are ours. A field gets its new font before the old look is dropped.
        unsafe {
            DeleteObject(self.font);
            DeleteObject(self.brush);
        }
    }
}

/// What `field_proc` needs. Lives as long as the control.
struct Extra {
    proc: WNDPROC,
    placeholder: Vec<u16>,
    muted: COLORREF,
    font: HFONT,
    /// It has several lines, and Enter starts a new one.
    area: bool,
}

pub struct TextField {
    pub id: &'static str,
    hwnd: HWND,
    extra: *mut Extra,
}

impl TextField {
    pub fn new(parent: HWND, shown: &Field, look: &FieldLook) -> io::Result<Self> {
        let area = shown.kind == FieldKind::Area;
        let style = match shown.kind {
            FieldKind::Line => ES_AUTOHSCROLL,
            FieldKind::Secret => ES_AUTOHSCROLL | ES_PASSWORD,
            FieldKind::Area => ES_MULTILINE | ES_AUTOVSCROLL,
        };
        // SAFETY: Creates a child of our own window on its thread, and puts `field_proc` before
        // the control's own procedure, which `extra` keeps.
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                w!("EDIT"),
                w!(""),
                WS_CHILD | style as u32,
                0,
                0,
                0,
                0,
                parent,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            let extra = Box::into_raw(Box::new(Extra {
                proc: std::mem::transmute::<isize, WNDPROC>(GetWindowLongPtrW(hwnd, GWLP_WNDPROC)),
                placeholder: shown.placeholder.encode_utf16().collect(),
                muted: look.muted,
                font: look.font,
                area,
            }));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, extra as isize);
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, field_proc as *const () as isize);
            let field = Self {
                id: shown.id,
                hwnd,
                extra,
            };
            field.set_look(look);
            field.set_name(shown.name);
            Ok(field)
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    fn set_name(&self, name: &str) {
        // SAFETY: Tells accessibility the name of our own control. Without it the field works and
        // is read as "edit".
        unsafe {
            let made: windows::core::Result<IAccPropServices> =
                CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER);
            if let Ok(names) = made {
                const OBJID_CLIENT: u32 = 0xFFFF_FFFC;
                let _ = names.SetHwndPropStr(
                    ComHwnd(self.hwnd),
                    OBJID_CLIENT,
                    0,
                    PROPID_ACC_NAME,
                    &HSTRING::from(name),
                );
            }
        }
    }

    pub fn set_look(&self, look: &FieldLook) {
        // SAFETY: `extra` lives until `drop`. The control uses the font it is given from now on.
        unsafe {
            (*self.extra).muted = look.muted;
            (*self.extra).font = look.font;
            SendMessageW(self.hwnd, WM_SETFONT, look.font as usize, 0);
            let no_margins = (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize;
            SendMessageW(self.hwnd, EM_SETMARGINS, no_margins, 0);
            InvalidateRect(self.hwnd, null(), 1);
        }
    }

    pub fn text(&self) -> String {
        // SAFETY: Reads our own control into a buffer of the length it said.
        unsafe {
            let mut units = vec![0; GetWindowTextLengthW(self.hwnd).max(0) as usize + 1];
            let read = GetWindowTextW(self.hwnd, units.as_mut_ptr(), units.len() as i32);
            String::from_utf16_lossy(&units[..read.max(0) as usize]).replace("\r\n", "\n")
        }
    }

    /// Puts `text` in, unless it is what the person has typed.
    pub fn set_text(&self, text: &str) {
        if self.text() != text {
            // SAFETY: NUL-terminated text for our own control.
            unsafe { SetWindowTextW(self.hwnd, to_wide(&text.replace('\n', "\r\n")).as_ptr()) };
        }
    }

    pub fn select_all(&self) {
        // SAFETY: Selects in our own control.
        unsafe { SendMessageW(self.hwnd, EM_SETSEL, 0, -1) };
    }

    /// Moves it to `place` and shows of it only what is inside `shown`.
    pub fn put(&self, place: Area, shown: Area) {
        let Area { x, y, w, h } = place;
        let (left, top) = ((shown.x - x).max(0), (shown.y - y).max(0));
        let right = (shown.x + shown.w - x).min(w);
        let bottom = (shown.y + shown.h - y).min(h);
        // SAFETY: Moves our own control. Windows owns the region from here on.
        unsafe {
            let whole = (left, top, right, bottom) == (0, 0, w, h);
            let region = if whole {
                null_mut()
            } else {
                CreateRectRgn(left, top, right.max(left), bottom.max(top))
            };
            SetWindowRgn(self.hwnd, region, 1);
            SetWindowPos(
                self.hwnd,
                null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

impl Drop for TextField {
    fn drop(&mut self) {
        // SAFETY: The control goes first, so nothing reads `extra` after it is gone. When the
        // window was destroyed, the control went with it and the first call does nothing.
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
            drop(Box::from_raw(self.extra));
        }
    }
}

/// Whether this `WM_KEYDOWN` repeats one, because the key is still down.
pub fn is_held(l: LPARAM) -> bool {
    l & (1 << 30) != 0
}

unsafe extern "system" fn field_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: `extra` is set right after the control is made and cleared before it is freed.
    let extra = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Extra).as_ref() };
    let Some(extra) = extra else {
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    };
    let key = w as u16;
    // SAFETY: Reads the state of a key at the time of this message.
    let is_down = |key: u16| unsafe { GetKeyState(key.into()) } < 0;
    match msg {
        WM_KEYDOWN | WM_CHAR if extra.area && key == VK_RETURN => {}
        WM_KEYDOWN if key == VK_RETURN && is_held(l) => return 0,
        WM_KEYDOWN if matches!(key, VK_TAB | VK_RETURN | VK_ESCAPE) => {
            // SAFETY: Asks our own window.
            unsafe { SendMessageW(GetParent(hwnd), WM_FIELD_KEY, w, 0) };
            return 0;
        }
        // AltGr is Ctrl and Alt together, and types a letter of its own on some keyboards.
        WM_KEYDOWN if key == u16::from(b'A') && is_down(VK_CONTROL) && !is_down(VK_MENU) => {
            // SAFETY: Selects in our own control.
            unsafe { SendMessageW(hwnd, EM_SETSEL, 0, -1) };
            return 0;
        }
        // The letters of the keys above. The control would beep at them.
        WM_CHAR if matches!(key, 0x01 | 0x09 | 0x0D | 0x1B) => return 0,
        _ => {}
    }
    // SAFETY: Asks our own control.
    let is_empty = || unsafe { GetWindowTextLengthW(hwnd) } == 0;
    let shows_placeholder = !extra.placeholder.is_empty();
    let changes = shows_placeholder
        && matches!(
            msg,
            WM_SETFOCUS | WM_KILLFOCUS | WM_SETTEXT | WM_CHAR | WM_KEYDOWN | WM_PASTE | WM_UNDO
        );
    let was_empty = changes && is_empty();
    // SAFETY: Hands the message to the control's own procedure.
    let result = unsafe { CallWindowProcW(extra.proc, hwnd, msg, w, l) };
    // The control draws over the placeholder at once here, without a WM_PAINT.
    if changes && (was_empty || is_empty()) {
        // SAFETY: Our own control.
        unsafe { InvalidateRect(hwnd, null(), 1) };
    }
    if msg == WM_PAINT && shows_placeholder && is_empty() {
        // SAFETY: Draws over what the control has just painted, while it is empty.
        unsafe {
            let dc = GetDC(hwnd);
            let before = SelectObject(dc, extra.font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, extra.muted);
            let mut place = RECT::default();
            GetClientRect(hwnd, &mut place);
            DrawTextW(
                dc,
                extra.placeholder.as_ptr(),
                extra.placeholder.len() as i32,
                &mut place,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(dc, before);
            ReleaseDC(hwnd, dc);
        }
    }
    result
}
