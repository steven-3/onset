use crate::process::to_wide;
use crate::tray_model::BAR_WINDOW_CLASS;
use crate::{BarState, Theme, draw};
use std::io;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use tiny_skia::{IntRect, Pixmap};
use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

const FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000_u64.div_ceil(30));
const FRAME_TIMER: usize = 1;
const REFLOW: u32 = WM_APP + 1;

/// Own this on the GUI thread. Pass retrieved messages to `handle_message` before dispatch.
pub struct RecordingBar {
    // HTTRANSPARENT alone only forwards to windows on the same thread. The whole bar passes
    // through to other apps. An owned popup displays the exact Stop crop and takes its clicks.
    stop: Layer,
    body: Layer,
    current: Option<(BarState, Theme)>,
    last_draw: Option<Instant>,
    pending: bool,
    pressed: bool,
    presented: bool,
}

impl RecordingBar {
    pub fn new() -> io::Result<Self> {
        let _dpi = PerMonitor::enter()?;
        let body = Layer::new(null_mut(), WS_EX_TRANSPARENT)?;
        let stop = Layer::new(body.0, 0)?;
        Ok(Self {
            stop,
            body,
            current: None,
            last_draw: None,
            pending: false,
            pressed: false,
            presented: false,
        })
    }

    /// Newer updates replace a pending frame. No timer runs between updates.
    pub fn show(&mut self, state: BarState, theme: Theme) -> io::Result<()> {
        if !matches!(state, BarState::Recording { .. }) {
            self.pressed = false;
        }
        self.current = Some((state, theme));
        self.presented = false;
        self.refresh()
    }

    /// Whether the state last given to `show` has reached the screen. A frame waiting on the
    /// frame timer does not count.
    pub fn is_presented(&self) -> bool {
        self.presented
    }

    pub fn hide(&mut self) {
        self.cancel_timer();
        self.current = None;
        self.pressed = false;
        self.presented = false;
        self.stop.hide();
        self.body.hide();
    }

    pub(crate) fn hwnds(&self) -> (HWND, HWND) {
        (self.body.0, self.stop.0)
    }

    /// Hide both layered bar windows by handle without borrowing `RecordingBar`.
    pub(crate) fn hide_by_hwnds(body: HWND, stop: HWND) {
        for hwnd in [stop, body] {
            if !hwnd.is_null() && unsafe { IsWindow(hwnd) != 0 } {
                unsafe {
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW,
                    );
                }
            }
        }
    }

    /// Returns true only for a Stop click. Dispatch the message normally afterwards.
    pub fn handle_message(&mut self, msg: &MSG) -> io::Result<bool> {
        if self.current.is_none() {
            return Ok(false);
        }
        if msg.hwnd == self.body.0 {
            match msg.message {
                WM_TIMER if msg.wParam == FRAME_TIMER && self.pending => {
                    self.cancel_timer();
                    self.refresh()?;
                }
                REFLOW => self.refresh()?,
                _ => {}
            }
        } else if msg.hwnd == self.stop.0
            && matches!(self.current, Some((BarState::Recording { .. }, _)))
        {
            match msg.message {
                WM_LBUTTONDOWN => self.pressed = true,
                WM_LBUTTONUP => return Ok(std::mem::take(&mut self.pressed)),
                _ => {}
            }
        }
        Ok(false)
    }

    fn cancel_timer(&mut self) {
        if std::mem::take(&mut self.pending) {
            unsafe {
                KillTimer(self.body.0, FRAME_TIMER);
            }
        }
    }

    fn refresh(&mut self) -> io::Result<()> {
        let Some((state, theme)) = &self.current else {
            return Ok(());
        };
        if self.pending {
            return Ok(());
        }
        if let Some(last) = self.last_draw
            && let Some(wait) = FRAME_INTERVAL.checked_sub(last.elapsed())
        {
            let ms = wait.as_nanos().div_ceil(1_000_000) as u32;
            if unsafe { SetTimer(self.body.0, FRAME_TIMER, ms, None) } == 0 {
                return Err(io::Error::last_os_error());
            }
            self.pending = true;
            return Ok(());
        }
        let _dpi = PerMonitor::enter()?;
        let (work, scale) = self.body.placement()?;
        self.last_draw = Some(Instant::now());
        let frame = draw(state, *theme, scale)?;
        let bounds = IntRect::from_xywh(0, 0, frame.pixels.width(), frame.pixels.height()).unwrap();
        let origin = POINT {
            x: work.left + (work.right - work.left - bounds.width() as i32) / 2,
            y: work.bottom - bounds.height() as i32 - ((28.0 - draw::PAD) * scale).round() as i32,
        };
        let surface = Surface::new(&frame.pixels)?;
        if frame.stop.is_none() {
            self.stop.hide();
        }
        self.body.present(&surface, origin, bounds)?;
        if let Some(stop) = frame.stop {
            self.stop.present(&surface, origin, stop)?;
        }
        self.presented = true;
        Ok(())
    }
}

