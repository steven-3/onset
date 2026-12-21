//! Thin Win32 system tray icon (`Shell_NotifyIconW`), runtime Pitch `HICON`, and native popup menu.

use crate::process::to_wide;
use crate::shutdown::ShutdownController;
use crate::tray_model::{
    IDM_STATUS, PostMenuFocusAction, TRAY_TIP_MAX_UTF16, TrayCommand, TrayMenuItem,
    TrayMenuTrigger, TrayTriggerSource, anchor_from_rect, decide_post_menu_focus,
    encode_wide_fixed, icon_size_for_metric, pixmap_to_icon_bitmap_data, tray_menu_command,
    tray_menu_id,
};
use crate::{Theme, draw_pitch_icon};
use std::io;
use std::ptr;
use std::sync::Arc;
use windows_sys::Win32::Foundation::{FILETIME, HWND, POINT, RECT, SYSTEMTIME};
use windows_sys::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HBITMAP,
};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETFOCUS,
    NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuRadioItem, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu,
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, HICON, HMENU, ICONINFO, IsWindow,
    MF_BYPOSITION, MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, PostMessageW, SM_CXSMICON, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_NULL,
};

pub const TRAY_ICON_ID: u32 = 1;
pub const WM_TRAY_CALLBACK: u32 = WM_APP + 10;

struct OwnedBitmap(HBITMAP);

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid GDI bitmap handle owned exclusively by this guard.
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

pub struct OwnedIcon(HICON);

impl OwnedIcon {
    /// Draw the Pitch mark with `draw_pitch_icon` and build a Win32 `HICON` via `CreateIconIndirect`.
    pub fn from_pitch_mark(size: u32, theme: Theme) -> io::Result<Self> {
        let pixmap = draw_pitch_icon(size, theme)?;
        let data = pixmap_to_icon_bitmap_data(&pixmap);

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: data.width as i32,
                // Positive height = standard bottom-up DIB for broad Windows/Wine compatibility.
                biHeight: data.height as i32,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits = ptr::null_mut();
        // SAFETY: Valid `BITMAPINFO`; `CreateDIBSection` allocates a 32-bit bottom-up BGRA buffer.
        let color_handle = unsafe {
            CreateDIBSection(
                ptr::null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            )
        };
        if color_handle.is_null() || bits.is_null() {
            let err = io::Error::last_os_error();
            if !color_handle.is_null() {
                unsafe {
                    DeleteObject(color_handle);
                }
            }
            return Err(err);
        }
        let color = OwnedBitmap(color_handle);

        // SAFETY: `bits` points to `width * height` 4-byte pixels allocated by `CreateDIBSection`.
        unsafe {
            ptr::copy_nonoverlapping(
                data.bgra_bottom_up.as_ptr(),
                bits.cast::<[u8; 4]>(),
                data.bgra_bottom_up.len(),
            );
        }

        // SAFETY: `mask_top_down` is WORD-aligned 1-bpp top-down data matching `width x height`.
        let mask_handle = unsafe {
            CreateBitmap(
                data.width as i32,
                data.height as i32,
                1,
                1,
                data.mask_top_down.as_ptr().cast(),
            )
        };
        if mask_handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mask = OwnedBitmap(mask_handle);

        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask.0,
            hbmColor: color.0,
        };
        // SAFETY: `CreateIconIndirect` copies both bitmaps into the returned `HICON`.
        let hicon = unsafe { CreateIconIndirect(&icon_info) };
        if hicon.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(hicon))
    }

    fn raw(&self) -> HICON {
        self.0
    }
}

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid `HICON` returned by `CreateIconIndirect`.
            unsafe {
                DestroyIcon(self.0);
            }
            self.0 = ptr::null_mut();
        }
    }
}

fn small_icon_size(hwnd: HWND) -> u32 {
    // SAFETY: Queries system small-icon metric for the window's DPI (falling back to primary).
    let raw = unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi != 0 {
            GetSystemMetricsForDpi(SM_CXSMICON, dpi)
        } else {
            GetSystemMetrics(SM_CXSMICON)
        }
    };
    icon_size_for_metric(raw)
}

fn base_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    }
}

pub struct TrayIcon {
    hwnd: HWND,
    icon: Option<OwnedIcon>,
    size: u32,
    theme: Theme,
    tooltip: String,
    installed: bool,
    shutdown: Arc<ShutdownController>,
}

