use crate::windows::clipboard_logic::{
    CAN_INCLUDE_IN_HISTORY_FORMAT, CAN_UPLOAD_TO_CLOUD_FORMAT, CF_UNICODETEXT, CaptureBudget,
    ClipboardContent, ClipboardRetryPolicy, ClipboardSnapshot, EXCLUDE_FROM_MONITOR_FORMAT,
    EnumeratedFormat, FormatRead, PASTE_GENERATION_FORMAT, REGISTERED_FORMAT_MAX,
    REGISTERED_FORMAT_MIN, WriteOptions, capture_snapshot_with_elapsed, decode_paste_generation,
    decode_utf16_clipboard, encode_paste_generation, encode_utf16_clipboard,
    is_hglobal_clipboard_format, resolve_cached_format_id, trim_captured_format_bytes,
};
use crate::windows::input_logic::{ClipboardLock, ClipboardWriteError};
use inflect_core::{InflectError, Result};
use std::ptr;
use std::sync::atomic::AtomicU32;
use std::thread;
use std::time::Instant;
use windows_sys::Win32::Foundation::{
    ERROR_SUCCESS, GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, SetLastError,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalFlags, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE};

const GMEM_INVALID_HANDLE: u32 = 0x8000;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct MessageWindow {
    hwnd: HWND,
}

impl MessageWindow {
    fn create() -> Result<Self> {
        let class_name = to_wide("STATIC");
        let empty = [0u16; 1];
        // SAFETY: Creating a hidden message-only window (`HWND_MESSAGE`) with built-in `"STATIC"`
        // class never activates a window or moves focus.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                empty.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            // SAFETY: `GetLastError` reads the calling thread's last-error value.
            let err = unsafe { GetLastError() };
            return Err(InflectError::Deliver(format!(
                "failed to create clipboard owner window (win32 error {err})"
            )));
        }
        Ok(Self { hwnd })
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: `self.hwnd` was created on this thread by `MessageWindow::create`.
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

struct OwnedGlobalMem {
    handle: HGLOBAL,
}

impl OwnedGlobalMem {
    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let alloc_len = bytes.len().max(1);
        // SAFETY: `GMEM_MOVEABLE | GMEM_ZEROINIT` allocates a zero-initialized clipboard HGLOBAL.
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, alloc_len) };
        if handle.is_null() {
            let err = unsafe { GetLastError() };
            return Err(InflectError::Deliver(format!(
                "GlobalAlloc failed for clipboard payload ({} bytes, win32 error {err})",
                bytes.len()
            )));
        }
        let guard = Self { handle };
        // SAFETY: `guard.handle` is a valid moveable HGLOBAL.
        let actual_size = unsafe { GlobalSize(guard.handle) };
        if actual_size < bytes.len() {
            return Err(InflectError::Deliver(format!(
                "GlobalSize returned {actual_size} bytes, smaller than requested {}",
                bytes.len()
            )));
        }
        // SAFETY: `guard.handle` is a valid moveable HGLOBAL of `actual_size >= bytes.len()` bytes.
        let dst = unsafe { GlobalLock(guard.handle) } as *mut u8;
        if dst.is_null() {
            let err = unsafe { GetLastError() };
            return Err(InflectError::Deliver(format!(
                "GlobalLock failed for clipboard payload (win32 error {err})"
            )));
        }
        if !bytes.is_empty() {
            // SAFETY: `bytes` and `dst` are non-overlapping and valid for `bytes.len()` bytes.
            unsafe {
                ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
            }
        }
        if actual_size > bytes.len() {
            // SAFETY: Zero any allocator-rounded tail bytes so no uninitialized padding is published.
            unsafe {
                ptr::write_bytes(dst.add(bytes.len()), 0, actual_size - bytes.len());
            }
        }
        // SAFETY: Matches the successful `GlobalLock` above.
        unsafe {
            GlobalUnlock(guard.handle);
        }
        Ok(guard)
    }

    fn as_handle(&self) -> HANDLE {
        self.handle
    }

    fn disarm(&mut self) {
        self.handle = ptr::null_mut();
    }
}

