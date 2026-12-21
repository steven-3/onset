use inflect_core::{AppContext, FrontApp, Result};

#[derive(Debug, Default)]
pub struct PlatformFrontApp;

impl PlatformFrontApp {
    pub fn new() -> Self {
        Self
    }
}

impl FrontApp for PlatformFrontApp {
    fn current(&self) -> Result<Option<AppContext>> {
        #[cfg(target_os = "macos")]
        {
            crate::macos::front_app::current()
        }
        #[cfg(target_os = "windows")]
        {
            crate::windows::front_app_current()
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::front_app_current()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::front_app::current",
            ))
        }
    }

    #[cfg(target_os = "macos")]
    fn is_secure_field(&self) -> Result<bool> {
        Ok(crate::macos::front_app::is_secure_field())
    }
}