impl TrayIcon {
    /// Create the tray icon controller without failing startup if icon drawing fails.
    /// Any icon creation error is returned alongside the handle for logging.
    pub fn new(
        hwnd: HWND,
        theme: Theme,
        tooltip: &str,
        shutdown: Arc<ShutdownController>,
    ) -> (Self, Option<io::Error>) {
        let size = small_icon_size(hwnd);
        let (icon, icon_err) = match OwnedIcon::from_pitch_mark(size, theme) {
            Ok(icon) => (Some(icon), None),
            Err(err) => (None, Some(err)),
        };
        let mut tray = Self {
            hwnd,
            icon,
            size,
            theme,
            tooltip: tooltip.to_owned(),
            installed: false,
            shutdown,
        };
        tray.add_to_shell();
        (tray, icon_err)
    }

    fn add_to_shell(&mut self) {
        // Shutdown deletes the icon by window handle, possibly from inside one of the shell
        // calls below. Adding it again after that would leave a dead icon in the tray.
        if self.shutdown.is_started() {
            self.installed = false;
            return;
        }
        let mut nid = base_nid(self.hwnd);
        nid.uFlags = NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_TRAY_CALLBACK;
        if let Some(icon) = &self.icon {
            nid.uFlags |= NIF_ICON;
            nid.hIcon = icon.raw();
        }
        nid.szTip = encode_wide_fixed::<TRAY_TIP_MAX_UTF16>(&self.tooltip);
        // SAFETY: Valid initialized `NOTIFYICONDATAW` with matching `cbSize`.
        // If `NIM_ADD` times out after Explorer already registered the icon, a fallback
        // `NIM_MODIFY` succeeds and recovers `installed`.
        let added = unsafe {
            Shell_NotifyIconW(NIM_ADD, &nid) != 0 || Shell_NotifyIconW(NIM_MODIFY, &nid) != 0
        };
        self.installed = added;
        if added {
            let mut version = base_nid(self.hwnd);
            version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            // SAFETY: Best-effort upgrade to v4 tray notifications; classic events remain handled.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &version);
            }
        }
    }

    /// Re-add the icon after Explorer restarts (`TaskbarCreated`).
    pub fn reinstall(&mut self) {
        self.add_to_shell();
    }

    pub fn set_tooltip(&mut self, tooltip: &str) {
        if self.tooltip == tooltip {
            return;
        }
        self.tooltip.clear();
        self.tooltip.push_str(tooltip);
        if !self.installed {
            self.add_to_shell();
            return;
        }
        let mut nid = base_nid(self.hwnd);
        nid.uFlags = NIF_TIP | NIF_SHOWTIP;
        nid.szTip = encode_wide_fixed::<TRAY_TIP_MAX_UTF16>(&self.tooltip);
        // SAFETY: Valid `NOTIFYICONDATAW` updating the tooltip with `NIF_SHOWTIP`.
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) == 0 } {
            self.add_to_shell();
        }
    }

    pub fn refresh_icon(&mut self, theme: Theme) {
        let size = small_icon_size(self.hwnd);
        if self.icon.is_some() && size == self.size && theme == self.theme {
            return;
        }
        let Ok(new_icon) = OwnedIcon::from_pitch_mark(size, theme) else {
            return;
        };
        if self.installed {
            let mut nid = base_nid(self.hwnd);
            nid.uFlags = NIF_ICON | NIF_SHOWTIP;
            nid.hIcon = new_icon.raw();
            // SAFETY: Valid `NOTIFYICONDATAW` updating the icon while keeping `NIF_SHOWTIP`.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }
        self.icon = Some(new_icon);
        self.size = size;
        self.theme = theme;
    }

    pub fn remove(&mut self) {
        if self.installed {
            self.installed = false;
            Self::remove_by_hwnd(self.hwnd);
        }
    }

    /// Remove the tray icon using only the host window handle (safe from `WM_ENDSESSION`).
    pub fn remove_by_hwnd(hwnd: HWND) {
        if hwnd.is_null() {
            return;
        }
        let nid = base_nid(hwnd);
        // SAFETY: Valid `NOTIFYICONDATAW` identifying our tray icon for removal.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}

struct OwnedMenu(HMENU);

impl Drop for OwnedMenu {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid menu handle returned by `CreatePopupMenu`.
            unsafe {
                DestroyMenu(self.0);
            }
        }
    }
}

fn icon_rect_anchor(hwnd: HWND) -> Option<POINT> {
    let identifier = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    let mut rect = RECT::default();
    // SAFETY: `identifier` has initialized `cbSize` and `rect` is valid writable storage.
    let hr = unsafe { Shell_NotifyIconGetRect(&identifier, &mut rect) };
    if hr >= 0 {
        let (x, y) = anchor_from_rect(rect.left, rect.top, rect.right, rect.bottom);
        Some(POINT { x, y })
    } else {
        None
    }
}