impl Drop for OwnedGlobalMem {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: Ownership was not transferred to `SetClipboardData`, so we own this HGLOBAL.
            unsafe {
                GlobalFree(self.handle);
            }
        }
    }
}

fn cached_format(slot: &AtomicU32, name: &str) -> u32 {
    resolve_cached_format_id(slot, || register_format(name))
}

#[derive(Debug, Clone, Copy)]
struct ExclusionFormats {
    exclude_monitor: u32,
    can_include_history: u32,
    can_upload_cloud: u32,
}

fn exclusion_formats() -> ExclusionFormats {
    static EXCLUDE_MONITOR: AtomicU32 = AtomicU32::new(0);
    static CAN_INCLUDE_HISTORY: AtomicU32 = AtomicU32::new(0);
    static CAN_UPLOAD_CLOUD: AtomicU32 = AtomicU32::new(0);
    ExclusionFormats {
        exclude_monitor: cached_format(&EXCLUDE_MONITOR, EXCLUDE_FROM_MONITOR_FORMAT),
        can_include_history: cached_format(&CAN_INCLUDE_HISTORY, CAN_INCLUDE_IN_HISTORY_FORMAT),
        can_upload_cloud: cached_format(&CAN_UPLOAD_CLOUD, CAN_UPLOAD_TO_CLOUD_FORMAT),
    }
}

pub fn paste_generation_format_id() -> u32 {
    static PASTE_GEN: AtomicU32 = AtomicU32::new(0);
    cached_format(&PASTE_GEN, PASTE_GENERATION_FORMAT)
}

pub fn register_format(name: &str) -> u32 {
    let wide = to_wide(name);
    // SAFETY: `wide` is NUL-terminated UTF-16.
    unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
}

pub fn clipboard_sequence_number() -> u32 {
    // SAFETY: `GetClipboardSequenceNumber` requires no open clipboard and has no preconditions.
    unsafe { GetClipboardSequenceNumber() }
}

pub struct ClipboardGuard {
    _window: MessageWindow,
}

impl ClipboardGuard {
    pub fn open() -> Result<Self> {
        Self::open_with_policy(ClipboardRetryPolicy::default())
    }

    pub fn open_with_policy(policy: ClipboardRetryPolicy) -> Result<Self> {
        let window = MessageWindow::create()?;
        let started = Instant::now();
        let mut failed_attempts = 0u32;

        loop {
            // SAFETY: `window.hwnd` is a valid message-only window owned by this thread.
            if unsafe { OpenClipboard(window.hwnd) } != 0 {
                return Ok(Self { _window: window });
            }
            let last_err = unsafe { GetLastError() };
            failed_attempts = failed_attempts.saturating_add(1);
            let elapsed = started.elapsed();
            let Some(delay) = policy.next_delay(failed_attempts, elapsed) else {
                return Err(InflectError::Deliver(format!(
                    "clipboard is busy; timed out after {}ms (win32 error {last_err})",
                    elapsed.as_millis()
                )));
            };
            if !delay.is_zero() {
                thread::sleep(delay);
            }
        }
    }

    pub fn enumerate_formats(&self) -> Result<Vec<EnumeratedFormat>> {
        let mut out = Vec::new();
        let mut fmt = 0u32;
        loop {
            // SAFETY: Reset last-error so a 0 return distinguishes end-of-enumeration
            // (`ERROR_SUCCESS`) from an `EnumClipboardFormats` failure.
            unsafe {
                SetLastError(ERROR_SUCCESS);
            }
            // SAFETY: Clipboard is currently open on this thread.
            fmt = unsafe { EnumClipboardFormats(fmt) };
            if fmt == 0 {
                let err = unsafe { GetLastError() };
                if err != ERROR_SUCCESS {
                    return Err(InflectError::Deliver(format!(
                        "EnumClipboardFormats failed (win32 error {err})"
                    )));
                }
                break;
            }
            let name = if (REGISTERED_FORMAT_MIN..=REGISTERED_FORMAT_MAX).contains(&fmt) {
                read_format_name(fmt)
            } else {
                None
            };
            out.push(EnumeratedFormat { id: fmt, name });
        }
        Ok(out)
    }

