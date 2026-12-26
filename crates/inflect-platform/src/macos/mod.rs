pub mod ax;
pub mod browser;
pub mod clock;
pub mod front_app;
pub mod hotkey;
pub mod inject;
mod keycodes;
pub mod layout;
pub mod memory;
pub mod page;
pub mod pasted_field;
pub mod permissions;
pub mod screen_text;
pub mod secrets;
mod secure_input;

use inflect_core::{InflectError, PermissionKind, PermissionState, Result};

pub fn check_macos_services() -> Result<()> {
    if permissions::check(PermissionKind::Accessibility) != PermissionState::Granted {
        return Err(InflectError::Permission(PermissionKind::Accessibility));
    }
    Ok(())
}