// Keep DPI changes local to the bar even when embedded in another UI thread.
struct PerMonitor(DPI_AWARENESS_CONTEXT);

impl PerMonitor {
    fn enter() -> io::Result<Self> {
        let old =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        if old.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(old))
    }
}

impl Drop for PerMonitor {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}

struct Layer(HWND);

impl Layer {
    fn new(owner: HWND, extra: WINDOW_EX_STYLE) -> io::Result<Self> {
        let class_name = to_wide(BAR_WINDOW_CLASS);
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: GetModuleHandleW(null()),
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                lpszClassName: class_name.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(io::Error::last_os_error());
            }
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | extra,
                class_name.as_ptr(),
                w!("Onset"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                owner,
                null_mut(),
                class.hInstance,
                null(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(hwnd))
        }
    }

    fn placement(&self) -> io::Result<(RECT, f32)> {
        unsafe {
            let first = IsWindowVisible(self.0) == 0;
            let anchor = if first { GetForegroundWindow() } else { self.0 };
            let monitor = MonitorFromWindow(anchor, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return Err(io::Error::last_os_error());
            }
            let work = info.rcWork;
            // Query the DPI of our own per-monitor-aware window on the destination display.
            // The foreground app itself can be DPI-unaware.
            if first
                && SetWindowPos(
                    self.0,
                    null_mut(),
                    work.left,
                    work.top,
                    1,
                    1,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let dpi = GetDpiForWindow(self.0);
            if dpi == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok((work, dpi as f32 / 96.0))
        }
    }

    fn present(&self, surface: &Surface, origin: POINT, crop: IntRect) -> io::Result<()> {
        let dst = POINT {
            x: origin.x + crop.x(),
            y: origin.y + crop.y(),
        };
        let src = POINT {
            x: crop.x(),
            y: crop.y(),
        };
        let size = SIZE {
            cx: crop.width() as i32,
            cy: crop.height() as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            if UpdateLayeredWindow(
                self.0,
                null_mut(),
                &dst,
                &size,
                surface.dc,
                &src,
                0,
                &blend,
                ULW_ALPHA,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            if IsWindowVisible(self.0) == 0
                && SetWindowPos(
                    self.0,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn hide(&self) {
        unsafe {
            SetWindowPos(
                self.0,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW,
            );
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            unsafe {
                if IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
                    PostMessageW(hwnd, REFLOW, 0, 0);
                }
            }
            0
        }
        WM_CLOSE => 0,
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}

impl Surface {
    fn new(pixels: &Pixmap) -> io::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: pixels.width() as i32,
                biHeight: -(pixels.height() as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                let err = io::Error::last_os_error();
                DeleteDC(dc);
                return Err(err);
            }
            let previous = SelectObject(dc, bitmap);
            let surface = Self {
                dc,
                bitmap,
                previous,
            };
            if previous.is_null() {
                return Err(io::Error::last_os_error());
            }
            // A top-down 32-bit DIB has no row padding. Preserve premultiplication,
            // swapping only red and blue for UpdateLayeredWindow.
            let dst = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), pixels.pixels().len());
            for (out, p) in dst.iter_mut().zip(pixels.pixels()) {
                *out = [p.blue(), p.green(), p.red(), p.alpha()];
            }
            Ok(surface)
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
