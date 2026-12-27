use crate::table::Module;
use inflect_core::{
    DiagnosticsProcess, DiagnosticsSnapshot, DictationOutcome, HotkeyArmState, HotkeyTapKind,
    HotkeyTimestampUnit, LastDelivery, PermissionState,
};
use serde_json::json;

const SNAPSHOTS: &[&str] = &[
    r#"{"process":"app","microphone":"granted","accessibility_trusted":true,"listen_event_access":true,"post_event_access":true,"secure_keyboard_input":false,"hotkey":{"state":"active","tap_kind":"listen_only"},"tap_received_event":true,"tap_reenable_count":3,"speech_model":"m-1","speech_model_loaded":true,"last_dictation":{"at_ms":1780000000000,"outcome":"completed","audio_ms":1200,"stt_ms":80,"polish_ms":null,"deliver_ms":4,"release_to_insert_ms":100,"char_count":12,"delivery":{"kind":"clipboard","reason":{"kind":"delivery","detail":"no field"}},"error_reason":{"kind":"io","detail":"disk full"}}}"#,
    r#"{"microphone":"not_determined","accessibility_trusted":false,"listen_event_access":false,"post_event_access":false,"secure_keyboard_input":true,"hotkey":{"state":"failed","reason":{"kind":"permission","detail":"missing"}},"tap_received_event":false,"tap_reenable_count":0,"speech_model":null,"speech_model_loaded":false,"last_dictation":null}"#,
    r#"{"process":"cli","microphone":"denied","accessibility_trusted":false,"listen_event_access":false,"post_event_access":false,"secure_keyboard_input":true,"hotkey":{"state":"not_started"},"tap_received_event":false,"tap_reenable_count":0,"speech_model":null,"speech_model_loaded":false,"last_dictation":{"at_ms":1,"outcome":"failed","audio_ms":1,"stt_ms":1,"polish_ms":1,"deliver_ms":null,"release_to_insert_ms":null,"char_count":0,"delivery":{"kind":"none"}}}"#,
];

pub fn cases(module: &mut Module) {
    for name in ["HOME", "INFLECT_HOME"] {
        // SAFETY: only the thread that runs the cases reads or writes a variable.
        unsafe { std::env::remove_var(name) };
    }
    let files: Vec<String> = SNAPSHOTS.iter().map(ToString::to_string).collect();
    module.saved::<DiagnosticsSnapshot>("saved", &files, 40_000);
    let deliveries = [
        r#"{"kind":"pasted"}"#,
        r#"{"kind":"clipboard"}"#,
        r#"{"kind":"clipboard","reason":{"kind":"io","detail":"x"}}"#,
        r#"{"kind":"failed","reason":{"kind":"io","detail":"x"}}"#,
        r#"{"kind":"none"}"#,
    ];
    let deliveries = module.values::<LastDelivery>(&deliveries, 1_000);
    module.case("delivery", deliveries, |d| json!({"kind": d.kind_str(), "reason": d.reason()}));
    module.case("process", [DiagnosticsProcess::App, DiagnosticsProcess::Cli], |p| p.as_str());
    let units = [HotkeyTimestampUnit::Nanoseconds, HotkeyTimestampUnit::MachTicks, HotkeyTimestampUnit::CallbackTime];
    module.case("unit", units, |u| u.as_str());
    module.case("tap", [HotkeyTapKind::ListenOnly, HotkeyTapKind::Active], |k| k.as_str());
    let arms = [HotkeyArmState::WaitingForPermission, HotkeyArmState::Armed, HotkeyArmState::Paused, HotkeyArmState::Suspended, HotkeyArmState::Failed];
    module.case("arm", arms, |a| a.as_str());
    let outcomes = [DictationOutcome::Completed, DictationOutcome::Cancelled, DictationOutcome::Empty, DictationOutcome::Failed];
    module.case("outcome", outcomes, |o| o.as_str());
    let states = [PermissionState::Granted, PermissionState::Denied, PermissionState::NotDetermined];
    module.case("permission", states, |s| s.as_str());
}
