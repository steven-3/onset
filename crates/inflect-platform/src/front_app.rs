#[cfg(target_os = "macos")]
use inflect_core::PastedField;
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

    // Linux keeps the default: what stands before the cursor is not known there.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn current_and_char_before_cursor(&self) -> Result<(Option<AppContext>, Option<char>)> {
        #[cfg(target_os = "macos")]
        {
            crate::macos::front_app::current_and_char_before_cursor()
        }
        #[cfg(target_os = "windows")]
        {
            crate::windows::front_app_current_and_char_before_cursor()
        }
    }

    // Linux keeps the default: no names.
    #[cfg(target_os = "macos")]
    fn app_names(&self) -> Vec<String> {
        crate::macos::front_app::app_names()
    }

    #[cfg(target_os = "windows")]
    fn app_names(&self) -> Vec<String> {
        crate::windows::front_app_names()
    }

    // Windows keeps the default for now: it notices no corrections yet.
    #[cfg(target_os = "macos")]
    fn pasted_field(&self, app: &AppContext) -> Option<Box<dyn PastedField>> {
        crate::macos::pasted_field::pasted_field(app)
    }
}
