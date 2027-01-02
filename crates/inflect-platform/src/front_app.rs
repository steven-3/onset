use inflect_core::{AppContext, FrontApp, Result};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use inflect_core::{PastedField, ScreenText};
#[cfg(target_os = "macos")]
use inflect_core::{SecretField, WebPage};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::time::Duration;

#[derive(Debug, Default)]
pub struct PlatformFrontApp;

impl PlatformFrontApp {
    pub fn new() -> Self {
        #[cfg(target_os = "macos")]
        crate::macos::page::warm();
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

    fn account_name(&self) -> Option<String> {
        crate::account::full_name()
    }

    #[cfg(target_os = "macos")]
    fn secret_field(&self) -> Result<Option<SecretField>> {
        Ok(crate::macos::front_app::secret_field())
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

    // Windows keeps the default: it reads the page from the title, which it always has.
    #[cfg(target_os = "macos")]
    fn web_page(&self, app: &AppContext) -> Option<WebPage> {
        crate::macos::page::read_later(app)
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

    // Linux keeps the default: it reads no windows yet.
    #[cfg(target_os = "macos")]
    fn screen_text(&self, budget: Duration) -> Option<ScreenText> {
        crate::macos::screen_text::read(budget)
    }

    #[cfg(target_os = "windows")]
    fn screen_text(&self, budget: Duration) -> Option<ScreenText> {
        crate::windows::screen_text(budget)
    }

    // Linux keeps the default: it notices no corrections yet.
    #[cfg(target_os = "macos")]
    fn pasted_field(&self, app: &AppContext) -> Option<Box<dyn PastedField>> {
        crate::macos::pasted_field::pasted_field(app)
    }

    #[cfg(target_os = "windows")]
    fn pasted_field(&self, app: &AppContext) -> Option<Box<dyn PastedField>> {
        crate::windows::pasted_field(app)
    }
}