    pub fn capture_snapshot_with_budget(&self, budget: CaptureBudget) -> ClipboardSnapshot {
        let capture_started = Instant::now();
        let Ok(enumerated) = self.enumerate_formats() else {
            return ClipboardSnapshot::uncaptured();
        };
        let initial_elapsed = capture_started.elapsed();
        capture_snapshot_with_elapsed(&enumerated, initial_elapsed, budget, |fmt| {
            let started = Instant::now();
            // SAFETY: Clipboard is open on this thread; `fmt.id` was vetted by `plan_snapshot_formats`
            // as an HGLOBAL-capable format. Do not free the returned handle (owned by the clipboard).
            let handle = unsafe { GetClipboardData(fmt.id) };
            if handle.is_null() {
                return FormatRead::Unavailable {
                    elapsed: started.elapsed(),
                };
            }
            // SAFETY: `GlobalFlags` rejects non-HGLOBAL handles with `GMEM_INVALID_HANDLE` before
            // we call `GlobalSize` or `GlobalLock`.
            if unsafe { GlobalFlags(handle) } == GMEM_INVALID_HANDLE {
                return FormatRead::Unavailable {
                    elapsed: started.elapsed(),
                };
            }
            // SAFETY: `handle` is a validated clipboard HGLOBAL while the clipboard remains open.
            let size = unsafe { GlobalSize(handle) };
            if size == 0 {
                return FormatRead::Data {
                    data: Vec::new(),
                    elapsed: started.elapsed(),
                };
            }
            if size > budget.max_format_bytes {
                return FormatRead::TooLarge {
                    elapsed: started.elapsed(),
                };
            }
            let Some(raw) = copy_locked_hglobal(handle, size) else {
                return FormatRead::Unavailable {
                    elapsed: started.elapsed(),
                };
            };
            let data = trim_captured_format_bytes(fmt.id, raw);
            FormatRead::Data {
                data,
                elapsed: started.elapsed(),
            }
        })
    }

    pub fn read_text(&self) -> Option<String> {
        let bytes = self.read_format_bytes(CF_UNICODETEXT)?;
        Some(decode_utf16_clipboard(&bytes))
    }

    pub fn read_format_bytes(&self, format_id: u32) -> Option<Vec<u8>> {
        if !is_hglobal_clipboard_format(format_id) {
            return None;
        }
        // SAFETY: Clipboard is open on this thread and `format_id` is vetted as HGLOBAL-compatible.
        let handle = unsafe { GetClipboardData(format_id) };
        if handle.is_null() {
            return None;
        }
        if unsafe { GlobalFlags(handle) } == GMEM_INVALID_HANDLE {
            return None;
        }
        let size = unsafe { GlobalSize(handle) };
        if size == 0 {
            return Some(Vec::new());
        }
        copy_locked_hglobal(handle, size)
    }

    pub fn has_format(&self, format_id: u32) -> bool {
        if format_id == 0 {
            return false;
        }
        self.enumerate_formats()
            .is_ok_and(|formats| formats.iter().any(|f| f.id == format_id))
    }

    pub fn content(&self) -> ClipboardContent {
        // No program registers format 0, so a mark that could not be registered is never found.
        let mark = self.read_format_bytes(paste_generation_format_id());
        match mark.and_then(|bytes| decode_paste_generation(&bytes, std::process::id())) {
            Some(generation) => ClipboardContent::Paste(generation),
            None if self.enumerate_formats().is_ok_and(|all| all.is_empty()) => {
                ClipboardContent::Empty
            }
            None => ClipboardContent::Other,
        }
    }

