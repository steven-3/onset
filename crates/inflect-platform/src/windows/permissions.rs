use crate::windows::permissions_logic::{
    APP_PRIVACY_POLICY_SUBKEY, CONSENT_STORE_MIC_NONPACKAGED_SUBKEY, CONSENT_STORE_MIC_SUBKEY,
    CONSENT_VALUE_NAME, MicrophoneRegistrySnapshot, MicrophoneSwitch,
    POLICY_LET_APPS_ACCESS_MIC_VALUE, RegistryDwordRead, RegistryStringRead, microphone_switch_off,
    permission_state_for_kind, settings_url, shell_execute_succeeded,
};
use inflect_core::{InflectError, PermissionKind, PermissionState, Result};
use std::ptr;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_EXPAND_SZ, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

struct OwnedRegKey(HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Valid registry key handle returned by `RegOpenKeyExW`.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn permissions_check(kind: PermissionKind) -> PermissionState {
    permission_state_for_kind(kind, read_microphone_registry_snapshot)
}

/// The switch in Windows' settings that keeps the microphone from Onset now.
pub fn microphone_switch() -> Option<MicrophoneSwitch> {
    microphone_switch_off(&read_microphone_registry_snapshot())
}

pub fn permissions_request(kind: PermissionKind) -> Result<PermissionState> {
    Ok(permissions_check(kind))
}

pub fn permissions_open_settings(kind: PermissionKind) -> Result<()> {
    let Some(uri) = settings_url(kind) else {
        return Err(InflectError::Io(format!(
            "Windows does not have a permission settings page for {kind}"
        )));
    };
    let verb = to_wide("open");
    let target = to_wide(uri);
    // SAFETY: `verb` and `target` are NUL-terminated UTF-16 strings; `ShellExecuteW` opens the
    // Windows Settings URI without blocking.
    let rc = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if shell_execute_succeeded(rc) {
        Ok(())
    } else {
        Err(InflectError::Io(format!(
            "failed to open Windows Settings for {kind} ({uri}, ShellExecuteW code {rc})"
        )))
    }
}

fn read_microphone_registry_snapshot() -> MicrophoneRegistrySnapshot {
    MicrophoneRegistrySnapshot {
        policy_let_apps_access_mic: read_reg_dword(
            HKEY_LOCAL_MACHINE,
            APP_PRIVACY_POLICY_SUBKEY,
            POLICY_LET_APPS_ACCESS_MIC_VALUE,
        ),
        machine_consent: read_reg_string(
            HKEY_LOCAL_MACHINE,
            CONSENT_STORE_MIC_SUBKEY,
            CONSENT_VALUE_NAME,
        ),
        user_consent: read_reg_string(
            HKEY_CURRENT_USER,
            CONSENT_STORE_MIC_SUBKEY,
            CONSENT_VALUE_NAME,
        ),
        desktop_consent: read_reg_string(
            HKEY_CURRENT_USER,
            CONSENT_STORE_MIC_NONPACKAGED_SUBKEY,
            CONSENT_VALUE_NAME,
        ),
    }
}

fn open_reg_key(root: HKEY, subkey: &str) -> std::result::Result<OwnedRegKey, bool> {
    let subkey_w = to_wide(subkey);
    let mut hkey: HKEY = ptr::null_mut();
    // SAFETY: Opening read-only registry subkey.
    let rc = unsafe { RegOpenKeyExW(root, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    match rc {
        ERROR_SUCCESS => Ok(OwnedRegKey(hkey)),
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Err(true),
        _ => Err(false),
    }
}

fn read_reg_string(root: HKEY, subkey: &str, value_name: &str) -> RegistryStringRead {
    let key = match open_reg_key(root, subkey) {
        Ok(k) => k,
        Err(true) => return RegistryStringRead::Missing,
        Err(false) => return RegistryStringRead::Error,
    };

    let name_w = to_wide(value_name);
    let mut value_type: REG_VALUE_TYPE = 0;
    let mut byte_len: u32 = 0;
    // SAFETY: Querying size and type of registry string value.
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name_w.as_ptr(),
            ptr::null(),
            &mut value_type,
            ptr::null_mut(),
            &mut byte_len,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND || rc == ERROR_PATH_NOT_FOUND {
        return RegistryStringRead::Missing;
    }
    if rc != ERROR_SUCCESS || (value_type != REG_SZ && value_type != REG_EXPAND_SZ) {
        return RegistryStringRead::Error;
    }
    if byte_len == 0 {
        return RegistryStringRead::Present(String::new());
    }

    let mut bytes = vec![0u8; byte_len as usize];
    // SAFETY: `bytes` has `byte_len` writable bytes.
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name_w.as_ptr(),
            ptr::null(),
            &mut value_type,
            bytes.as_mut_ptr(),
            &mut byte_len,
        )
    };
    if rc != ERROR_SUCCESS {
        return RegistryStringRead::Error;
    }
    bytes.truncate(byte_len as usize);
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for &[lo, hi] in bytes.as_chunks::<2>().0 {
        let unit = u16::from_le_bytes([lo, hi]);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    RegistryStringRead::Present(String::from_utf16_lossy(&units))
}

fn read_reg_dword(root: HKEY, subkey: &str, value_name: &str) -> RegistryDwordRead {
    let key = match open_reg_key(root, subkey) {
        Ok(k) => k,
        Err(true) => return RegistryDwordRead::Missing,
        Err(false) => return RegistryDwordRead::Error,
    };

    let name_w = to_wide(value_name);
    let mut value_type: REG_VALUE_TYPE = 0;
    let mut raw = [0u8; 4];
    let mut byte_len = raw.len() as u32;
    // SAFETY: Reading up to 4 bytes into `raw`.
    let rc = unsafe {
        RegQueryValueExW(
            key.0,
            name_w.as_ptr(),
            ptr::null(),
            &mut value_type,
            raw.as_mut_ptr(),
            &mut byte_len,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND || rc == ERROR_PATH_NOT_FOUND {
        return RegistryDwordRead::Missing;
    }
    if rc != ERROR_SUCCESS || value_type != REG_DWORD || byte_len != 4 {
        return RegistryDwordRead::Error;
    }
    RegistryDwordRead::Present(u32::from_ne_bytes(raw))
}
