use crate::windows::browsers;
use crate::windows::cursor;
use crate::windows::cursor_logic::CURSOR_BUDGET;
use crate::windows::front_app_logic::{
    ChildWindowCandidate, FileDescriptionCache, build_app_context, executable_filename,
    file_description_subblocks, is_application_frame_host, is_win32_password_edit,
    parse_translation_table, select_hosted_child_pid, should_read_window_title,
};
use inflect_core::{AppContext, Result, WebPage};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr;
use std::slice;
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, GetLastError, HANDLE, HWND, LPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GUITHREADINFO, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetClassNameW,
    GetForegroundWindow, GetGUIThreadInfo, GetWindow, GetWindowLongW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
};

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Owned process handle from `OpenProcess`.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `front_app_current`, and the character right before the cursor in the focused field.
pub fn front_app_current_and_char_before_cursor() -> Result<(Option<AppContext>, Option<char>)> {
    let app = front_app_current()?;
    let before = app
        .as_ref()
        .filter(|app| !app.is_secure_field)
        .and_then(|_| cursor::char_before_cursor(CURSOR_BUDGET));
    Ok((app, before))
}

/// The thread and the process of the window in front.
pub(crate) fn foreground_thread_and_pid() -> Option<(u32, u32)> {
    let mut pid = 0u32;
    // SAFETY: Passive queries; a null or stale window gives 0. `pid` is valid writable storage.
    let thread_id = unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    (pid != 0).then_some((thread_id, pid))
}

pub fn front_app_current() -> Result<Option<AppContext>> {
    // The engine looks once while the first dictation is spoken. The field is read after it.
    cursor::warm();

    // SAFETY: Passive query for the current foreground window.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return Ok(None);
    }

    let mut fg_pid = 0u32;
    // SAFETY: `fg_pid` is valid writable storage.
    let fg_thread_id = unsafe { GetWindowThreadProcessId(hwnd, &mut fg_pid) };
    if fg_pid == 0 {
        return Ok(None);
    }

    let is_secure_field = is_focused_control_password(fg_thread_id);
    // SAFETY: Passive query for this process's own ID.
    let current_pid = unsafe { GetCurrentProcessId() };
    let window_title = if should_read_window_title(is_secure_field, fg_pid, current_pid) {
        read_window_title(hwnd)
    } else {
        None
    };

    Ok(app_of_window(hwnd, fg_pid).and_then(|app| {
        let context = build_app_context(
            &app.exe_path,
            cached_file_description(&app.exe_path).as_deref(),
            app.aumid.as_deref(),
            window_title.as_deref(),
            is_secure_field,
        )?;
        // The address is not read here, so the title says which page it is.
        let in_browser = !is_secure_field
            && executable_filename(&app.exe_path)
                .is_some_and(|exe| browsers::is_registered(&exe.to_ascii_lowercase()));
        Some(AppContext {
            page: in_browser.then_some(WebPage {
                in_browser,
                hosts: None,
            }),
            ..context
        })
    }))
}

/// The apps with a window on the taskbar, each once and by name, without this one. Their
/// window titles are not read.
pub fn open_apps() -> Vec<AppContext> {
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: `enum_window_proc` borrows `windows` only while `EnumWindows` runs.
    unsafe {
        EnumWindows(Some(enum_window_proc), ptr::addr_of_mut!(windows) as LPARAM);
    }
    // SAFETY: Passive query for this process's own ID.
    let own_pid = unsafe { GetCurrentProcessId() };
    let mut apps: Vec<AppContext> = Vec::new();
    for hwnd in windows {
        let mut pid = 0u32;
        // SAFETY: `pid` is valid writable storage.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == 0 || pid == own_pid || !is_on_taskbar(hwnd) {
            continue;
        }
        let found = app_of_window(hwnd, pid).and_then(|app| {
            build_app_context(
                &app.exe_path,
                cached_file_description(&app.exe_path).as_deref(),
                app.aumid.as_deref(),
                None,
                false,
            )
        });
        if let Some(app) = found
            && app.bundle_id.is_some()
            && !apps.iter().any(|known| known.bundle_id == app.bundle_id)
        {
            apps.push(app);
        }
    }
    apps.sort_by_key(|app| app.app_name.to_lowercase());
    apps
}

/// The names of the app in front and of the apps with a window on the taskbar.
pub fn front_app_names() -> Vec<String> {
    let front = front_app_current().ok().flatten();
    let mut names: Vec<String> = Vec::new();
    for app in front.into_iter().chain(open_apps()) {
        if !names.contains(&app.app_name) {
            names.push(app.app_name);
        }
    }
    names
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: `lparam` points to the `Vec<HWND>` owned by `open_apps`.
    let windows = unsafe { &mut *(lparam as *mut Vec<HWND>) };
    windows.push(hwnd);
    1
}

fn is_on_taskbar(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: Passive queries about a window of another process. The length of a title of
    // another process is read without a message to it.
    unsafe {
        // Windows keeps the window of a suspended Store app and does not show it.
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            ptr::addr_of_mut!(cloaked).cast::<c_void>(),
            size_of::<u32>() as u32,
        );
        IsWindowVisible(hwnd) != 0
            && cloaked == 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
            && GetWindowTextLengthW(hwnd) > 0
    }
}

