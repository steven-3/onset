//! What the window takes from Windows: the theme, the text size, whether things may move, the
//! person's time and dates, and the look of what Windows draws itself.

use super::canvas::Color;
use super::frame::Clock;
use super::node::MenuLine;
use super::place::Area;
use super::text_field::colorref;
use crate::Theme;
use crate::process::{read_windows_themes, to_wide};
use crate::recent::escape_mnemonics;
use crate::tray::{format_local_time, local_time};
use inflect_core::tokens::colors;
use std::mem::transmute;
use std::ptr::{null, null_mut};
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT, RECT, SYSTEMTIME};
use windows_sys::Win32::Globalization::{DATE_LONGDATE, GetDateFormatEx};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Controls::{
    SetWindowTheme, SetWindowThemeAttribute, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWCAPTION,
    WTNCA_NODRAWICON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuRadioItem, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_BYCOMMAND,
    MF_DISABLED, MF_GRAYED, MF_STRING, SPI_GETCLIENTAREAANIMATION, SPI_GETWHEELSCROLLLINES,
    SystemParametersInfoW, TPM_NONOTIFY, TPM_RETURNCMD, TPM_VERTICAL, TPMPARAMS, TrackPopupMenuEx,
};
use windows_sys::core::{s, w};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// Windows' "Text size": 1 at 100%.
    pub text: f32,
    /// "Animation effects" are off.
    pub still: bool,
}

impl Look {
    pub fn now() -> Self {
        let mut animated = 1i32;
        // SAFETY: Writes one BOOL.
        unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animated).cast(), 0);
        }
        Self {
            dark: read_windows_themes().0 == Theme::Dark,
            text: text_size(),
            still: animated == 0,
        }
    }
}

fn text_size() -> f32 {
    let mut percent = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    // SAFETY: Reads one DWORD.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Accessibility"),
            w!("TextScaleFactor"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut percent).cast(),
            &mut bytes,
        )
    };
    if result == ERROR_SUCCESS {
        percent.clamp(100, 225) as f32 / 100.0
    } else {
        1.0
    }
}

/// How many lines one notch of the wheel goes. `None` is a whole page.
pub fn wheel_lines() -> Option<f32> {
    let mut lines = 3u32;
    // SAFETY: Writes one UINT.
    unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut lines).cast(), 0) };
    (lines != u32::MAX).then_some(lines as f32)
}

/// Lets the menus of this process be dark when Windows is. Windows has no public call for it.
pub fn allow_dark_menus() {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const ALLOW_DARK: i32 = 1;
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    // SAFETY: Since Windows 10 1809 this ordinal takes one number. Older ones do not have it, and
    // the name of the library is checked by Windows' own loader.
    unsafe {
        let theme = LoadLibraryExW(w!("uxtheme.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if theme.is_null() || GetProcAddress(theme, s!("SetWindowTheme")).is_none() {
            return;
        }
        if let Some(set) = GetProcAddress(theme, SET_PREFERRED_APP_MODE as *const u8) {
            transmute::<unsafe extern "system" fn() -> isize, SetPreferredAppMode>(set)(ALLOW_DARK);
        }
    }
}

/// Gives the caption and the scroll bar, which Windows draws, the colours of the page. Windows 10
/// has a dark caption and no other colours.
pub fn dress(hwnd: HWND, dark: bool) {
    let set = |attribute: i32, value: u32| {
        // SAFETY: Both attributes are four bytes. One that Windows does not know changes nothing.
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            );
        }
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    set(
        DWMWA_CAPTION_COLOR,
        colorref(Color::of(colors::RAIL, dark, 1.0)),
    );
    let theme = if dark {
        w!("DarkMode_Explorer")
    } else {
        w!("Explorer")
    };
    // The sidebar has the name and the mark, so the caption does not repeat them.
    let quiet = WTNCA_NODRAWCAPTION | WTNCA_NODRAWICON;
    let options = WTA_OPTIONS {
        dwFlags: quiet,
        dwMask: quiet,
    };
    // SAFETY: Our own window and a value on this stack.
    unsafe {
        SetWindowTheme(hwnd, theme, null());
        SetWindowThemeAttribute(
            hwnd,
            WTA_NONCLIENT,
            (&raw const options).cast(),
            size_of::<WTA_OPTIONS>() as u32,
        );
    }
}

