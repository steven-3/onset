// Failure modes covered:
// 1. Enterprise Group Policy ForceDeny (`2`) is ignored when user/desktop ConsentStore keys say `"Allow"`.
// 2. Device-level HKLM `"Deny"` or user-level HKCU `"Deny"` is ignored when `NonPackaged` says `"Allow"`.
// 3. Registry `"Allow"`/`"Deny"` comparison is case-sensitive or breaks on trailing NULs/whitespace.
// 4. Fresh Windows profile with missing `NonPackaged` or missing ConsentStore keys returns `NotDetermined`, stranding the engine in `NeedsPermission` with no prompt mechanism.
// 5. Unrecognized registry strings or read errors falsely report `Granted` when no explicit Allow/Deny exists.
// 6. Accessibility and Input Monitoring are not reported as `Granted` on Windows, or `ShellExecuteW` return code `<= 32` is misclassified as success.

use inflect_core::{PermissionKind, PermissionState};
use inflect_platform::windows::permissions_logic::{
    MICROPHONE_SETTINGS_URI, MicrophoneRegistrySnapshot, MicrophoneSwitch, RegistryDwordRead,
    RegistryStringRead, evaluate_microphone_permission, microphone_switch_off,
    permission_state_for_kind, settings_url, shell_execute_succeeded,
};

fn all_allow() -> MicrophoneRegistrySnapshot {
    MicrophoneRegistrySnapshot {
        policy_let_apps_access_mic: RegistryDwordRead::Missing,
        machine_consent: RegistryStringRead::Present("Allow".to_owned()),
        user_consent: RegistryStringRead::Present("Allow".to_owned()),
        desktop_consent: RegistryStringRead::Present("Allow".to_owned()),
    }
}

#[test]
fn microphone_registry_hierarchy_and_group_policy_precedence() {
    // Standard Windows 11 allowed state.
    assert_eq!(
        evaluate_microphone_permission(&all_allow()),
        PermissionState::Granted
    );

    // Desktop-apps toggle off -> Denied.
    let mut snap = all_allow();
    snap.desktop_consent = RegistryStringRead::Present("Deny".to_owned());
    assert_eq!(
        evaluate_microphone_permission(&snap),
        PermissionState::Denied
    );

    // User-level toggle off -> Denied even if NonPackaged still says Allow.
    let mut snap = all_allow();
    snap.user_consent = RegistryStringRead::Present("  deny\0 ".to_owned());
    assert_eq!(
        evaluate_microphone_permission(&snap),
        PermissionState::Denied
    );

    // Device-level HKLM toggle off -> Denied even if policy ForceAllow or user Allow.
    let mut snap = all_allow();
    snap.policy_let_apps_access_mic = RegistryDwordRead::Present(1);
    snap.machine_consent = RegistryStringRead::Present("DENY".to_owned());
    assert_eq!(
        evaluate_microphone_permission(&snap),
        PermissionState::Denied
    );

    // Group Policy ForceDeny (2) -> Denied even if every ConsentStore key says Allow.
    let mut snap = all_allow();
    snap.policy_let_apps_access_mic = RegistryDwordRead::Present(2);
    assert_eq!(
        evaluate_microphone_permission(&snap),
        PermissionState::Denied
    );

    // Group Policy ForceAllow (1) overrides HKCU user/desktop Deny when HKLM machine is Allow.
    let mut snap = all_allow();
    snap.policy_let_apps_access_mic = RegistryDwordRead::Present(1);
    snap.user_consent = RegistryStringRead::Present("Deny".to_owned());
    snap.desktop_consent = RegistryStringRead::Present("Deny".to_owned());
    assert_eq!(
        evaluate_microphone_permission(&snap),
        PermissionState::Granted
    );

    // Group Policy UserInControl (0) falls through to user/desktop switches.
    let mut snap = all_allow();
    snap.policy_let_apps_access_mic = RegistryDwordRead::Present(0);
    snap.desktop_consent = RegistryStringRead::Present("Deny".to_owned());
    assert_eq!(
        evaluate_microphone_permission(&snap),
        PermissionState::Denied
    );
}