struct WindowApp {
    exe_path: String,
    aumid: Option<String>,
}

fn app_of_window(hwnd: HWND, pid: u32) -> Option<WindowApp> {
    let (mut process_handle, mut exe_path) = open_and_query_exe(pid)?;
    if is_application_frame_host(&exe_path) {
        let children = enumerate_child_windows(hwnd);
        if let Some(child_pid) = select_hosted_child_pid(pid, &children)
            && let Some(resolved) = open_and_query_exe(child_pid)
        {
            process_handle = resolved.0;
            exe_path = resolved.1;
        }
    }
    let aumid = query_aumid(process_handle.0);
    Some(WindowApp { exe_path, aumid })
}

pub(crate) fn is_focused_control_password(thread_id: u32) -> bool {
    FocusedControl::of_thread(thread_id)
        .is_some_and(|control| is_win32_password_edit(&control.class_name, control.style))
}

/// The window with the keyboard focus. Many apps draw their fields themselves, and this is then
/// the window around them.
pub(crate) struct FocusedControl {
    pub(crate) hwnd: HWND,
    pub(crate) class_name: String,
    pub(crate) style: u32,
}

impl FocusedControl {
    pub(crate) fn of_thread(thread_id: u32) -> Option<Self> {
        // With 0 Windows would answer for whichever thread is in front.
        if thread_id == 0 {
            return None;
        }
        // SAFETY: `GUITHREADINFO` is a plain Win32 POD struct; `cbSize` must be initialized before call.
        let mut info: GUITHREADINFO = unsafe { zeroed() };
        info.cbSize = size_of::<GUITHREADINFO>() as u32;
        // SAFETY: Passive read-only query of GUI thread focus without attaching threads or COM.
        if unsafe { GetGUIThreadInfo(thread_id, &mut info) } == 0 || info.hwndFocus.is_null() {
            return None;
        }
        let mut class_buf = [0u16; 128];
        // SAFETY: `class_buf` has `class_buf.len()` writable UTF-16 elements.
        let class_len = unsafe {
            GetClassNameW(
                info.hwndFocus,
                class_buf.as_mut_ptr(),
                class_buf.len() as i32,
            )
        };
        if class_len <= 0 {
            return None;
        }
        Some(Self {
            hwnd: info.hwndFocus,
            class_name: String::from_utf16_lossy(&class_buf[..class_len as usize]),
            // SAFETY: Passive read of control window style bits.
            style: unsafe { GetWindowLongW(info.hwndFocus, GWL_STYLE) } as u32,
        })
    }
}

fn cached_file_description(exe_path: &str) -> Option<String> {
    static CACHE: OnceLock<Mutex<FileDescriptionCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(FileDescriptionCache::default()));
    if let Some(hit) = cache
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .get(exe_path)
    {
        return hit;
    }
    let loaded = read_file_description(exe_path);
    cache
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .insert(exe_path, loaded.clone());
    loaded
}

fn open_and_query_exe(pid: u32) -> Option<(OwnedHandle, String)> {
    // SAFETY: Opening process strictly for limited read-only queries.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    let handle = OwnedHandle(raw);
    let exe_path = query_full_process_image_name(handle.0)?;
    Some((handle, exe_path))
}

pub(crate) fn query_full_process_image_name(handle: HANDLE) -> Option<String> {
    let mut capacity = 512usize;
    while capacity <= 32_768 {
        let mut buf = vec![0u16; capacity];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` is valid writable UTF-16 storage of `len` elements.
        let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
        if ok != 0 {
            return Some(String::from_utf16_lossy(&buf[..len as usize]));
        }
        if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
        capacity *= 2;
    }
    None
}

type GetApplicationUserModelIdFn = unsafe extern "system" fn(HANDLE, *mut u32, *mut u16) -> u32;

/// Looks `GetApplicationUserModelId` up at run time. Wine does not export it, and a direct
/// import would abort the whole process on the first call. Without it the front app simply has
/// no package identity.
fn application_user_model_id_fn() -> Option<GetApplicationUserModelIdFn> {
    static LOOKUP: std::sync::OnceLock<Option<GetApplicationUserModelIdFn>> =
        std::sync::OnceLock::new();
    *LOOKUP.get_or_init(|| {
        let module: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
        // SAFETY: `module` is NUL-terminated. kernel32 is loaded in every Win32 process, so the
        // handle stays valid for the life of the process.
        let kernel32 = unsafe { GetModuleHandleW(module.as_ptr()) };
        if kernel32.is_null() {
            return None;
        }
        // SAFETY: `kernel32` is a live module handle and the name is a NUL-terminated ANSI string.
        let proc = unsafe { GetProcAddress(kernel32, c"GetApplicationUserModelId".as_ptr().cast()) }?;
        // SAFETY: The documented signature of `GetApplicationUserModelId` is
        // `LONG (HANDLE, UINT32*, PWSTR)` with the system calling convention.
        Some(unsafe {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, GetApplicationUserModelIdFn>(
                proc,
            )
        })
    })
}

fn query_aumid(handle: HANDLE) -> Option<String> {
    let get_aumid = application_user_model_id_fn()?;
    let mut len = 0u32;
    // SAFETY: Sizing query with null buffer per `GetApplicationUserModelId` contract.
    let rc = unsafe { get_aumid(handle, &mut len, ptr::null_mut()) };
    if rc != ERROR_INSUFFICIENT_BUFFER || len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` has `len` UTF-16 code units including NUL terminator.
    let rc = unsafe { get_aumid(handle, &mut len, buf.as_mut_ptr()) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let trimmed_len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..trimmed_len]))
}

