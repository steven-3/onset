//! The icon of the app a dictation went to. History keeps the app's package id, or the name of its
//! executable, so the file is looked for where Windows would look: among the programs that run,
//! the ones that registered themselves, and the system's own.

use super::canvas::Picture;
use crate::process::to_wide;
use std::ffi::c_void;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ptr::{null, null_mut};
use windows::Win32::Foundation::SIZE;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY,
};
use windows::core::HSTRING;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HBITMAP, SelectObject,
};
use windows_sys::Win32::Storage::FileSystem::SearchPathW;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyIcon, DrawIconEx, PrivateExtractIconsW,
};

const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";

/// The icon of `app`, `side` pixels wide, or `None` when Windows does not know it.
pub fn app_icon(app: &str, side: u32) -> Option<Picture> {
    // SAFETY: Readies this thread for the shell. Doing it again changes nothing.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let is_file = app.to_ascii_lowercase().ends_with(".exe") && !app.contains(['\\', '/', ':']);
    let rgba = if is_file {
        let path = running(app)
            .or_else(|| registered(app))
            .or_else(|| on_path(app))?;
        shell_icon(&path, side).or_else(|| file_icon(&path, side))
    } else {
        shell_icon(&format!(r"shell:AppsFolder\{app}"), side)
    }?;
    let mut key = DefaultHasher::new();
    (app, side).hash(&mut key);
    Some(Picture {
        key: key.finish(),
        width: side,
        height: side,
        rgba: rgba.into(),
    })
}

/// Text that Windows wrote, up to its NUL.
fn text(units: &[u16]) -> Option<String> {
    let end = units.iter().position(|&unit| unit == 0)?;
    (end > 0).then(|| String::from_utf16_lossy(&units[..end]))
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: A handle that this file opened.
        unsafe { CloseHandle(self.0) };
    }
}

fn running(exe: &str) -> Option<String> {
    // SAFETY: Walks a snapshot of the processes and asks one of them for its own path.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let snapshot = Handle(snapshot);
        let mut process = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot.0, &mut process);
        while more != 0 {
            if text(&process.szExeFile).is_some_and(|name| name.eq_ignore_ascii_case(exe)) {
                let opened =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process.th32ProcessID);
                if !opened.is_null() {
                    let opened = Handle(opened);
                    let mut path = vec![0u16; 32_768];
                    let mut length = path.len() as u32;
                    if QueryFullProcessImageNameW(opened.0, 0, path.as_mut_ptr(), &mut length) != 0
                    {
                        return text(&path);
                    }
                }
            }
            more = Process32NextW(snapshot.0, &mut process);
        }
        None
    }
}

fn registered(exe: &str) -> Option<String> {
    let key = to_wide(&format!(r"{APP_PATHS}\{exe}"));
    let read = |root: HKEY| {
        let mut path = [0u16; 1024];
        let mut bytes = size_of_val(&path) as u32;
        // SAFETY: Reads a text value into `path`, no more than its size.
        let result = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                null(),
                RRF_RT_REG_SZ,
                null_mut(),
                path.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        (result == ERROR_SUCCESS).then(|| text(&path)).flatten()
    };
    let path = read(HKEY_CURRENT_USER).or_else(|| read(HKEY_LOCAL_MACHINE))?;
    Some(path.trim_matches('"').to_owned())
}

fn on_path(exe: &str) -> Option<String> {
    let mut path = [0u16; 1024];
    // SAFETY: A null folder searches where Windows starts programs from.
    unsafe {
        SearchPathW(
            null(),
            to_wide(exe).as_ptr(),
            null(),
            path.len() as u32,
            path.as_mut_ptr(),
            null_mut(),
        );
    }
    text(&path)
}

/// The icon the Start menu and the taskbar show.
fn shell_icon(item: &str, side: u32) -> Option<Vec<u8>> {
    let size = SIZE {
        cx: side as i32,
        cy: side as i32,
    };
    // SAFETY: The bitmap is ours and given back below.
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(item), None).ok()?;
        let bitmap = item.GetImage(size, SIIGBF_ICONONLY).ok()?;
        let pixels = pixels(bitmap.0, side);
        DeleteObject(bitmap.0);
        pixels
    }
}

fn header(side: u32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side as i32,
            // From the top down.
            biHeight: -(side as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn pixels(bitmap: *mut c_void, side: u32) -> Option<Vec<u8>> {
    let mut info = header(side);
    let mut bgra = vec![0u8; (side * side * 4) as usize];
    // SAFETY: `bgra` has room for `side` rows of `side` pixels, and the bitmap is of that size.
    unsafe {
        let mut about = BITMAP::default();
        let known = GetObjectW(bitmap, size_of::<BITMAP>() as i32, (&raw mut about).cast());
        if known == 0 || about.bmWidth != side as i32 || about.bmHeight.abs() != side as i32 {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            side,
            bgra.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        DeleteDC(dc);
        if rows != side as i32 {
            return None;
        }
    }
    to_rgba(bgra)
}

/// The icon inside a program's file, for a Windows whose shell gives none.
fn file_icon(path: &str, side: u32) -> Option<Vec<u8>> {
    // `PrivateExtractIconsW` takes a path of exactly this many units.
    let mut file = [0u16; 260];
    let units = to_wide(path);
    file.get_mut(..units.len())?.copy_from_slice(&units);
    let size = side as i32;
    // SAFETY: The icon is drawn into a bitmap of its size. All that is made here is given back.
    unsafe {
        let mut icon = null_mut();
        let found = PrivateExtractIconsW(file.as_ptr(), 0, size, size, &mut icon, null_mut(), 1, 0);
        if found != 1 || icon.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bitmap: HBITMAP =
            CreateDIBSection(dc, &header(side), DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut bgra = None;
        if !bitmap.is_null() {
            let before = SelectObject(dc, bitmap);
            if DrawIconEx(dc, 0, 0, icon, size, size, 0, null_mut(), DI_NORMAL) != 0 {
                let bytes = (side * side * 4) as usize;
                bgra = Some(std::slice::from_raw_parts(bits.cast::<u8>(), bytes).to_vec());
            }
            SelectObject(dc, before);
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        DestroyIcon(icon);
        to_rgba(bgra?)
    }
}

/// Swaps blue and red. `None` for a picture with nothing in it.
fn to_rgba(mut pixels: Vec<u8>) -> Option<Vec<u8>> {
    let mut seen = false;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        seen |= pixel[3] != 0;
    }
    seen.then_some(pixels)
}
