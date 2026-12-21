use inflect_core::{PermissionKind, PermissionState, Permissions, Result};

#[derive(Debug, Default)]
pub struct PlatformPermissions;

impl PlatformPermissions {
    pub fn new() -> Self {
        Self
    }
}

impl Permissions for PlatformPermissions {
    fn check(&self, kind: PermissionKind) -> PermissionState {
        #[cfg(target_os = "macos")]
        {
            crate::macos::permissions::check(kind)
        }
        #[cfg(target_os = "windows")]
        {
            crate::windows::permissions_check(kind)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::permissions_check(kind)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = kind;
            PermissionState::NotDetermined
        }
    }

    fn request(&self, kind: PermissionKind) -> Result<PermissionState> {
        #[cfg(target_os = "macos")]
        {
            crate::macos::permissions::request(kind)
        }
        #[cfg(target_os = "windows")]
        {
            crate::windows::permissions_request(kind)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::permissions_request(kind)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = kind;
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::permissions::request",
            ))
        }
    }

    fn open_settings(&self, kind: PermissionKind) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            crate::macos::permissions::open_settings(kind)
        }
        #[cfg(target_os = "windows")]
        {
            crate::windows::permissions_open_settings(kind)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::permissions_open_settings(kind)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = kind;
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::permissions::open_settings",
            ))
        }
    }

    fn can_post_events(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            crate::macos::permissions::can_post_events()
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.check(PermissionKind::Accessibility) == PermissionState::Granted
        }
    }

    fn is_secure_keyboard_input_enabled(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            crate::macos::ax::is_secure_event_input_enabled()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }
}