fn read_window_title(hwnd: HWND) -> Option<String> {
    // SAFETY: Caller only invokes this for windows of other processes, where
    // `GetWindowTextLengthW` and `GetWindowTextW` read internal window text without sending
    // `WM_GETTEXT` across processes.
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize + 1];
    // SAFETY: `buf` holds `len + 1` UTF-16 units.
    let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if copied <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..copied as usize]))
}

fn enumerate_child_windows(parent: HWND) -> Vec<ChildWindowCandidate> {
    let mut children = Vec::new();
    // SAFETY: `enum_child_proc` only borrows `children` synchronously during `EnumChildWindows`.
    unsafe {
        EnumChildWindows(
            parent,
            Some(enum_child_proc),
            ptr::addr_of_mut!(children) as LPARAM,
        );
    }
    children
}

unsafe extern "system" fn enum_child_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    if lparam == 0 {
        return 0;
    }
    // SAFETY: `lparam` points to the `Vec<ChildWindowCandidate>` owned by `enumerate_child_windows`.
    let children = unsafe { &mut *(lparam as *mut Vec<ChildWindowCandidate>) };
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    let mut class_buf = [0u16; 128];
    let class_len = unsafe { GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32) };
    let class_name = if class_len > 0 {
        String::from_utf16_lossy(&class_buf[..class_len as usize])
    } else {
        String::new()
    };
    children.push(ChildWindowCandidate { pid, class_name });
    1
}

fn read_file_description(exe_path: &str) -> Option<String> {
    let path_w = to_wide(exe_path);
    let mut dummy = 0u32;
    // SAFETY: `path_w` is NUL-terminated UTF-16.
    let size = unsafe { GetFileVersionInfoSizeW(path_w.as_ptr(), &mut dummy) };
    if size == 0 {
        return None;
    }
    let mut block = vec![0u8; size as usize];
    // SAFETY: `block` has `size` writable bytes.
    let ok = unsafe {
        GetFileVersionInfoW(
            path_w.as_ptr(),
            0,
            size,
            block.as_mut_ptr().cast::<c_void>(),
        )
    };
    if ok == 0 {
        return None;
    }

    let translations = query_version_translations(&block);
    for subblock in file_description_subblocks(&translations) {
        if let Some(desc) = query_version_string(&block, &subblock)
            && !desc.trim().is_empty()
        {
            return Some(desc);
        }
    }
    None
}

fn query_version_translations(block: &[u8]) -> Vec<(u16, u16)> {
    let subblock = to_wide(r"\VarFileInfo\Translation");
    let mut ptr_out: *mut c_void = ptr::null_mut();
    let mut byte_len = 0u32;
    // SAFETY: `block` is a valid `VS_VERSIONINFO` buffer filled by `GetFileVersionInfoW`.
    let ok = unsafe {
        VerQueryValueW(
            block.as_ptr().cast::<c_void>(),
            subblock.as_ptr(),
            &mut ptr_out,
            &mut byte_len,
        )
    };
    if ok == 0 || ptr_out.is_null() || byte_len == 0 {
        return Vec::new();
    }
    // SAFETY: `ptr_out` points into `block` and is valid for `byte_len` bytes.
    let bytes = unsafe { slice::from_raw_parts(ptr_out.cast::<u8>(), byte_len as usize) };
    parse_translation_table(bytes)
}

fn query_version_string(block: &[u8], subblock: &str) -> Option<String> {
    let subblock_w = to_wide(subblock);
    let mut ptr_out: *mut c_void = ptr::null_mut();
    let mut char_len = 0u32;
    // SAFETY: `block` is a valid `VS_VERSIONINFO` buffer; `VerQueryValueW` returns UTF-16 char count.
    let ok = unsafe {
        VerQueryValueW(
            block.as_ptr().cast::<c_void>(),
            subblock_w.as_ptr(),
            &mut ptr_out,
            &mut char_len,
        )
    };
    if ok == 0 || ptr_out.is_null() || char_len == 0 {
        return None;
    }
    // SAFETY: `ptr_out` points to `char_len` UTF-16 code units inside `block`.
    let units = unsafe { slice::from_raw_parts(ptr_out.cast::<u16>(), char_len as usize) };
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    Some(String::from_utf16_lossy(&units[..end]))
}