#[test]
fn missing_keys_default_to_granted_while_unrecognized_or_errors_without_allow_are_not_determined() {
    // Fresh Windows install before NonPackaged key is created.
    let fresh = MicrophoneRegistrySnapshot {
        policy_let_apps_access_mic: RegistryDwordRead::Missing,
        machine_consent: RegistryStringRead::Missing,
        user_consent: RegistryStringRead::Present("allow".to_owned()),
        desktop_consent: RegistryStringRead::Missing,
    };
    assert_eq!(
        evaluate_microphone_permission(&fresh),
        PermissionState::Granted
    );

    // All keys missing (legacy Windows / untouched profile): desktop apps allowed by default.
    let all_missing = MicrophoneRegistrySnapshot {
        policy_let_apps_access_mic: RegistryDwordRead::Missing,
        machine_consent: RegistryStringRead::Missing,
        user_consent: RegistryStringRead::Missing,
        desktop_consent: RegistryStringRead::Missing,
    };
    assert_eq!(
        evaluate_microphone_permission(&all_missing),
        PermissionState::Granted
    );

    // Unrecognized value with no explicit Deny/Allow -> NotDetermined.
    let unrecognized = MicrophoneRegistrySnapshot {
        policy_let_apps_access_mic: RegistryDwordRead::Missing,
        machine_consent: RegistryStringRead::Missing,
        user_consent: RegistryStringRead::Missing,
        desktop_consent: RegistryStringRead::Present("Prompt".to_owned()),
    };
    assert_eq!(
        evaluate_microphone_permission(&unrecognized),
        PermissionState::NotDetermined
    );

    // Read error with no explicit Deny/Allow -> NotDetermined.
    let reg_err = MicrophoneRegistrySnapshot {
        policy_let_apps_access_mic: RegistryDwordRead::Error,
        machine_consent: RegistryStringRead::Error,
        user_consent: RegistryStringRead::Error,
        desktop_consent: RegistryStringRead::Error,
    };
    assert_eq!(
        evaluate_microphone_permission(&reg_err),
        PermissionState::NotDetermined
    );

    // Explicit Deny overrides read errors on other layers.
    let deny_with_err = MicrophoneRegistrySnapshot {
        policy_let_apps_access_mic: RegistryDwordRead::Error,
        machine_consent: RegistryStringRead::Error,
        user_consent: RegistryStringRead::Present("Deny".to_owned()),
        desktop_consent: RegistryStringRead::Error,
    };
    assert_eq!(
        evaluate_microphone_permission(&deny_with_err),
        PermissionState::Denied
    );
}

#[test]
fn non_microphone_permissions_are_always_granted_and_settings_uri_matches() {
    assert_eq!(
        permission_state_for_kind(PermissionKind::Accessibility, || panic!(
            "must not query registry for Accessibility"
        )),
        PermissionState::Granted
    );
    assert_eq!(
        permission_state_for_kind(PermissionKind::InputMonitoring, || panic!(
            "must not query registry for InputMonitoring"
        )),
        PermissionState::Granted
    );
    assert_eq!(
        permission_state_for_kind(PermissionKind::Microphone, || {
            let mut snap = all_allow();
            snap.desktop_consent = RegistryStringRead::Present("Deny".to_owned());
            snap
        }),
        PermissionState::Denied
    );

    assert_eq!(
        settings_url(PermissionKind::Microphone),
        Some(MICROPHONE_SETTINGS_URI)
    );
    assert_eq!(settings_url(PermissionKind::Accessibility), None);
    assert_eq!(settings_url(PermissionKind::InputMonitoring), None);

    assert!(!shell_execute_succeeded(-1));
    assert!(!shell_execute_succeeded(0));
    assert!(!shell_execute_succeeded(5));
    assert!(!shell_execute_succeeded(32));
    assert!(shell_execute_succeeded(33));
    assert!(shell_execute_succeeded(42));
}

// Failure mode: the menu names a switch that is on, while the one that is off stays unsaid.
#[test]
fn the_first_switch_that_is_off_is_named() {
    let deny = || RegistryStringRead::Present("Deny".to_owned());
    let mut snap = all_allow();
    assert_eq!(microphone_switch_off(&snap), None);
    snap.desktop_consent = deny();
    assert_eq!(
        microphone_switch_off(&snap),
        Some(MicrophoneSwitch::DesktopApps)
    );
    snap.user_consent = deny();
    assert_eq!(microphone_switch_off(&snap), Some(MicrophoneSwitch::Apps));
    snap.machine_consent = deny();
    assert_eq!(microphone_switch_off(&snap), Some(MicrophoneSwitch::Device));
    snap.policy_let_apps_access_mic = RegistryDwordRead::Present(2);
    assert_eq!(microphone_switch_off(&snap), Some(MicrophoneSwitch::Policy));

    // A rule that allows it for all apps leaves only the first switch.
    snap.policy_let_apps_access_mic = RegistryDwordRead::Present(1);
    assert_eq!(microphone_switch_off(&snap), Some(MicrophoneSwitch::Device));
    snap.machine_consent = RegistryStringRead::Missing;
    assert_eq!(microphone_switch_off(&snap), None);
}