    fn place_global_mem(&self, format_id: u32, mut mem: OwnedGlobalMem) -> Result<()> {
        if format_id == 0 {
            return Err(InflectError::Deliver(
                "invalid clipboard format 0".to_owned(),
            ));
        }
        // SAFETY: Clipboard is open on this thread and `mem` holds a valid unlocked HGLOBAL.
        let placed = unsafe { SetClipboardData(format_id, mem.as_handle()) };
        if placed.is_null() {
            let err = unsafe { GetLastError() };
            return Err(InflectError::Deliver(format!(
                "SetClipboardData failed for format {format_id:#x} (win32 error {err})"
            )));
        }
        mem.disarm();
        Ok(())
    }

    pub fn set_format_bytes(&self, format_id: u32, bytes: &[u8]) -> Result<()> {
        if !is_hglobal_clipboard_format(format_id) {
            return Err(InflectError::Deliver(format!(
                "clipboard format {format_id:#x} is not backed by HGLOBAL memory"
            )));
        }
        let mem = OwnedGlobalMem::from_bytes(bytes)?;
        self.place_global_mem(format_id, mem)
    }

    pub fn empty(&self) -> Result<()> {
        // SAFETY: Clipboard is open on this thread with a valid owner window.
        if unsafe { EmptyClipboard() } == 0 {
            let err = unsafe { GetLastError() };
            return Err(InflectError::Deliver(format!(
                "EmptyClipboard failed (win32 error {err})"
            )));
        }
        Ok(())
    }

    fn prepare_exclusion_payloads() -> Result<Vec<(u32, OwnedGlobalMem)>> {
        let fmts = exclusion_formats();
        let mut payloads = Vec::with_capacity(3);
        if fmts.exclude_monitor != 0 {
            payloads.push((
                fmts.exclude_monitor,
                OwnedGlobalMem::from_bytes(&1u32.to_ne_bytes())?,
            ));
        }
        if fmts.can_include_history != 0 {
            payloads.push((
                fmts.can_include_history,
                OwnedGlobalMem::from_bytes(&0u32.to_ne_bytes())?,
            ));
        }
        if fmts.can_upload_cloud != 0 {
            payloads.push((
                fmts.can_upload_cloud,
                OwnedGlobalMem::from_bytes(&0u32.to_ne_bytes())?,
            ));
        }
        Ok(payloads)
    }
}

impl ClipboardLock for ClipboardGuard {
    fn sequence_number(&self) -> u32 {
        clipboard_sequence_number()
    }

    fn content(&self) -> ClipboardContent {
        ClipboardGuard::content(self)
    }

    fn capture_snapshot(&self) -> ClipboardSnapshot {
        self.capture_snapshot_with_budget(CaptureBudget::default())
    }

    fn write_text(
        &self,
        text: &str,
        opts: WriteOptions,
    ) -> std::result::Result<u32, ClipboardWriteError> {
        let utf16 = encode_utf16_clipboard(text).map_err(ClipboardWriteError::BeforeEmpty)?;
        let text_mem =
            OwnedGlobalMem::from_bytes(&utf16).map_err(ClipboardWriteError::BeforeEmpty)?;

        let gen_payload = if let Some(generation) = opts.paste_generation {
            let fmt_id = paste_generation_format_id();
            if fmt_id == 0 {
                return Err(ClipboardWriteError::BeforeEmpty(InflectError::Deliver(
                    "RegisterClipboardFormatW failed for paste generation format".to_owned(),
                )));
            }
            let bytes = encode_paste_generation(std::process::id(), generation);
            let mem =
                OwnedGlobalMem::from_bytes(&bytes).map_err(ClipboardWriteError::BeforeEmpty)?;
            Some((fmt_id, mem))
        } else {
            None
        };

        let excl_payloads = if opts.exclude_from_history {
            Self::prepare_exclusion_payloads().map_err(ClipboardWriteError::BeforeEmpty)?
        } else {
            Vec::new()
        };

        self.empty().map_err(ClipboardWriteError::BeforeEmpty)?;
        self.place_global_mem(CF_UNICODETEXT, text_mem)
            .map_err(ClipboardWriteError::AfterEmpty)?;
        if let Some((fmt_id, mem)) = gen_payload {
            self.place_global_mem(fmt_id, mem)
                .map_err(ClipboardWriteError::AfterEmpty)?;
        }
        for (fmt_id, mem) in excl_payloads {
            let _ = self.place_global_mem(fmt_id, mem);
        }
        Ok(clipboard_sequence_number())
    }

