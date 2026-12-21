use inflect_core::{
    AppContext, DeliveryOutcome, HotkeyBinding, HotkeyEvent, InflectError, PasteBehavior,
    PermissionKind, PermissionState, Result, SecretRef,
};

pub fn hotkey_start(
    _binding: &HotkeyBinding,
    _callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
) -> Result<()> {
    Err(InflectError::not_implemented("linux::hotkey::start"))
}

pub fn hotkey_update_binding(_binding: &HotkeyBinding) -> Result<()> {
    Err(InflectError::not_implemented(
        "linux::hotkey::update_binding",
    ))
}

pub fn hotkey_stop() -> Result<()> {
    Err(InflectError::not_implemented("linux::hotkey::stop"))
}

pub fn inject_deliver(_text: &str, _behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
    Err(InflectError::not_implemented("linux::inject::deliver"))
}

pub fn permissions_check(_kind: PermissionKind) -> PermissionState {
    PermissionState::NotDetermined
}

pub fn permissions_request(_kind: PermissionKind) -> Result<PermissionState> {
    Err(InflectError::not_implemented("linux::permissions::request"))
}

pub fn permissions_open_settings(_kind: PermissionKind) -> Result<()> {
    Err(InflectError::not_implemented(
        "linux::permissions::open_settings",
    ))
}

pub fn front_app_current() -> Result<Option<AppContext>> {
    Err(InflectError::not_implemented("linux::front_app::current"))
}

pub fn secret_get(_key: &SecretRef) -> Result<Option<String>> {
    Err(InflectError::not_implemented("linux::secrets::get"))
}

pub fn secret_set(_key: &SecretRef, _secret: &str) -> Result<()> {
    Err(InflectError::not_implemented("linux::secrets::set"))
}

pub fn secret_delete(_key: &SecretRef) -> Result<()> {
    Err(InflectError::not_implemented("linux::secrets::delete"))
}