fn menu_anchor_point(hwnd: HWND, trigger: TrayMenuTrigger) -> POINT {
    if let Some((x, y)) = trigger.anchor {
        return POINT { x, y };
    }
    if matches!(trigger.source, TrayTriggerSource::Keyboard)
        && let Some(pt) = icon_rect_anchor(hwnd)
    {
        return pt;
    }
    let mut pt = POINT::default();
    // SAFETY: Writes current screen cursor coordinates into `pt`.
    unsafe {
        GetCursorPos(&mut pt);
    }
    pt
}

/// The local time of `epoch_ms` (milliseconds since the Unix epoch) in the user's own time
/// format, with or without seconds. Empty when Windows cannot convert or format it.
pub fn format_local_time(epoch_ms: u64, with_seconds: bool) -> String {
    // A FILETIME counts 100-nanosecond intervals from 1601-01-01 UTC.
    const UNIX_EPOCH_IN_FILETIME_MS: u64 = 11_644_473_600_000;
    let Some(ticks) = epoch_ms
        .checked_add(UNIX_EPOCH_IN_FILETIME_MS)
        .and_then(|ms| ms.checked_mul(10_000))
    else {
        return String::new();
    };
    let file_time = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: Both calls read and write only the valid structs passed. A null time zone means
    // the one Windows is set to, with its daylight saving rules for that date.
    let converted = unsafe {
        FileTimeToSystemTime(&file_time, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(ptr::null(), &utc, &mut local) != 0
    };
    if !converted {
        return String::new();
    }
    let flags = if with_seconds { 0 } else { TIME_NOSECONDS };
    let mut buf = [0u16; 64];
    // SAFETY: A null locale name is the user's default locale and a null format is its own time
    // format. `buf` holds `buf.len()` UTF-16 units, and the call writes no more.
    let written = unsafe {
        GetTimeFormatEx(
            ptr::null(),
            flags,
            &local,
            ptr::null(),
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    match usize::try_from(written) {
        // The count includes the terminating NUL.
        Ok(len) if len > 1 => String::from_utf16_lossy(&buf[..len - 1]),
        _ => String::new(),
    }
}

/// Display the native popup menu anchored to the trigger location, restore foreground or
/// taskbar focus afterwards, and return the chosen command.
pub fn show_popup_menu(
    hwnd: HWND,
    items: &[TrayMenuItem],
    trigger: TrayMenuTrigger,
) -> Option<TrayCommand> {
    // SAFETY: Creates a fresh popup menu owned by `OwnedMenu`.
    let raw_menu = unsafe { CreatePopupMenu() };
    if raw_menu.is_null() {
        return None;
    }
    let menu = OwnedMenu(raw_menu);

    for item in items {
        match item {
            TrayMenuItem::Status(label) => {
                let wide = to_wide(label);
                // SAFETY: Valid menu handle and NUL-terminated UTF-16 string.
                unsafe {
                    AppendMenuW(
                        menu.0,
                        MF_STRING | MF_DISABLED | MF_GRAYED,
                        IDM_STATUS,
                        wide.as_ptr(),
                    );
                }
            }
            TrayMenuItem::Separator => {
                // SAFETY: Appending a separator requires no string pointer.
                unsafe {
                    AppendMenuW(menu.0, MF_SEPARATOR, 0, ptr::null());
                }
            }
            TrayMenuItem::Action {
                command,
                label,
                enabled,
            } => {
                let wide = to_wide(label);
                let flags = if *enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_DISABLED | MF_GRAYED
                };
                // SAFETY: Valid menu handle and NUL-terminated UTF-16 string.
                unsafe {
                    AppendMenuW(menu.0, flags, tray_menu_id(*command), wide.as_ptr());
                }
            }
            TrayMenuItem::Submenu {
                label,
                enabled,
                items,
            } => {
                // SAFETY: Creates a fresh popup submenu owned by `OwnedMenu` until attached.
                let raw_sub = unsafe { CreatePopupMenu() };
                if raw_sub.is_null() {
                    continue;
                }
                let sub = OwnedMenu(raw_sub);
                let mut selected_pos: Option<u32> = None;
                for (pos, radio) in items.iter().enumerate() {
                    let wide = to_wide(&radio.text);
                    let flags = if radio.enabled {
                        MF_STRING
                    } else {
                        MF_STRING | MF_DISABLED | MF_GRAYED
                    };
                    // SAFETY: Valid submenu handle and NUL-terminated UTF-16 string.
                    unsafe {
                        AppendMenuW(sub.0, flags, tray_menu_id(radio.command), wide.as_ptr());
                    }
                    if radio.selected {
                        selected_pos = u32::try_from(pos).ok();
                    }
                }
                if let (Some(pos), Ok(last)) =
                    (selected_pos, u32::try_from(items.len().saturating_sub(1)))
                    && !items.is_empty()
                {
                    // SAFETY: `sub.0` holds `items.len()` entries and `pos <= last`.
                    unsafe {
                        CheckMenuRadioItem(sub.0, 0, last, pos, MF_BYPOSITION);
                    }
                }
                let wide = to_wide(label);
                let mut flags = MF_POPUP | MF_STRING;
                if !*enabled {
                    flags |= MF_DISABLED | MF_GRAYED;
                }
                // SAFETY: Valid parent and child menu handles; on success the parent owns `sub.0`.
                let attached = unsafe { AppendMenuW(menu.0, flags, sub.0 as usize, wide.as_ptr()) };
                if attached != 0 {
                    std::mem::forget(sub);
                }
            }
            TrayMenuItem::Check {
                command,
                label,
                checked,
                enabled,
            } => {
                let wide = to_wide(label);
                let mut flags = MF_STRING | if *checked { MF_CHECKED } else { MF_UNCHECKED };
                if !*enabled {
                    flags |= MF_DISABLED | MF_GRAYED;
                }
                // SAFETY: Valid menu handle and NUL-terminated UTF-16 string.
                unsafe {
                    AppendMenuW(menu.0, flags, tray_menu_id(*command), wide.as_ptr());
                }
            }
            TrayMenuItem::Note(label) => {
                let wide = to_wide(label);
                // SAFETY: Valid menu handle and NUL-terminated UTF-16 string.
                unsafe {
                    AppendMenuW(
                        menu.0,
                        MF_STRING | MF_DISABLED | MF_GRAYED,
                        IDM_STATUS,
                        wide.as_ptr(),
                    );
                }
            }
            TrayMenuItem::Dictation {
                command,
                text,
                enabled,
            } => {
                // `text` is already escaped for the menu and holds no control character but the
                // tab before the time, so it goes in as it is.
                let wide = to_wide(text);
                let flags = if *enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_DISABLED | MF_GRAYED
                };
                // SAFETY: Valid menu handle and NUL-terminated UTF-16 string.
                unsafe {
                    AppendMenuW(menu.0, flags, tray_menu_id(*command), wide.as_ptr());
                }
            }
        }
    }

    let pt = menu_anchor_point(hwnd, trigger);
    // SAFETY: Save the foreground window before focusing the hidden host so we can hand focus
    // back after the menu closes (permitted by `SetForegroundWindow` while we own foreground).
    let previous_fg = unsafe { GetForegroundWindow() };
    unsafe {
        // KB135788: focus the hidden tray window before TrackPopupMenuEx and post WM_NULL after
        // so clicking outside the popup closes it immediately.
        SetForegroundWindow(hwnd);
    }
    // SAFETY: Valid menu and owner window; TPM_RETURNCMD returns the chosen command ID directly.
    let chosen_id = unsafe {
        TrackPopupMenuEx(
            menu.0,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            hwnd,
            ptr::null(),
        )
    };
    unsafe {
        PostMessageW(hwnd, WM_NULL, 0, 0);
    }

    let chosen = tray_menu_command(chosen_id as usize);

    // SAFETY: Passive checks before returning focus to the taskbar or previous app.
    let host_still_fg = unsafe { GetForegroundWindow() == hwnd };
    let previous_valid =
        !previous_fg.is_null() && previous_fg != hwnd && unsafe { IsWindow(previous_fg) != 0 };

    match decide_post_menu_focus(trigger.source, chosen, host_still_fg, previous_valid) {
        PostMenuFocusAction::NotifyIconSetFocus => {
            let nid = base_nid(hwnd);
            // SAFETY: Returns keyboard focus to the taskbar notification area per Win32 contract.
            let ok = unsafe { Shell_NotifyIconW(NIM_SETFOCUS, &nid) != 0 };
            if !ok && previous_valid {
                unsafe {
                    SetForegroundWindow(previous_fg);
                }
            }
        }
        PostMenuFocusAction::RestorePrevious => {
            // SAFETY: `previous_fg` was verified with `IsWindow` and our process currently owns
            // the foreground, satisfying `SetForegroundWindow` rules.
            unsafe {
                SetForegroundWindow(previous_fg);
            }
        }
        PostMenuFocusAction::None => {}
    }

    chosen
}
