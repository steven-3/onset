use inflect_core::{PermissionKind, PermissionState};

pub const MICROPHONE_SETTINGS_URI: &str = "ms-settings:privacy-microphone";
pub const APP_PRIVACY_POLICY_SUBKEY: &str = r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy";
pub const POLICY_LET_APPS_ACCESS_MIC_VALUE: &str = "LetAppsAccessMicrophone";
pub const CONSENT_STORE_MIC_SUBKEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
pub const CONSENT_STORE_MIC_NONPACKAGED_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged";
pub const CONSENT_VALUE_NAME: &str = "Value";

const POLICY_FORCE_ALLOW: u32 = 1;
const POLICY_FORCE_DENY: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryStringRead {
    Present(String),
    Missing,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryDwordRead {
    Present(u32),
    Missing,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicrophoneRegistrySnapshot {
    pub policy_let_apps_access_mic: RegistryDwordRead,
    pub machine_consent: RegistryStringRead,
    pub user_consent: RegistryStringRead,
    pub desktop_consent: RegistryStringRead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParsedConsent {
    Allow,
    Deny,
    Missing,
    UnknownOrError,
}

fn parse_consent(read: &RegistryStringRead) -> ParsedConsent {
    match read {
        RegistryStringRead::Missing => ParsedConsent::Missing,
        RegistryStringRead::Error => ParsedConsent::UnknownOrError,
        RegistryStringRead::Present(raw) => {
            let trimmed = raw.trim_matches(|c: char| c.is_whitespace() || c == '\0');
            if trimmed.eq_ignore_ascii_case("allow") {
                ParsedConsent::Allow
            } else if trimmed.eq_ignore_ascii_case("deny") {
                ParsedConsent::Deny
            } else {
                ParsedConsent::UnknownOrError
            }
        }
    }
}

pub fn evaluate_microphone_permission(snapshot: &MicrophoneRegistrySnapshot) -> PermissionState {
    if snapshot.policy_let_apps_access_mic == RegistryDwordRead::Present(POLICY_FORCE_DENY) {
        return PermissionState::Denied;
    }

    let machine = parse_consent(&snapshot.machine_consent);
    if machine == ParsedConsent::Deny {
        return PermissionState::Denied;
    }

    if snapshot.policy_let_apps_access_mic == RegistryDwordRead::Present(POLICY_FORCE_ALLOW) {
        return PermissionState::Granted;
    }

    let user = parse_consent(&snapshot.user_consent);
    let desktop = parse_consent(&snapshot.desktop_consent);
    if user == ParsedConsent::Deny || desktop == ParsedConsent::Deny {
        return PermissionState::Denied;
    }

    if machine == ParsedConsent::Allow
        || user == ParsedConsent::Allow
        || desktop == ParsedConsent::Allow
    {
        return PermissionState::Granted;
    }

    if machine == ParsedConsent::UnknownOrError
        || user == ParsedConsent::UnknownOrError
        || desktop == ParsedConsent::UnknownOrError
        || snapshot.policy_let_apps_access_mic == RegistryDwordRead::Error
    {
        return PermissionState::NotDetermined;
    }

    PermissionState::Granted
}

/// What keeps the microphone from Onset, as Windows' settings page shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicrophoneSwitch {
    /// A rule of the organization that manages this PC. The person cannot change it.
    Policy,
    /// The first switch, for the whole PC.
    Device,
    /// The second one, for the apps of this user.
    Apps,
    /// The last one, for apps that did not come from the Microsoft Store.
    DesktopApps,
}

/// The first switch that is off, in the order of the page: the later ones do nothing until it is
/// on. `None` when `evaluate_microphone_permission` says anything but denied.
pub fn microphone_switch_off(snapshot: &MicrophoneRegistrySnapshot) -> Option<MicrophoneSwitch> {
    if evaluate_microphone_permission(snapshot) != PermissionState::Denied {
        return None;
    }
    let off = |read| parse_consent(read) == ParsedConsent::Deny;
    Some(
        if snapshot.policy_let_apps_access_mic == RegistryDwordRead::Present(POLICY_FORCE_DENY) {
            MicrophoneSwitch::Policy
        } else if off(&snapshot.machine_consent) {
            MicrophoneSwitch::Device
        } else if off(&snapshot.user_consent) {
            MicrophoneSwitch::Apps
        } else {
            MicrophoneSwitch::DesktopApps
        },
    )
}

pub fn permission_state_for_kind(
    kind: PermissionKind,
    mic_snapshot: impl FnOnce() -> MicrophoneRegistrySnapshot,
) -> PermissionState {
    match kind {
        PermissionKind::Microphone => evaluate_microphone_permission(&mic_snapshot()),
        PermissionKind::Accessibility | PermissionKind::InputMonitoring => PermissionState::Granted,
    }
}

pub fn settings_url(kind: PermissionKind) -> Option<&'static str> {
    match kind {
        PermissionKind::Microphone => Some(MICROPHONE_SETTINGS_URI),
        PermissionKind::Accessibility | PermissionKind::InputMonitoring => None,
    }
}

pub fn shell_execute_succeeded(return_code: isize) -> bool {
    return_code > 32
}
