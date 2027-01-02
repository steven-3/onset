//! Windows implementations of the platform ports.
//!
//! Each service lives in its own file and compiles only for Windows. Logic that needs no OS call
//! belongs in a module without the `cfg`, so its tests run on any host.

/// Tag carried in `dwExtraInfo` by every key event Onset sends, so the shortcut listener can tell
/// Onset's own paste from the user's typing.
pub const INPUT_MARKER: usize = 0x4F4E_5354;

pub mod clipboard_logic;
pub mod cursor_logic;
pub mod field_logic;
pub mod front_app_logic;
pub mod hotkey_logic;
pub mod input_logic;
pub mod keycodes;
pub mod permissions_logic;
pub mod screen_logic;
pub mod secrets_logic;

#[cfg(target_os = "windows")]
pub mod account;
#[cfg(target_os = "windows")]
mod browsers;
#[cfg(target_os = "windows")]
pub mod clipboard;
#[cfg(target_os = "windows")]
pub mod cursor;
#[cfg(target_os = "windows")]
pub mod front_app;
#[cfg(target_os = "windows")]
pub(crate) mod hotkey;
#[cfg(target_os = "windows")]
pub mod inject;
#[cfg(target_os = "windows")]
mod pasted_field;
#[cfg(target_os = "windows")]
pub mod permissions;
#[cfg(target_os = "windows")]
mod screen_text;
#[cfg(target_os = "windows")]
pub mod secrets;
#[cfg(target_os = "windows")]
mod uia;

#[cfg(target_os = "windows")]
pub use front_app::{
    front_app_current, front_app_current_and_char_before_cursor, front_app_names, open_apps,
};
#[cfg(target_os = "windows")]
pub use hotkey::{WindowsHotkeyListener, active_layout_has_altgr};
#[cfg(target_os = "windows")]
pub use inject::WindowsTextInjector;
#[cfg(target_os = "windows")]
pub use pasted_field::pasted_field;
#[cfg(target_os = "windows")]
pub use permissions::{
    microphone_switch, permissions_check, permissions_open_settings, permissions_request,
};
#[cfg(target_os = "windows")]
pub use screen_text::read as screen_text;
#[cfg(target_os = "windows")]
pub use secrets::{CredentialSecretStore, secret_delete, secret_get, secret_set};