    fn restore_snapshot(&self, snapshot: &ClipboardSnapshot) -> Result<()> {
        if !snapshot.should_restore() {
            return Ok(());
        }
        if snapshot.is_empty() {
            self.empty()?;
            return Ok(());
        }

        let mut prepared = Vec::with_capacity(snapshot.formats.len());
        for fmt in &snapshot.formats {
            if !is_hglobal_clipboard_format(fmt.id) {
                continue;
            }
            if let Ok(mem) = OwnedGlobalMem::from_bytes(&fmt.data) {
                prepared.push((fmt.id, mem));
            }
        }
        if prepared.is_empty() {
            return Err(InflectError::Deliver(
                "failed to allocate any clipboard format for restore".to_owned(),
            ));
        }
        let excl_payloads = Self::prepare_exclusion_payloads().unwrap_or_default();

        self.empty()?;
        let mut written = 0usize;
        let mut last_err = None;
        for (fmt_id, mem) in prepared {
            match self.place_global_mem(fmt_id, mem) {
                Ok(()) => written += 1,
                Err(err) => last_err = Some(err),
            }
        }
        if written == 0 {
            return Err(last_err.unwrap_or_else(|| {
                InflectError::Deliver("failed to restore any clipboard format".to_owned())
            }));
        }
        for (fmt_id, mem) in excl_payloads {
            let _ = self.place_global_mem(fmt_id, mem);
        }
        Ok(())
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: `ClipboardGuard` owns the open clipboard lock; runs before `_window` drops.
        unsafe {
            CloseClipboard();
        }
    }
}

fn copy_locked_hglobal(handle: HGLOBAL, size: usize) -> Option<Vec<u8>> {
    // SAFETY: Locking a validated clipboard HGLOBAL for read-only copy.
    let src = unsafe { GlobalLock(handle) } as *const u8;
    if src.is_null() {
        return None;
    }
    let mut out = vec![0u8; size];
    if size > 0 {
        // SAFETY: `src` is locked and valid for `size` bytes, non-overlapping with `out`.
        unsafe {
            ptr::copy_nonoverlapping(src, out.as_mut_ptr(), size);
        }
    }
    // SAFETY: Matches `GlobalLock` above.
    unsafe {
        GlobalUnlock(handle);
    }
    Some(out)
}

fn read_format_name(format_id: u32) -> Option<String> {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is valid writable UTF-16 storage of `buf.len()` code units.
    let len = unsafe { GetClipboardFormatNameW(format_id, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

pub fn read_clipboard_text() -> Result<Option<String>> {
    let guard = ClipboardGuard::open()?;
    Ok(guard.read_text())
}

pub fn write_clipboard_text(text: &str, exclude_from_history: bool) -> Result<u32> {
    let guard = ClipboardGuard::open()?;
    guard
        .write_text(
            text,
            WriteOptions {
                exclude_from_history,
                paste_generation: None,
            },
        )
        .map_err(ClipboardWriteError::into_error)
}

pub fn capture_clipboard_snapshot() -> Result<ClipboardSnapshot> {
    let guard = ClipboardGuard::open()?;
    Ok(guard.capture_snapshot())
}

pub fn restore_clipboard_snapshot(snapshot: &ClipboardSnapshot) -> Result<()> {
    let guard = ClipboardGuard::open()?;
    guard.restore_snapshot(snapshot)
}
