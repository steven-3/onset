//! The Run value that starts Onset when the user signs in. Every call here is under
//! `HKEY_CURRENT_USER`, writes only the Run key, and only reads Windows' StartupApproved switch.

use crate::process::{OwnedRegKey, to_wide};
use crate::tray_model::{
    RUN_SUBKEY, RUN_VALUE_NAME, RegValue, STARTUP_APPROVED_RUN_SUBKEY, SignInRegistry,
};
use std::io;
use std::ptr;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCreateKeyExW, RegDeleteKeyValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

/// One value name in the current user's Run key, with its StartupApproved entry.
pub struct CurrentUserRunValue {
    name: Vec<u16>,
}

impl CurrentUserRunValue {
    /// The value setup writes.
    pub fn onset() -> Self {
        Self::named(RUN_VALUE_NAME)
    }

    fn named(name: &str) -> Self {
        Self {
            name: to_wide(name),
        }
    }
}

/// The full path of the running `Onset.exe`, or `None` when Windows cannot say or it is not
/// Unicode text.
pub fn this_exe_path() -> Option<String> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.into_os_string().into_string().ok())
}

fn win32_result(rc: WIN32_ERROR) -> io::Result<()> {
    if rc == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(rc as i32))
    }
}

fn read_value(subkey: &str, name: &[u16]) -> io::Result<Option<RegValue>> {
    let subkey = to_wide(subkey);
    let mut hkey: HKEY = ptr::null_mut();
    // SAFETY: Read-only open of a key under `HKEY_CURRENT_USER`; `subkey` is NUL-terminated.
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    win32_result(rc)?;
    let key = OwnedRegKey(hkey);

    // The first call asks for the size. The value can grow before the second, so try a few times.
    let mut data: Vec<u8> = Vec::new();
    for _ in 0..4 {
        let mut kind = 0;
        let mut len = u32::try_from(data.len()).unwrap_or(u32::MAX);
        let buffer = if data.is_empty() {
            ptr::null_mut()
        } else {
            data.as_mut_ptr()
        };
        // SAFETY: `name` is NUL-terminated and `buffer` is null or holds `len` writable bytes.
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                buffer,
                &mut len,
            )
        };
        let len = len as usize;
        match rc {
            ERROR_FILE_NOT_FOUND => return Ok(None),
            ERROR_SUCCESS if buffer.is_null() && len > 0 => data.resize(len, 0),
            ERROR_SUCCESS => {
                data.truncate(len);
                return Ok(Some(RegValue { kind, data }));
            }
            ERROR_MORE_DATA => data.resize(len.max(data.len() + 2), 0),
            other => return Err(io::Error::from_raw_os_error(other as i32)),
        }
    }
    Err(io::Error::other("the registry value kept changing size"))
}

impl SignInRegistry for CurrentUserRunValue {
    fn read_run_value(&self) -> io::Result<Option<RegValue>> {
        read_value(RUN_SUBKEY, &self.name)
    }

    fn read_startup_approved(&self) -> io::Result<Option<RegValue>> {
        read_value(STARTUP_APPROVED_RUN_SUBKEY, &self.name)
    }

    fn write_run_value(&self, data: &str) -> io::Result<()> {
        let subkey = to_wide(RUN_SUBKEY);
        let mut hkey: HKEY = ptr::null_mut();
        // SAFETY: Opens the Run key under `HKEY_CURRENT_USER` for setting values, creating it if
        // a new profile has none yet. Default security, no class, no disposition wanted.
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                ptr::null(),
                &mut hkey,
                ptr::null_mut(),
            )
        };
        win32_result(rc)?;
        let key = OwnedRegKey(hkey);
        let text = to_wide(data);
        let bytes = u32::try_from(text.len() * 2)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: `name` is NUL-terminated; `text` holds `bytes` bytes, its closing NUL included.
        win32_result(unsafe {
            RegSetValueExW(
                key.0,
                self.name.as_ptr(),
                0,
                REG_SZ,
                text.as_ptr().cast(),
                bytes,
            )
        })
    }

    fn delete_run_value(&self) -> io::Result<()> {
        let subkey = to_wide(RUN_SUBKEY);
        // SAFETY: Deletes one named value of the Run key under `HKEY_CURRENT_USER`.
        let rc =
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey.as_ptr(), self.name.as_ptr()) };
        if rc == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            win32_result(rc)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray_model::{
        REG_SZ_CODE, run_value_data, set_start_at_sign_in, start_at_sign_in_checked,
    };

    /// Deletes the test's own Run value when the test ends, also when it panics.
    struct DeleteOnDrop<'a>(&'a CurrentUserRunValue);

    impl Drop for DeleteOnDrop<'_> {
        fn drop(&mut self) {
            let _ = self.0.delete_run_value();
        }
    }

    // Failure modes: the write lands in another key, under another type or without its quotes;
    // the read misses what was written; the delete leaves it; a missing value or a missing
    // StartupApproved key reads as an error; the test touches the real "Onset" value or leaves
    // its own value behind.
    #[test]
    fn the_run_value_round_trips_through_the_current_users_registry() {
        let name = format!("Onset.SignInTest.{}", std::process::id());
        assert_ne!(name, RUN_VALUE_NAME);
        let onset_before = CurrentUserRunValue::onset().read_run_value().unwrap();
        let value = CurrentUserRunValue::named(&name);
        let _cleanup = DeleteOnDrop(&value);
        // A value left by a run that was killed, and the delete of a missing value.
        value.delete_run_value().unwrap();
        let exe = r"C:\Onset sign-in test\never runs\Onset.exe";

        assert_eq!(value.read_run_value().unwrap(), None);
        assert_eq!(value.read_startup_approved().unwrap(), None);
        assert!(!start_at_sign_in_checked(&value, Some(exe)));

        set_start_at_sign_in(&value, true, Some(exe)).unwrap();
        let written = value
            .read_run_value()
            .unwrap()
            .expect("the value was written");
        let expected: Vec<u8> = run_value_data(exe)
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(written.kind, REG_SZ_CODE);
        assert_eq!(written.data, expected);
        assert!(start_at_sign_in_checked(&value, Some(exe)));
        assert!(start_at_sign_in_checked(&value, Some(&exe.to_uppercase())));

        set_start_at_sign_in(&value, false, Some(exe)).unwrap();
        assert_eq!(value.read_run_value().unwrap(), None);
        assert!(!start_at_sign_in_checked(&value, Some(exe)));
        set_start_at_sign_in(&value, false, Some(exe)).unwrap();

        assert_eq!(
            CurrentUserRunValue::onset().read_run_value().unwrap(),
            onset_before
        );
    }
}
