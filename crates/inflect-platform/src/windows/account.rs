//! The display name of the Windows account.

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::NetworkManagement::NetManagement::{
    NetApiBufferFree, NetUserGetInfo, USER_INFO_10,
};
use windows_sys::Win32::Security::Authentication::Identity::{
    GetUserNameExW, NameDisplay, NameSamCompatible,
};

/// "Robin Hale", from the sign-in service, or for an account of this PC alone from its own list.
pub fn full_name() -> Option<String> {
    user_name(NameDisplay).or_else(local_full_name)
}

fn user_name(format: i32) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` UTF-16 units, and `len` is written with how many were used.
    let found = unsafe { GetUserNameExW(format, buf.as_mut_ptr(), &mut len) };
    (found && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn local_full_name() -> Option<String> {
    // "DESKTOP-1\robin"
    let account = user_name(NameSamCompatible)?;
    let user: Vec<u16> = account
        .rsplit('\\')
        .next()?
        .encode_utf16()
        .chain([0])
        .collect();
    let mut info: *mut u8 = std::ptr::null_mut();
    // SAFETY: `user` ends with a zero, no server means this PC, and `info` receives a buffer.
    let status = unsafe { NetUserGetInfo(std::ptr::null(), user.as_ptr(), 10, &mut info) };
    if info.is_null() {
        return None;
    }
    let name = (status == ERROR_SUCCESS).then(|| {
        // SAFETY: at level 10 the buffer starts with a `USER_INFO_10`, whose strings live in the
        // same buffer and end with a zero.
        unsafe {
            let full = (*info.cast::<USER_INFO_10>()).usri10_full_name;
            if full.is_null() {
                return String::new();
            }
            let len = (0..256).take_while(|&k| *full.add(k) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(full, len))
        }
    });
    // SAFETY: the buffer came from `NetUserGetInfo` and is not used after this.
    unsafe { NetApiBufferFree(info.cast()) };
    name.filter(|name| !name.trim().is_empty())
}