/// What is free for windows on the screen that `at` is on or near. Without `at`, on the one with
/// the pointer.
pub fn work_area(at: Option<(i32, i32)>) -> Area {
    let mut point = POINT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Both calls write to values on this stack.
    unsafe {
        match at {
            Some((x, y)) => point = POINT { x, y },
            None => {
                GetCursorPos(&mut point);
            }
        }
        GetMonitorInfoW(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    let RECT {
        left,
        top,
        right,
        bottom,
    } = info.rcWork;
    Area {
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
    }
}

/// Opens a menu under `part`, or over it when there is no room, and returns the chosen line. The
/// person's other windows and the page's own timers go on meanwhile.
pub fn choose(hwnd: HWND, part: Area, lines: &[MenuLine]) -> Option<usize> {
    let mut corner = POINT {
        x: part.x,
        y: part.y,
    };
    // SAFETY: The menu is ours and destroyed below. It copies its words.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (at, line) in lines.iter().enumerate() {
            let usable = if line.msg.is_some() {
                MF_STRING
            } else {
                MF_STRING | MF_DISABLED | MF_GRAYED
            };
            let id = at + 1;
            AppendMenuW(
                menu,
                usable,
                id,
                to_wide(&escape_mnemonics(&line.label)).as_ptr(),
            );
            if line.chosen {
                let id = id as u32;
                CheckMenuRadioItem(menu, id, id, id, MF_BYCOMMAND);
            }
        }
        ClientToScreen(hwnd, &mut corner);
        let keep_clear = TPMPARAMS {
            cbSize: size_of::<TPMPARAMS>() as u32,
            rcExclude: RECT {
                left: corner.x,
                top: corner.y,
                right: corner.x + part.w,
                bottom: corner.y + part.h,
            },
        };
        let chosen = TrackPopupMenuEx(
            menu,
            TPM_VERTICAL | TPM_RETURNCMD | TPM_NONOTIFY,
            corner.x,
            corner.y + part.h,
            hwnd,
            &keep_clear,
        );
        DestroyMenu(menu);
        usize::try_from(chosen).ok()?.checked_sub(1)
    }
}

/// The time zone, the clock and the language that Windows is set to.
pub struct WindowsClock;

impl Clock for WindowsClock {
    fn day(&self, epoch_ms: u64) -> i64 {
        local_time(epoch_ms).map_or(0, |it| day_number(it.wYear, it.wMonth, it.wDay))
    }

    fn today(&self) -> i64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |now| now.as_millis() as u64);
        self.day(now)
    }

    fn time(&self, epoch_ms: u64) -> String {
        format_local_time(epoch_ms, false)
    }

    fn date(&self, epoch_ms: u64) -> String {
        local_time(epoch_ms).map_or_else(String::new, |it| long_date(&it))
    }
}

fn long_date(day: &SYSTEMTIME) -> String {
    let mut words = [0u16; 128];
    // SAFETY: A null locale is the person's own. The call writes no more than `words` holds.
    let written = unsafe {
        GetDateFormatEx(
            null(),
            DATE_LONGDATE,
            day,
            null(),
            words.as_mut_ptr(),
            words.len() as i32,
            null(),
        )
    };
    // The count has the NUL in it.
    let length = usize::try_from(written).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(&words[..length])
}

/// Days of the calendar, counted from 1 March of the year 0.
fn day_number(year: u16, month: u16, day: u16) -> i64 {
    let (month, day) = (i64::from(month), i64::from(day));
    // The year starts in March, so that a leap day is its last.
    let year = i64::from(year) - i64::from(month <= 2);
    let months = (month + 9) % 12;
    365 * year + year / 4 - year / 100 + year / 400 + (153 * months + 2) / 5 + day - 1
}

#[cfg(test)]
mod tests {
    use super::day_number;

    // Failure mode: "Yesterday" is wrong across the end of a month, a leap day or a year.
    #[test]
    fn days_follow_each_other_across_months_and_years() {
        assert_eq!(day_number(2026, 3, 1) - day_number(2026, 2, 28), 1);
        assert_eq!(day_number(2028, 3, 1) - day_number(2028, 2, 28), 2);
        assert_eq!(day_number(2027, 1, 1) - day_number(2026, 12, 31), 1);
        assert_eq!(day_number(2027, 5, 9) - day_number(2026, 5, 9), 365);
    }
}
