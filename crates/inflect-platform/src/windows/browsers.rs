//! The browsers Windows knows: every one registers itself under `Clients\StartMenuInternet`, which
//! is where Settings gets its list for the default browser.

use crate::windows::front_app_logic::command_exe_name;
use std::collections::HashMap;
use std::ptr;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};

const CLIENTS: &str = r"SOFTWARE\Clients\StartMenuInternet";

/// Whether the exe named `exe_name`, in lower case, is registered as a browser. The registry is
/// read once for every app seen in front, so a browser installed later is found too.
pub fn is_registered(exe_name: &str) -> bool {
    static SEEN: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|err| err.into_inner());
    let seen = seen.get_or_insert_default();
    if let Some(&is_browser) = seen.get(exe_name) {
        return is_browser;
    }
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        seen.extend(registered(root).into_iter().map(|exe| (exe, true)));
    }
    *seen.entry(exe_name.to_owned()).or_insert(false)
}

fn registered(root: HKEY) -> Vec<String> {
    let mut clients: HKEY = ptr::null_mut();
    // SAFETY: Opens a key to read. The path is NUL-terminated and `clients` is valid storage.
    let rc = unsafe { RegOpenKeyExW(root, wide(CLIENTS).as_ptr(), 0, KEY_READ, &mut clients) };
    if rc != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut found = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        // SAFETY: `name` has `length` writable UTF-16 units, and the unused outputs may be null.
        let rc = unsafe {
            RegEnumKeyExW(
                clients,
                index,
                name.as_mut_ptr(),
                &mut length,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if rc != ERROR_SUCCESS {
            break;
        }
        let client = String::from_utf16_lossy(&name[..length as usize]);
        let command = read_default(clients, &format!(r"{client}\shell\open\command"));
        found.extend(command.and_then(|command| command_exe_name(&command)));
    }
    // SAFETY: Opened above and used no more.
    unsafe { RegCloseKey(clients) };
    found
}

/// The unnamed value of `subkey`, as text.
fn read_default(key: HKEY, subkey: &str) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: `text` has `bytes` writable bytes, and the path is NUL-terminated.
    let rc = unsafe {
        RegGetValueW(
            key,
            wide(subkey).as_ptr(),
            ptr::null(),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let text = text.get(..bytes as usize / 2)?;
    (rc == ERROR_SUCCESS).then(|| String::from_utf16_lossy(text))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
