use inflect_core::{
    HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyTimestampUnit, InflectError, Modifier,
};
use inflect_platform::hotkey::tap_select::TapSignals;
use inflect_platform::windows::INPUT_MARKER;
use inflect_platform::windows::hotkey_logic::{
    CallbackDeliveryGate, DecodedKeyInputs, EVENT_SYSTEM_DESKTOPSWITCH_VAL,
    EVENT_SYSTEM_FOREGROUND_VAL, EnsureActiveOutcome, EventFilterOutcome,
    HID_USAGE_GENERIC_KEYBOARD, HID_USAGE_PAGE_GENERIC, HookHealthTracker, LayoutAltGrCache,
    LayoutLookup, NoticeOutcome, PBT_APMRESUMEAUTOMATIC_VAL, PBT_APMRESUMESUSPEND_VAL,
    PBT_APMSUSPEND_VAL, RawInputClaimOutcome, RawInputOwnerRegistry, RawInputOwnership,
    RawInputRegistrationEntry, RawKeyTransition, RawKeyboardPacket, RawLlKeyEvent,
    RetryUntilOkOnce, SharedWindowsBinding, SystemNotice, ThreadStopOutcome, WM_KEYDOWN_MSG,
    WM_KEYUP_MSG, WM_SYSKEYDOWN_MSG, WM_SYSKEYUP_MSG, WTS_CONSOLE_CONNECT_VAL,
    WTS_CONSOLE_DISCONNECT_VAL, WTS_REMOTE_CONNECT_VAL, WTS_REMOTE_DISCONNECT_VAL,
    WTS_SESSION_LOCK_VAL, WTS_SESSION_LOGOFF_VAL, WTS_SESSION_LOGON_VAL, WTS_SESSION_UNLOCK_VAL,
    WindowsEventTimeSource, WindowsHealthSignals, WindowsHotkeyHealth, WindowsHotkeyProcessor,
    WindowsKeyDecoder, WitnessDecision, classify_power_broadcast, classify_win_event,
    classify_wts_session_change, decode_ll_transition, decode_raw_keyboard_packet,
    deliver_event_batch, emit_release_if_active_at, event_needs_layout_check, filter_ll_event,
    inspect_keyboard_raw_input_ownership, parse_accept_injected_env,
    raw_keyboard_packet_is_hardware_key, resolve_windows_event_time, wait_and_join_thread,
};
use inflect_platform::windows::keycodes::{
    KEYBOARD_OVERRUN_MAKE_CODE, LLKHF_ALTDOWN, LLKHF_EXTENDED, LLKHF_INJECTED,
    LLKHF_LOWER_IL_INJECTED, LLKHF_UP, RI_KEY_BREAK, RI_KEY_E0, SCAN_ALTGR_LCTRL, SCAN_LCTRL,
    SCAN_LSHIFT, SCAN_RSHIFT, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1,
    VK_F20, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_MENU_MASK,
    VK_NEXT, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA,
    VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP, async_key_state_is_down,
    is_altgr_synthetic_lctrl_scan, layout_has_altgr_with, physical_to_vk, validate_windows_binding,
    vk_key_scan_indicates_altgr, vk_to_physical,
};
use inflect_platform::{HotkeyConfig, ModifierState, PhysicalKey};
use std::sync::Arc;

// Failure modes covered across this suite:
// A. Key mapping and binding validation:
//  1. Left/Right modifiers collapse or swap Alt (Option) and Win (Command).
//  2. Generic VK_CONTROL / VK_MENU ignores LLKHF_EXTENDED.
//  3. Generic VK_SHIFT checks LLKHF_EXTENDED instead of scan code 0x36 for Right Shift.
//  4. VK_BACK (Backspace) and VK_DELETE (Forward Delete) are swapped vs PhysicalKey::Delete/ForwardDelete.
//  5. Letters, digits, F1..F20, navigation, and US OEM punctuation fail round-trip between vk_to_physical and physical_to_vk.
//  6. Numpad digits collide with top-row digits instead of mapping to Other(vk) and round-tripping.
//  7. PhysicalKey::Fn returns Some(vk) instead of None.
//  8. validate_windows_binding accepts standalone Fn, combos requiring Fn, or invalid bindings.
//  9. async_key_state_is_down checks the low bit (0x0001) instead of the high bit (0x8000).
// B. Event filtering:
// 10. Events carrying INPUT_MARKER in dwExtraInfo are not ignored, or leak when accept_injected=true.
// 11. LLKHF_INJECTED or LLKHF_LOWER_IL_INJECTED events drive the state machine when INFLECT_HOTKEY_ACCEPT_INJECTED != "1".
// 12. LLKHF_INJECTED events without INPUT_MARKER are still dropped when INFLECT_HOTKEY_ACCEPT_INJECTED="1".
// 13. Ignored events mutate ModifierState, repeat state, or swallow the keystroke.
// C. AltGr handling and layout detection:
// 14. Synthetic AltGr VK_LCONTROL (scanCode 0x21D) sets LEFT_CONTROL, breaking Right Option or firing Left Control.
// 15. Synthetic AltGr VK_LCONTROL up (0x21D) clears a genuinely held physical Left Control (0x1D).
// 16. RDP/VM synthetic AltGr VK_LCONTROL (scanCode 0x1D paired with VK_RMENU within 10 ms on AltGr layout) leaves LEFT_CONTROL stuck, leaks its key-up, or suppresses a subsequent real Left Control.
// 17. Genuine Left Control held before Right Alt (>10 ms earlier, with an intervening key, or on non-AltGr layout) is falsely stripped.
// 18. vk_key_scan_indicates_altgr treats -1 (0xFFFF) as AltGr because (0xFF & 0x06) == 0x06.
// 19. layout_has_altgr_with misclassifies US English / Ctrl-only / Alt-only or misses DE/FR/UK/PL/US-Intl AltGr layouts.
// D. Repeat tracking and system key messages:
// 20. Repeated combo key-down fails to set is_repeat=true or fails to swallow repeats.
// 21. Repeated Escape key-down emits duplicate Cancel events.
// 22. Key-up fails to clear repeat tracking, making the next press look like a repeat.
// 23. Modifier auto-repeat while holding Right Control emits duplicate Down events or breaks double-tap.
// 24. WM_SYSKEYDOWN / WM_SYSKEYUP (Alt, F10, Alt+key) are dropped instead of decoded as Down/Up.
// E. Timestamps and 49.7-day wraparound:
// 25. Zero KBDLLHOOKSTRUCT.time subtracts full uptime instead of falling back to callback time.
// 26. 32-bit GetTickCount wraparound (0xFFFF_FFFC -> 0x0000_000E) fails instead of preserving exact age.
// 27. Future or stale (>5 s) ticks subtract bogus deltas instead of falling back to callback time.
// 28. epoch_ms and monotonic_ns disagree on event age or compress hold duration.
// F. Raw Input witness, hook liveness, and ensure_active:
// 29. Healthy typing (LL then Raw, or short bursts) triggers false-positive dead-hook reinstalls.
// 30. A single stray or reordered Raw event triggers reinstall instead of waiting for threshold (3).
// 31. Injected LL events hoard ll_credits and delay dead-hook detection for real hardware keys.
// 32. Silent hook eviction (>=3 unmatched hardware Raw Input keys) fails to request ReinstallHook or update reenable_count / on_reenable.
// 33. Repeated unmatched Raw Input after reinstall (e.g. elevated window) spams reinstalls instead of backing off, or fails to reset when LL resumes.
// 34. ensure_active fails to mark Reenabled when hook was absent, unhook failed, suspected_dead, or unmatched_raw >= 1, or inflates reenable_count when healthy.
// 35. Synthetic (hDevice=null) or overrun (VKey=0xFF) Raw Input packets falsely trip the witness.
// G. Session, power, UAC, foreground notices, and lifecycle:
// 36. Lock, suspend, RDP/console disconnect, or logoff fails to force-release an active hold.
// 37. Resume, unlock, reconnect, or logon fails to reconcile keys and request hook refresh.
// 38. UAC / Ctrl+Alt+Del (DesktopSwitch) eats key-up and leaves a hold or tracked key stuck.
// 39. Foreground switch after elevated-window release leaves hold stuck, or triggers work when idle.
// 40. Reconcile while shortcut IS still physically held spuriously emits Up.
// 41. update_binding while a hold is active leaves the hold stuck, or contended binding lock advances generation.
// 42. stop / restart while active fails to emit synthetic Up, or emits duplicate Up when idle.
// 43. WindowsKeyDecoder swaps or conflates monotonic_ms and epoch_ms on KeyInput.
// 44. Failed update_binding notification leaves the new binding active or bumps generation and cuts off a hold.
// 45. Combo Suppressed state leaks key-up of plain Space after a missed break, or fails to start a new hold on fresh press after unmatched Raw Input break.
// 46. Decoder loses is_repeat for a held key across reconcile (swallowed key), hook reinstall, or binding update, starting a second recording.
// 47. Windows validate_binding path disagrees with validate_windows_binding on Fn or uncompilable keys.

const BASE_EPOCH_MS: u64 = 1_766_200_000_000;
const BASE_MONO_NS: u64 = 500_000_000_000;

fn ll_down(vk_code: u32, scan_code: u32, flags: u32, time_ms: u32) -> RawLlKeyEvent {
    RawLlKeyEvent {
        transition: RawKeyTransition::Down,
        vk_code,
        scan_code,
        flags,
        time_ms,
        extra_info: 0,
    }
}

fn ll_up(vk_code: u32, scan_code: u32, flags: u32, time_ms: u32) -> RawLlKeyEvent {
    RawLlKeyEvent {
        transition: RawKeyTransition::Up,
        vk_code,
        scan_code,
        flags: flags | LLKHF_UP,
        time_ms,
        extra_info: 0,
    }
}

fn make_processor(
    binding: &str,
    accept_injected: bool,
) -> (WindowsHotkeyProcessor, Arc<TapSignals>) {
    let parsed = HotkeyBinding::parse(binding).unwrap();
    let compiled = validate_windows_binding(&parsed).unwrap();
    let signals = Arc::new(TapSignals::new());
    let proc = WindowsHotkeyProcessor::new(
        compiled,
        HotkeyConfig::default(),
        Arc::clone(&signals),
        accept_injected,
    );
    (proc, signals)
}

#[test]
fn maps_left_and_right_modifiers_and_generic_fallbacks_accurately() {
    assert_eq!(
        vk_to_physical(VK_LCONTROL, SCAN_LCTRL, false),
        PhysicalKey::LeftControl
    );
    assert_eq!(
        vk_to_physical(VK_RCONTROL, SCAN_LCTRL, true),
        PhysicalKey::RightControl
    );
    assert_eq!(
        vk_to_physical(VK_LMENU, 0x38, false),
        PhysicalKey::LeftOption
    );
    assert_eq!(
        vk_to_physical(VK_RMENU, 0x38, true),
        PhysicalKey::RightOption
    );
    assert_eq!(
        vk_to_physical(VK_LSHIFT, SCAN_LSHIFT, false),
        PhysicalKey::LeftShift
    );
    assert_eq!(
        vk_to_physical(VK_RSHIFT, SCAN_RSHIFT, false),
        PhysicalKey::RightShift
    );
    assert_eq!(
        vk_to_physical(VK_LWIN, 0x5B, true),
        PhysicalKey::LeftCommand
    );
    assert_eq!(
        vk_to_physical(VK_RWIN, 0x5C, true),
        PhysicalKey::RightCommand
    );

    // Generic VK_CONTROL and VK_MENU use extended flag.
    assert_eq!(
        vk_to_physical(VK_CONTROL, SCAN_LCTRL, false),
        PhysicalKey::LeftControl
    );
    assert_eq!(
        vk_to_physical(VK_CONTROL, SCAN_LCTRL, true),
        PhysicalKey::RightControl
    );
    assert_eq!(
        vk_to_physical(VK_MENU, 0x38, false),
        PhysicalKey::LeftOption
    );
    assert_eq!(
        vk_to_physical(VK_MENU, 0x38, true),
        PhysicalKey::RightOption
    );

    // Generic VK_SHIFT uses scan code 0x36 (Right Shift is NOT extended on Windows).
    assert_eq!(
        vk_to_physical(VK_SHIFT, SCAN_LSHIFT, false),
        PhysicalKey::LeftShift
    );
    assert_eq!(
        vk_to_physical(VK_SHIFT, SCAN_RSHIFT, false),
        PhysicalKey::RightShift
    );
    assert_eq!(
        vk_to_physical(VK_SHIFT, SCAN_LSHIFT, true),
        PhysicalKey::LeftShift
    );
}

#[test]
fn maps_all_non_modifier_keys_and_round_trips_for_reconciliation() {
    let expected = [
        (VK_ESCAPE, PhysicalKey::Escape),
        (VK_SPACE, PhysicalKey::Space),
        (VK_RETURN, PhysicalKey::Return),
        (VK_TAB, PhysicalKey::Tab),
        (VK_BACK, PhysicalKey::Delete),
        (VK_DELETE, PhysicalKey::ForwardDelete),
        (VK_LEFT, PhysicalKey::ArrowLeft),
        (VK_RIGHT, PhysicalKey::ArrowRight),
        (VK_UP, PhysicalKey::ArrowUp),
        (VK_DOWN, PhysicalKey::ArrowDown),
        (VK_HOME, PhysicalKey::Home),
        (VK_END, PhysicalKey::End),
        (VK_PRIOR, PhysicalKey::PageUp),
        (VK_NEXT, PhysicalKey::PageDown),
        (VK_OEM_MINUS, PhysicalKey::Minus),
        (VK_OEM_PLUS, PhysicalKey::Equal),
        (VK_OEM_4, PhysicalKey::LeftBracket),
        (VK_OEM_6, PhysicalKey::RightBracket),
        (VK_OEM_5, PhysicalKey::Backslash),
        (VK_OEM_1, PhysicalKey::Semicolon),
        (VK_OEM_7, PhysicalKey::Quote),
        (VK_OEM_COMMA, PhysicalKey::Comma),
        (VK_OEM_PERIOD, PhysicalKey::Period),
        (VK_OEM_2, PhysicalKey::Slash),
        (VK_OEM_3, PhysicalKey::Grave),
        (VK_LCONTROL, PhysicalKey::LeftControl),
        (VK_RCONTROL, PhysicalKey::RightControl),
        (VK_LMENU, PhysicalKey::LeftOption),
        (VK_RMENU, PhysicalKey::RightOption),
        (VK_LSHIFT, PhysicalKey::LeftShift),
        (VK_RSHIFT, PhysicalKey::RightShift),
        (VK_LWIN, PhysicalKey::LeftCommand),
        (VK_RWIN, PhysicalKey::RightCommand),
    ];

    for (vk, phys) in expected {
        assert_eq!(vk_to_physical(vk, 0, false), phys, "vk=0x{vk:02X}");
        assert_eq!(physical_to_vk(phys), Some(vk as i32), "phys={phys:?}");
    }

    for ch in 'A'..='Z' {
        let vk = u32::from(ch as u8);
        assert_eq!(vk_to_physical(vk, 0, false), PhysicalKey::Letter(ch));
        assert_eq!(physical_to_vk(PhysicalKey::Letter(ch)), Some(vk as i32));
    }
    for ch in '0'..='9' {
        let vk = u32::from(ch as u8);
        assert_eq!(vk_to_physical(vk, 0, false), PhysicalKey::Digit(ch));
        assert_eq!(physical_to_vk(PhysicalKey::Digit(ch)), Some(vk as i32));
    }
    for n in 1_u8..=20 {
        let vk = VK_F1 + u32::from(n - 1);
        assert_eq!(vk_to_physical(vk, 0, false), PhysicalKey::Function(n));
        assert_eq!(physical_to_vk(PhysicalKey::Function(n)), Some(vk as i32));
    }
    assert_eq!(VK_F1 + 19, VK_F20);

    // Numpad 0..9 stay Other(vk) and still round-trip for GetAsyncKeyState reconciliation.
    for numpad_vk in 0x60_u32..=0x69 {
        let phys = vk_to_physical(numpad_vk, 0, false);
        assert_eq!(phys, PhysicalKey::Other(numpad_vk as u16));
        assert_eq!(physical_to_vk(phys), Some(numpad_vk as i32));
    }

    // Fn has no Win32 VK code.
    assert_eq!(physical_to_vk(PhysicalKey::Fn), None);
    assert_eq!(physical_to_vk(PhysicalKey::Other(0x0100)), None);
}

#[test]
fn rejects_fn_bindings_and_invalid_bindings_on_windows() {
    let fn_only = HotkeyBinding::fn_key();
    let err = validate_windows_binding(&fn_only).unwrap_err();
    assert!(matches!(err, InflectError::Deliver(_)));
    assert!(
        err.to_string().to_ascii_lowercase().contains("fn"),
        "expected clear Fn error, got: {err}"
    );

    let fn_combo = HotkeyBinding::parse("Fn+Space").unwrap();
    let err = validate_windows_binding(&fn_combo).unwrap_err();
    assert!(matches!(err, InflectError::Deliver(_)));
    assert!(err.to_string().to_ascii_lowercase().contains("fn"));

    let multi_fn_combo = HotkeyBinding::parse("Control+Fn+A").unwrap();
    assert!(matches!(
        validate_windows_binding(&multi_fn_combo),
        Err(InflectError::Deliver(_))
    ));

    let invalid = HotkeyBinding {
        modifiers: Vec::new(),
        key: Some("Space".to_owned()),
    };
    assert!(matches!(
        validate_windows_binding(&invalid),
        Err(InflectError::Deliver(_))
    ));

    let uncompilable = HotkeyBinding {
        modifiers: vec![Modifier::Control],
        key: Some("pgup".to_owned()),
    };
    assert!(uncompilable.validate().is_ok());
    assert!(matches!(
        validate_windows_binding(&uncompilable),
        Err(InflectError::Deliver(_))
    ));

    // Valid Windows bindings succeed.
    assert!(
        validate_windows_binding(&HotkeyBinding::modifier_only(Modifier::RightControl)).is_ok()
    );
    assert!(
        validate_windows_binding(&HotkeyBinding::parse("Control+Option+Space").unwrap()).is_ok()
    );
    assert!(validate_windows_binding(&HotkeyBinding::parse("F12").unwrap()).is_ok());
}

#[test]
fn async_key_state_uses_high_bit_not_latch_bit() {
    assert!(!async_key_state_is_down(0));
    assert!(!async_key_state_is_down(0x0001));
    assert!(async_key_state_is_down(-32768_i16)); // 0x8000
    assert!(async_key_state_is_down(-32767_i16)); // 0x8001
}

#[test]
fn filters_input_marker_always_and_injected_unless_env_enabled() {
    assert!(!parse_accept_injected_env(None));
    assert!(!parse_accept_injected_env(Some("")));
    assert!(!parse_accept_injected_env(Some("0")));
    assert!(!parse_accept_injected_env(Some("false")));
    assert!(!parse_accept_injected_env(Some("true")));
    assert!(parse_accept_injected_env(Some("1")));

    // INPUT_MARKER is ALWAYS ignored, even when accept_injected is true.
    assert_eq!(
        filter_ll_event(INPUT_MARKER, 0, false),
        EventFilterOutcome::IgnoreMarker
    );
    assert_eq!(
        filter_ll_event(INPUT_MARKER, LLKHF_INJECTED, false),
        EventFilterOutcome::IgnoreMarker
    );
    assert_eq!(
        filter_ll_event(INPUT_MARKER, LLKHF_INJECTED, true),
        EventFilterOutcome::IgnoreMarker
    );

    // LLKHF_INJECTED and LLKHF_LOWER_IL_INJECTED are ignored unless accept_injected is true.
    assert_eq!(
        filter_ll_event(0, LLKHF_INJECTED, false),
        EventFilterOutcome::IgnoreInjected
    );
    assert_eq!(
        filter_ll_event(0, LLKHF_LOWER_IL_INJECTED, false),
        EventFilterOutcome::IgnoreInjected
    );
    assert_eq!(
        filter_ll_event(0, LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED, false),
        EventFilterOutcome::IgnoreInjected
    );
    assert_eq!(
        filter_ll_event(0, LLKHF_INJECTED, true),
        EventFilterOutcome::Accept
    );
    assert_eq!(
        filter_ll_event(0, LLKHF_LOWER_IL_INJECTED, true),
        EventFilterOutcome::Accept
    );

    // Normal hardware event accepted regardless of accept_injected.
    assert_eq!(filter_ll_event(0, 0, false), EventFilterOutcome::Accept);
    assert_eq!(
        filter_ll_event(0, LLKHF_EXTENDED, false),
        EventFilterOutcome::Accept
    );
}

#[test]
fn onset_paste_and_other_injected_events_never_drive_state_machine_or_swallow() {
    // Even with accept_injected=true (e2e SendInput mode), INPUT_MARKER Ctrl+V is ignored.
    let (mut proc, _signals) = make_processor("Control+V", true);
    let mut ctrl_down = ll_down(VK_LCONTROL, SCAN_LCTRL, LLKHF_INJECTED, 100);
    ctrl_down.extra_info = INPUT_MARKER;
    let mut v_down = ll_down(u32::from(b'V'), 0x2F, LLKHF_INJECTED, 105);
    v_down.extra_info = INPUT_MARKER;

    let r1 = proc.process_ll_event(ctrl_down, 100, BASE_MONO_NS, BASE_EPOCH_MS, false);
    assert!(r1.ignored);
    assert_eq!(r1.decision.event, None);
    assert!(!r1.decision.swallow);
    assert_eq!(proc.modifiers(), ModifierState::EMPTY);

    let r2 = proc.process_ll_event(
        v_down,
        105,
        BASE_MONO_NS + 5_000_000,
        BASE_EPOCH_MS + 5,
        false,
    );
    assert!(r2.ignored);
    assert_eq!(r2.decision.event, None);
    assert!(!r2.decision.swallow);
    assert!(!proc.is_active());

    // Without INPUT_MARKER, SendInput works when accept_injected=true.
    let synth_ctrl = ll_down(VK_LCONTROL, SCAN_LCTRL, LLKHF_INJECTED, 200);
    let synth_v = ll_down(u32::from(b'V'), 0x2F, LLKHF_INJECTED, 210);
    let _ = proc.process_ll_event(
        synth_ctrl,
        200,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    let r3 = proc.process_ll_event(
        synth_v,
        210,
        BASE_MONO_NS + 110_000_000,
        BASE_EPOCH_MS + 110,
        false,
    );
    assert!(!r3.ignored);
    assert_eq!(
        r3.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(r3.decision.swallow);

    // With accept_injected=false (default), injected events without INPUT_MARKER are also ignored.
    let (mut proc_strict, _) = make_processor("Right Control", false);
    let injected_rctrl = ll_down(
        VK_RCONTROL,
        SCAN_LCTRL,
        LLKHF_EXTENDED | LLKHF_INJECTED,
        300,
    );
    let r4 = proc_strict.process_ll_event(injected_rctrl, 300, BASE_MONO_NS, BASE_EPOCH_MS, false);
    assert!(r4.ignored);
    assert_eq!(r4.decision.event, None);
    assert_eq!(proc_strict.modifiers(), ModifierState::EMPTY);
}

#[test]
fn decodes_both_normal_and_sys_key_messages() {
    assert_eq!(
        decode_ll_transition(WM_KEYDOWN_MSG as usize),
        Some(RawKeyTransition::Down)
    );
    assert_eq!(
        decode_ll_transition(WM_SYSKEYDOWN_MSG as usize),
        Some(RawKeyTransition::Down)
    );
    assert_eq!(
        decode_ll_transition(WM_KEYUP_MSG as usize),
        Some(RawKeyTransition::Up)
    );
    assert_eq!(
        decode_ll_transition(WM_SYSKEYUP_MSG as usize),
        Some(RawKeyTransition::Up)
    );
    assert_eq!(decode_ll_transition(0x0102), None);
}

#[test]
fn altgr_synthetic_lctrl_0x21d_never_sets_left_control_or_clears_real_lctrl() {
    assert!(is_altgr_synthetic_lctrl_scan(
        VK_LCONTROL,
        SCAN_ALTGR_LCTRL,
        false
    ));
    assert!(is_altgr_synthetic_lctrl_scan(
        VK_CONTROL,
        SCAN_ALTGR_LCTRL,
        false
    ));
    assert!(!is_altgr_synthetic_lctrl_scan(
        VK_LCONTROL,
        SCAN_LCTRL,
        false
    ));
    assert!(!is_altgr_synthetic_lctrl_scan(
        VK_RCONTROL,
        SCAN_ALTGR_LCTRL,
        true
    ));

    // 1. User binds Right Option on an AltGr layout: synthetic LCtrl (0x21D) + RAlt activates Right Option cleanly.
    let (mut ropt_proc, _) = make_processor("Right Option", false);
    let synth_lctrl_down = ll_down(VK_LCONTROL, SCAN_ALTGR_LCTRL, 0, 1_000);
    let ralt_down = ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED | LLKHF_ALTDOWN, 1_000);
    let synth_lctrl_up = ll_up(VK_LCONTROL, SCAN_ALTGR_LCTRL, 0, 1_600);
    let ralt_up = ll_up(VK_RMENU, 0x38, LLKHF_EXTENDED, 1_600);

    let r1 = ropt_proc.process_ll_event(synth_lctrl_down, 1_000, BASE_MONO_NS, BASE_EPOCH_MS, true);
    assert_eq!(r1.decision.event, None);
    assert_eq!(ropt_proc.modifiers(), ModifierState::EMPTY);

    let r2 = ropt_proc.process_ll_event(ralt_down, 1_000, BASE_MONO_NS, BASE_EPOCH_MS, true);
    assert_eq!(
        r2.decision.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: BASE_EPOCH_MS,
        })
    );
    assert_eq!(ropt_proc.modifiers(), ModifierState::RIGHT_OPTION);

    let r3 = ropt_proc.process_ll_event(
        synth_lctrl_up,
        1_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        true,
    );
    assert_eq!(r3.decision.event, None);

    let r4 = ropt_proc.process_ll_event(
        ralt_up,
        1_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        true,
    );
    assert_eq!(
        r4.decision.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Up,
            at_ms: BASE_EPOCH_MS + 600,
        })
    );
    assert_eq!(ropt_proc.modifiers(), ModifierState::EMPTY);

    // 2. User binds Left Control on an AltGr layout: pressing AltGr must NOT fire Left Control!
    let (mut lctrl_proc, _) = make_processor("Left Control", false);
    let e1 =
        lctrl_proc.process_ll_event(synth_lctrl_down, 1_000, BASE_MONO_NS, BASE_EPOCH_MS, true);
    let e2 = lctrl_proc.process_ll_event(ralt_down, 1_000, BASE_MONO_NS, BASE_EPOCH_MS, true);
    assert_eq!(e1.decision.event, None);
    assert_eq!(e2.decision.event, None);
    assert!(!lctrl_proc.is_active());

    // 3. Real Left Control (0x1D) held while AltGr (0x21D + RAlt) is pressed and released keeps LEFT_CONTROL set.
    let mut decoder = WindowsKeyDecoder::new();
    let _ = decoder.decode(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        2_000,
        2_000,
        true,
    );
    assert_eq!(decoder.modifiers(), ModifierState::LEFT_CONTROL);
    assert_eq!(
        decoder.decode(
            ll_down(VK_LCONTROL, SCAN_ALTGR_LCTRL, 0, 2_200),
            2_200,
            2_200,
            true
        ),
        None
    );
    let _ = decoder.decode(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 2_200),
        2_200,
        2_200,
        true,
    );
    assert_eq!(
        decoder.modifiers(),
        ModifierState::LEFT_CONTROL.union(ModifierState::RIGHT_OPTION)
    );
    assert_eq!(
        decoder.decode(
            ll_up(VK_LCONTROL, SCAN_ALTGR_LCTRL, 0, 2_400),
            2_400,
            2_400,
            true
        ),
        None
    );
    let _ = decoder.decode(
        ll_up(VK_RMENU, 0x38, LLKHF_EXTENDED, 2_400),
        2_400,
        2_400,
        true,
    );
    assert_eq!(
        decoder.modifiers(),
        ModifierState::LEFT_CONTROL,
        "synthetic AltGr LCtrl up must not clear genuinely held physical Left Control"
    );
}

#[test]
fn altgr_fallback_handles_0x1d_paired_lctrl_without_breaking_real_ctrl_alt() {
    // RDP / VM driver sends scanCode 0x1D (not 0x21D) for synthetic AltGr LCtrl at the same tick as RAlt.
    let (mut ropt_proc, _) = make_processor("Right Option", false);
    let r1 = ropt_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    assert_eq!(r1.decision.event, None);
    let r2 = ropt_proc.process_ll_event(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    assert_eq!(
        r2.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down),
        "Right Option must activate cleanly when paired 0x1D AltGr LCtrl is stripped"
    );
    assert_eq!(ropt_proc.modifiers(), ModifierState::RIGHT_OPTION);

    // Repeat of paired synthetic LCtrl while holding AltGr is suppressed.
    let r_rep = ropt_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_500),
        1_500,
        BASE_MONO_NS + 500_000_000,
        BASE_EPOCH_MS + 500,
        true,
    );
    assert_eq!(r_rep.decision.event, None);
    assert_eq!(ropt_proc.modifiers(), ModifierState::RIGHT_OPTION);

    // Paired synthetic LCtrl up then RAlt up.
    let r3 = ropt_proc.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 1_800),
        1_800,
        BASE_MONO_NS + 800_000_000,
        BASE_EPOCH_MS + 800,
        true,
    );
    assert_eq!(r3.decision.event, None);
    let r4 = ropt_proc.process_ll_event(
        ll_up(VK_RMENU, 0x38, LLKHF_EXTENDED, 1_800),
        1_800,
        BASE_MONO_NS + 800_000_000,
        BASE_EPOCH_MS + 800,
        true,
    );
    assert_eq!(r4.decision.event.map(|e| e.kind), Some(HotkeyEventKind::Up));
    assert_eq!(ropt_proc.modifiers(), ModifierState::EMPTY);

    // Subsequent real Left Control works normally and is NOT stuck suppressed!
    let mut decoder = WindowsKeyDecoder::new();
    let _ = decoder.decode(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        1_000,
        true,
    );
    let _ = decoder.decode(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 1_000),
        1_000,
        1_000,
        true,
    );
    // Reverse up order: RAlt up BEFORE paired LCtrl up.
    let _ = decoder.decode(
        ll_up(VK_RMENU, 0x38, LLKHF_EXTENDED, 1_400),
        1_400,
        1_400,
        true,
    );
    assert_eq!(
        decoder.decode(ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 1_401), 1_401, 1_401, true),
        None
    );
    // Real LCtrl press right after works.
    let real_down = decoder
        .decode(
            ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_600),
            1_600,
            1_600,
            true,
        )
        .expect("subsequent real Left Control must decode");
    assert_eq!(real_down.key, PhysicalKey::LeftControl);
    assert_eq!(decoder.modifiers(), ModifierState::LEFT_CONTROL);

    // Genuine Left Control held > 10 ms before Right Alt on an AltGr layout is NOT stripped!
    let (mut combo_proc, _) = make_processor("Control+Option+Space", false);
    let _ = combo_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 3_000),
        3_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    let _ = combo_proc.process_ll_event(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 3_050),
        3_050,
        BASE_MONO_NS + 50_000_000,
        BASE_EPOCH_MS + 50,
        true,
    );
    assert_eq!(
        combo_proc.modifiers(),
        ModifierState::LEFT_CONTROL.union(ModifierState::RIGHT_OPTION)
    );
    let space = combo_proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 3_080),
        3_080,
        BASE_MONO_NS + 80_000_000,
        BASE_EPOCH_MS + 80,
        true,
    );
    assert_eq!(
        space.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(space.decision.swallow);

    // Non-AltGr layout: simultaneous LCtrl (0x1D) + RAlt at the same tick is NOT stripped.
    let mut us_decoder = WindowsKeyDecoder::new();
    let _ = us_decoder.decode(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 4_000),
        4_000,
        4_000,
        false,
    );
    let _ = us_decoder.decode(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 4_000),
        4_000,
        4_000,
        false,
    );
    assert_eq!(
        us_decoder.modifiers(),
        ModifierState::LEFT_CONTROL.union(ModifierState::RIGHT_OPTION)
    );

    // Left Control binding under 0x1D RDP/VM AltGr must never stay stuck in Suppressed.
    let (mut lctrl_proc, _) = make_processor("Left Control", false);
    let _ = lctrl_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 5_000),
        5_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    let _ = lctrl_proc.process_ll_event(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 5_000),
        5_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    let _ = lctrl_proc.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 5_200),
        5_200,
        BASE_MONO_NS + 200_000_000,
        BASE_EPOCH_MS + 200,
        true,
    );
    let _ = lctrl_proc.process_ll_event(
        ll_up(VK_RMENU, 0x38, LLKHF_EXTENDED, 5_200),
        5_200,
        BASE_MONO_NS + 200_000_000,
        BASE_EPOCH_MS + 200,
        true,
    );
    assert!(!lctrl_proc.is_active());
    let next_real_lctrl = lctrl_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 5_600),
        5_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        true,
    );
    assert!(next_real_lctrl.arm_altgr_defer_timer);
    assert_eq!(next_real_lctrl.decision.event, None);
    let flushed = lctrl_proc.flush_deferred_lctrl();
    assert_eq!(
        flushed,
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: BASE_EPOCH_MS + 600,
            },
            BASE_MONO_NS + 600_000_000,
        )),
        "real Left Control press after 0x1D AltGr must activate with its original timestamp"
    );

    // Reconcile on an AltGr layout while AltGr is held must not spuriously inject LEFT_CONTROL.
    let (mut altgr_reconcile, _) = make_processor("Right Option", false);
    let _ = altgr_reconcile.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_ALTGR_LCTRL, 0, 6_000),
        6_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    let _ = altgr_reconcile.process_ll_event(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 6_000),
        6_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    let _ = altgr_reconcile.reconcile(
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        |k| matches!(k, PhysicalKey::RightOption | PhysicalKey::LeftControl),
        true,
        false,
    );
    assert_eq!(altgr_reconcile.modifiers(), ModifierState::RIGHT_OPTION);
    assert!(altgr_reconcile.is_active());
}

#[test]
fn detects_altgr_layouts_and_ignores_unmapped_minus_one_sentinel() {
    // -1 (0xFFFF) has shift byte 0xFF whose bits 0x06 are set — must NEVER count as AltGr!
    assert!(!vk_key_scan_indicates_altgr(-1));
    // Low byte 0xFF or high byte 0xFF invalid sentinel.
    assert!(!vk_key_scan_indicates_altgr(0x06FF_u16 as i16));
    assert!(!vk_key_scan_indicates_altgr(0xFF41_u16 as i16));
    // Normal / Shift / Ctrl / Alt / Shift+Ctrl are NOT AltGr.
    assert!(!vk_key_scan_indicates_altgr(0x0041)); // 'a'
    assert!(!vk_key_scan_indicates_altgr(0x0141)); // Shift+A
    assert!(!vk_key_scan_indicates_altgr(0x0241)); // Ctrl+A
    assert!(!vk_key_scan_indicates_altgr(0x0341)); // Shift+Ctrl+A
    assert!(!vk_key_scan_indicates_altgr(0x0441)); // Alt+A
    // Ctrl+Alt (0x06) and Shift+Ctrl+Alt (0x07) ARE AltGr.
    assert!(vk_key_scan_indicates_altgr(0x0651)); // AltGr+Q ('@' on DE)
    assert!(vk_key_scan_indicates_altgr(0x0745)); // Shift+AltGr+E

    // Simulated US English layout: ASCII chars have shift 0 or 1, non-ASCII returns -1.
    let us_has_altgr = layout_has_altgr_with(|ch| {
        if (0x20..=0x7E).contains(&ch) {
            0x0041 // plain VK, no Ctrl+Alt
        } else {
            -1
        }
    });
    assert!(!us_has_altgr);

    // Simulated German layout: '@' is Ctrl+Alt+Q (0x0651).
    let de_has_altgr = layout_has_altgr_with(|ch| if ch == '@' as u16 { 0x0651 } else { -1 });
    assert!(de_has_altgr);

    // Simulated Polish Programmers layout: 'ą' (0x0105) is Ctrl+Alt+A (0x0641).
    let pl_has_altgr = layout_has_altgr_with(|ch| if ch == 'ą' as u16 { 0x0641 } else { -1 });
    assert!(pl_has_altgr);

    // Simulated UK layout: '€' (0x20AC) is Ctrl+Alt+4 (0x0634).
    let uk_has_altgr = layout_has_altgr_with(|ch| if ch == '€' as u16 { 0x0634 } else { -1 });
    assert!(uk_has_altgr);
}

#[test]
fn tracks_key_repeats_for_combo_escape_and_modifier_auto_repeats() {
    // 1. Combo binding swallows initial press, swallows repeats with is_repeat=true, and clears repeat state on key-up.
    let (mut combo, _) = make_processor("Control+Option+Space", false);
    let _ = combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = combo.process_ll_event(
        ll_down(VK_LMENU, 0x38, LLKHF_ALTDOWN, 1_010),
        1_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );

    let first_down = combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, LLKHF_ALTDOWN, 1_020),
        1_020,
        BASE_MONO_NS + 20_000_000,
        BASE_EPOCH_MS + 20,
        false,
    );
    assert_eq!(
        first_down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(first_down.decision.swallow);

    let repeat1 = combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, LLKHF_ALTDOWN, 1_520),
        1_520,
        BASE_MONO_NS + 520_000_000,
        BASE_EPOCH_MS + 520,
        false,
    );
    assert_eq!(repeat1.decision.event, None);
    assert!(repeat1.decision.swallow);

    let up = combo.process_ll_event(
        ll_up(VK_SPACE, 0x39, LLKHF_ALTDOWN, 1_700),
        1_700,
        BASE_MONO_NS + 700_000_000,
        BASE_EPOCH_MS + 700,
        false,
    );
    assert_eq!(up.decision.event.map(|e| e.kind), Some(HotkeyEventKind::Up));
    assert!(up.decision.swallow);

    // Next Space press must NOT be stuck as is_repeat=true!
    let second_down = combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, LLKHF_ALTDOWN, 2_500),
        2_500,
        BASE_MONO_NS + 1_500_000_000,
        BASE_EPOCH_MS + 1_500,
        false,
    );
    assert_eq!(
        second_down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );

    // 2. Escape repeat emits only one Cancel and never swallows.
    let esc1 = combo.process_ll_event(
        ll_down(VK_ESCAPE, 0x01, 0, 2_600),
        2_600,
        BASE_MONO_NS + 1_600_000_000,
        BASE_EPOCH_MS + 1_600,
        false,
    );
    assert_eq!(
        esc1.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Cancel)
    );
    assert!(!esc1.decision.swallow);
    let esc_rep = combo.process_ll_event(
        ll_down(VK_ESCAPE, 0x01, 0, 3_100),
        3_100,
        BASE_MONO_NS + 2_100_000_000,
        BASE_EPOCH_MS + 2_100,
        false,
    );
    assert_eq!(esc_rep.decision.event, None);
    assert!(!esc_rep.decision.swallow);

    // 3. Holding default Right Control produces Windows WM_KEYDOWN repeats that must not duplicate Down.
    let (mut rctrl, _) = make_processor("Right Control", false);
    let d = rctrl.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 5_000),
        5_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert_eq!(
        d.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(!d.decision.swallow);

    for tick in [5_500_u32, 5_533, 5_566, 5_600] {
        let rep = rctrl.process_ll_event(
            ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, tick),
            tick,
            BASE_MONO_NS + u64::from(tick - 5_000) * 1_000_000,
            BASE_EPOCH_MS + u64::from(tick - 5_000),
            false,
        );
        assert_eq!(rep.decision.event, None);
    }

    let u = rctrl.process_ll_event(
        ll_up(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 6_000),
        6_000,
        BASE_MONO_NS + 1_000_000_000,
        BASE_EPOCH_MS + 1_000,
        false,
    );
    assert_eq!(u.decision.event.map(|e| e.kind), Some(HotkeyEventKind::Up));

    // 4. Double-tap Right Control with auto-repeats during the second press emits Down, Up, DoubleTap, Up.
    let (mut dt_proc, _) = make_processor("Right Control", false);
    let t1_down = dt_proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 10_000),
        10_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let t1_up = dt_proc.process_ll_event(
        ll_up(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 10_100),
        10_100,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    let t2_down = dt_proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 10_250),
        10_250,
        BASE_MONO_NS + 250_000_000,
        BASE_EPOCH_MS + 250,
        false,
    );
    let t2_rep = dt_proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 10_750),
        10_750,
        BASE_MONO_NS + 750_000_000,
        BASE_EPOCH_MS + 750,
        false,
    );
    let t2_up = dt_proc.process_ll_event(
        ll_up(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 10_900),
        10_900,
        BASE_MONO_NS + 900_000_000,
        BASE_EPOCH_MS + 900,
        false,
    );
    assert_eq!(
        t1_down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert_eq!(
        t1_up.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Up)
    );
    assert_eq!(
        t2_down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::DoubleTap)
    );
    assert_eq!(t2_rep.decision.event, None);
    assert_eq!(
        t2_up.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Up)
    );

    // 5. Right Option + Space combo on an AltGr layout swallows Space and releases cleanly.
    let (mut altgr_combo, _) = make_processor("Right Option + Space", false);
    let _ = altgr_combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_ALTGR_LCTRL, 0, 20_000),
        20_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    let _ = altgr_combo.process_ll_event(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED | LLKHF_ALTDOWN, 20_000),
        20_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    let sp_down = altgr_combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, LLKHF_ALTDOWN, 20_050),
        20_050,
        BASE_MONO_NS + 50_000_000,
        BASE_EPOCH_MS + 50,
        true,
    );
    assert_eq!(
        sp_down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(sp_down.decision.swallow);
    // Release AltGr before Space -> Up fires on RAlt release, Space up does not double-emit.
    let _ = altgr_combo.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_ALTGR_LCTRL, 0, 20_400),
        20_400,
        BASE_MONO_NS + 400_000_000,
        BASE_EPOCH_MS + 400,
        true,
    );
    let ralt_rel = altgr_combo.process_ll_event(
        ll_up(VK_RMENU, 0x38, LLKHF_EXTENDED, 20_400),
        20_400,
        BASE_MONO_NS + 400_000_000,
        BASE_EPOCH_MS + 400,
        true,
    );
    assert_eq!(
        ralt_rel.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Up)
    );
    let sp_up = altgr_combo.process_ll_event(
        ll_up(VK_SPACE, 0x39, 0, 20_430),
        20_430,
        BASE_MONO_NS + 430_000_000,
        BASE_EPOCH_MS + 430,
        true,
    );
    assert_eq!(sp_up.decision.event, None);
    assert!(sp_up.decision.swallow);
}

#[test]
fn resolves_windows_tick_timestamps_including_49_day_wraparound_and_rejects_bad_ticks() {
    // Normal event 15 ms old.
    let normal = resolve_windows_event_time(10_000, 10_015, BASE_MONO_NS, BASE_EPOCH_MS);
    assert_eq!(normal.source, WindowsEventTimeSource::TickCount);
    assert_eq!(normal.epoch_ms, BASE_EPOCH_MS - 15);
    assert_eq!(normal.monotonic_ns, BASE_MONO_NS - 15_000_000);

    // 32-bit GetTickCount wraparound: raw = 0xFFFF_FFFC, now = 0x0000_000E -> age = 18 ms.
    let wrapped = resolve_windows_event_time(0xFFFF_FFFC, 0x0000_000E, BASE_MONO_NS, BASE_EPOCH_MS);
    assert_eq!(wrapped.source, WindowsEventTimeSource::TickCount);
    assert_eq!(wrapped.epoch_ms, BASE_EPOCH_MS - 18);
    assert_eq!(wrapped.monotonic_ns, BASE_MONO_NS - 18_000_000);

    // 3-second hold preserves exact 3,000 ms delta on both clocks.
    let down = resolve_windows_event_time(0xFFFF_FE00, 0xFFFF_FE0A, BASE_MONO_NS, BASE_EPOCH_MS);
    let up = resolve_windows_event_time(
        0xFFFF_FE00_u32.wrapping_add(3_000),
        0xFFFF_FE0A_u32.wrapping_add(3_000),
        BASE_MONO_NS + 3_000_000_000,
        BASE_EPOCH_MS + 3_000,
    );
    assert_eq!(up.epoch_ms - down.epoch_ms, 3_000);
    assert_eq!(up.monotonic_ns - down.monotonic_ns, 3_000_000_000);

    // Zero timestamp -> fallback to callback time.
    let zero = resolve_windows_event_time(0, 500, BASE_MONO_NS, BASE_EPOCH_MS);
    assert_eq!(zero.source, WindowsEventTimeSource::CallbackTime);
    assert_eq!(zero.epoch_ms, BASE_EPOCH_MS);
    assert_eq!(zero.monotonic_ns, BASE_MONO_NS);

    // Future timestamp (50 ms ahead) -> fallback to callback time.
    let future = resolve_windows_event_time(10_050, 10_000, BASE_MONO_NS, BASE_EPOCH_MS);
    assert_eq!(future.source, WindowsEventTimeSource::CallbackTime);
    assert_eq!(future.epoch_ms, BASE_EPOCH_MS);
    assert_eq!(future.monotonic_ns, BASE_MONO_NS);

    // Stale timestamp (> 5_000 ms old) -> fallback to callback time.
    let stale = resolve_windows_event_time(10_000, 15_001, BASE_MONO_NS, BASE_EPOCH_MS);
    assert_eq!(stale.source, WindowsEventTimeSource::CallbackTime);
    assert_eq!(stale.epoch_ms, BASE_EPOCH_MS);
    assert_eq!(stale.monotonic_ns, BASE_MONO_NS);
}

#[test]
fn raw_input_witness_detects_silent_hook_death_and_protects_against_false_positives() {
    // Hardware packet filter rejects non-keyboard, null hDevice, overrun MakeCode, VKey 0xFF, and unmapped VKs.
    assert!(!raw_keyboard_packet_is_hardware_key(
        false, true, 0x41, 0x1E
    ));
    assert!(!raw_keyboard_packet_is_hardware_key(
        true, false, 0x41, 0x1E
    ));
    assert!(!raw_keyboard_packet_is_hardware_key(true, true, 0xFF, 0x1E));
    assert!(!raw_keyboard_packet_is_hardware_key(
        true,
        true,
        0x41,
        KEYBOARD_OVERRUN_MAKE_CODE
    ));
    assert!(!raw_keyboard_packet_is_hardware_key(true, true, 0x00, 0x1E));
    assert!(!raw_keyboard_packet_is_hardware_key(true, true, 0xE7, 0x00));
    assert!(!raw_keyboard_packet_is_hardware_key(
        true,
        true,
        VK_MENU_MASK,
        0x00
    ));
    assert!(!raw_keyboard_packet_is_hardware_key(true, true, 0x3A, 0x1E));
    assert!(raw_keyboard_packet_is_hardware_key(true, true, 0x41, 0x1E));
    assert!(raw_keyboard_packet_is_hardware_key(true, true, 0xE2, 0x56));

    let mut tracker = HookHealthTracker::new();

    // Normal healthy typing matched by key, direction, and time.
    for i in 0..10_u64 {
        let key = PhysicalKey::Letter((b'A' + (i as u8)) as char);
        assert!(!tracker.on_ll_hook_event(key, RawKeyTransition::Down, false, 1_000 + i * 50));
        let res = tracker.on_raw_keyboard_event(key, RawKeyTransition::Down, 1_000 + i * 50 + 5);
        assert_eq!(res.decision, WitnessDecision::Healthy);
        assert!(res.matched_ll);
        assert!(!res.confirmed_reenable);
    }

    // Wrong key or wrong direction or expired timestamp (>2000 ms) does NOT match.
    tracker.on_ll_hook_event(
        PhysicalKey::Letter('A'),
        RawKeyTransition::Down,
        false,
        2_000,
    );
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('A'), RawKeyTransition::Up, 2_010)
            .decision,
        WitnessDecision::Watch
    );
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('B'), RawKeyTransition::Down, 2_015)
            .decision,
        WitnessDecision::Watch
    );
    // Stale LL 'A' Down expires after 2_000 ms.
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('A'), RawKeyTransition::Down, 4_500)
            .decision,
        WitnessDecision::ReinstallHook
    );
    assert!(tracker.is_suspected_dead());

    // LL resuming before the posted reinstall runs clears suspected_dead so healthy hook is kept.
    tracker.on_ll_hook_event(
        PhysicalKey::Letter('C'),
        RawKeyTransition::Down,
        false,
        4_550,
    );
    assert!(!tracker.is_suspected_dead());
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('C'), RawKeyTransition::Down, 4_555)
            .decision,
        WitnessDecision::Healthy
    );

    // Injected LL events prove liveness but do not create hardware match entries.
    for i in 0..20_u64 {
        tracker.on_ll_hook_event(
            PhysicalKey::Letter('D'),
            RawKeyTransition::Down,
            true,
            5_000 + i,
        );
    }
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('D'), RawKeyTransition::Down, 5_100)
            .decision,
        WitnessDecision::Watch
    );
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('E'), RawKeyTransition::Down, 5_120)
            .decision,
        WitnessDecision::Watch
    );
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('F'), RawKeyTransition::Down, 5_140)
            .decision,
        WitnessDecision::ReinstallHook
    );

    // Witness reinstall enters AwaitingProof. If packets stay unmatched (elevated window),
    // enters exponential BackedOff (5s -> 10s) and confirms ZERO re-enables.
    tracker.record_reinstall(false, true);
    assert!(tracker.is_awaiting_recovery_proof());
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('G'), RawKeyTransition::Down, 5_200)
            .decision,
        WitnessDecision::Watch
    );
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('H'), RawKeyTransition::Down, 5_220)
            .decision,
        WitnessDecision::Watch
    );
    let backoff1 =
        tracker.on_raw_keyboard_event(PhysicalKey::Letter('I'), RawKeyTransition::Down, 5_240);
    assert_eq!(backoff1.decision, WitnessDecision::SuppressedByCooldown);
    assert!(!backoff1.confirmed_reenable);

    // Still suppressed before 5_000 ms backoff expires (5_240 + 5_000 = 10_240).
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('J'), RawKeyTransition::Down, 10_000)
            .decision,
        WitnessDecision::SuppressedByCooldown
    );
    // Allowed after 5_000 ms backoff expires.
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('K'), RawKeyTransition::Down, 10_240)
            .decision,
        WitnessDecision::ReinstallHook
    );
    tracker.record_reinstall(false, true);
    // Still unmatched -> second unproven attempt doubles backoff to 10_000 ms (10_300 + 10_000 = 20_300).
    let _ = tracker.on_raw_keyboard_event(PhysicalKey::Letter('L'), RawKeyTransition::Down, 10_260);
    let _ = tracker.on_raw_keyboard_event(PhysicalKey::Letter('M'), RawKeyTransition::Down, 10_280);
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('N'), RawKeyTransition::Down, 10_300)
            .decision,
        WitnessDecision::SuppressedByCooldown
    );
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('O'), RawKeyTransition::Down, 16_000)
            .decision,
        WitnessDecision::SuppressedByCooldown
    );
    assert_eq!(
        tracker
            .on_raw_keyboard_event(PhysicalKey::Letter('P'), RawKeyTransition::Down, 20_300)
            .decision,
        WitnessDecision::ReinstallHook
    );

    // When LL+Raw matches again after BackedOff, resets to Normal WITHOUT falsely confirming re-enable.
    tracker.on_ll_hook_event(
        PhysicalKey::Letter('Q'),
        RawKeyTransition::Down,
        false,
        20_400,
    );
    let recovered_from_backoff =
        tracker.on_raw_keyboard_event(PhysicalKey::Letter('Q'), RawKeyTransition::Down, 20_405);
    assert_eq!(recovered_from_backoff.decision, WitnessDecision::Healthy);
    assert!(!recovered_from_backoff.confirmed_reenable);

    // Failed witness reinstall keeps suspected_dead=true and enforces backoff.
    tracker.record_reinstall_failed(20_500, true);
    assert!(tracker.is_suspected_dead());
    assert_eq!(
        tracker.request_immediate_reinstall(20_600),
        WitnessDecision::SuppressedByCooldown
    );
}

#[test]
fn ensure_active_and_witness_update_tap_stats_and_hooks_accurately() {
    let (mut proc, signals) = make_processor("Right Control", false);

    // First LL event triggers first-event hook exactly once.
    let r1 = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 100),
        100,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert!(r1.first_event_triggered);
    assert_eq!(
        signals.take_pending_first_event(),
        Some(HotkeyTimestampUnit::CallbackTime)
    );
    let r2 = proc.process_ll_event(
        ll_up(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 300),
        300,
        BASE_MONO_NS + 200_000_000,
        BASE_EPOCH_MS + 200,
        false,
    );
    assert!(!r2.first_event_triggered);
    assert_eq!(signals.take_pending_first_event(), None);
    // Match the two LL events with their two Raw Input packets.
    assert_eq!(
        proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey: VK_CONTROL as u16,
                make_code: SCAN_LCTRL as u16,
                flags: RI_KEY_E0,
            },
            BASE_MONO_NS + 5_000_000,
            BASE_EPOCH_MS + 5,
            |_| false,
        )
        .witness,
        WitnessDecision::Healthy
    );
    assert_eq!(
        proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey: VK_CONTROL as u16,
                make_code: SCAN_LCTRL as u16,
                flags: RI_KEY_E0 | RI_KEY_BREAK,
            },
            BASE_MONO_NS + 205_000_000,
            BASE_EPOCH_MS + 205,
            |_| false,
        )
        .witness,
        WitnessDecision::Healthy
    );

    // Healthy ensure_active does NOT inflate reenable_count.
    assert_eq!(
        proc.complete_hook_refresh(true, true, false, 400),
        EnsureActiveOutcome::AlreadyEnabled
    );
    assert_eq!(signals.reenable_count(), 0);
    assert_eq!(signals.take_pending_reenable(), None);

    // Direct OS evidence (unhook failure or absent handle) proves the hook was gone -> Reenabled { count: 1 }.
    assert_eq!(
        proc.complete_hook_refresh(true, false, false, 500),
        EnsureActiveOutcome::Reenabled { count: 1 }
    );
    assert_eq!(signals.reenable_count(), 1);
    assert_eq!(signals.take_pending_reenable(), Some(1));

    // Real silent hook eviction: 3 unmatched raw keys trigger reinstall, then LL+Raw resumes and proves recovery -> count: 2!
    for i in 0..3_u64 {
        let res = proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey: u16::from(b'A') + i as u16,
                make_code: 0x1E + i as u16,
                flags: 0,
            },
            BASE_MONO_NS + (700 + i * 20) * 1_000_000,
            BASE_EPOCH_MS + 700 + i * 20,
            |_| false,
        );
        if i == 2 {
            assert_eq!(res.witness, WitnessDecision::ReinstallHook);
            assert!(res.should_reinstall_hook);
        }
    }
    assert!(proc.is_witness_reinstall_still_needed());
    assert_eq!(
        proc.complete_hook_refresh(true, true, true, 750),
        EnsureActiveOutcome::AlreadyEnabled
    );
    assert_eq!(signals.reenable_count(), 1);

    // Next hardware key arrives in BOTH LL and Raw -> proves reinstall worked -> count becomes 2!
    let _ = proc.process_ll_event(
        ll_down(u32::from(b'Z'), 0x2C, 0, 800),
        800,
        BASE_MONO_NS + 800_000_000,
        BASE_EPOCH_MS + 800,
        false,
    );
    let proof = proc.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: u16::from(b'Z'),
            make_code: 0x2C,
            flags: 0,
        },
        BASE_MONO_NS + 805_000_000,
        BASE_EPOCH_MS + 805,
        |_| false,
    );
    assert_eq!(proof.witness, WitnessDecision::Healthy);
    assert_eq!(proof.reenable_confirmed_count, Some(2));
    assert_eq!(signals.reenable_count(), 2);
    assert_eq!(signals.take_pending_reenable(), Some(2));

    // Switching foreground after an unproven witness reinstall clears AwaitingProof so leaving an
    // elevated window does not count a fake re-enable.
    for i in 0..3_u64 {
        let _ = proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey: u16::from(b'K') + i as u16,
                make_code: 0x25 + i as u16,
                flags: 0,
            },
            BASE_MONO_NS + (1_000 + i * 20) * 1_000_000,
            BASE_EPOCH_MS + 1_000 + i * 20,
            |_| false,
        );
    }
    let _ = proc.complete_hook_refresh(true, true, true, 1_050);
    let _ = proc.handle_system_notice(
        SystemNotice::ForegroundChanged,
        BASE_MONO_NS + 1_100_000_000,
        BASE_EPOCH_MS + 1_100,
        |_| false,
        false,
    );
    let _ = proc.process_ll_event(
        ll_down(u32::from(b'M'), 0x32, 0, 1_200),
        1_200,
        BASE_MONO_NS + 1_200_000_000,
        BASE_EPOCH_MS + 1_200,
        false,
    );
    let after_fg = proc.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: u16::from(b'M'),
            make_code: 0x32,
            flags: 0,
        },
        BASE_MONO_NS + 1_205_000_000,
        BASE_EPOCH_MS + 1_205,
        |_| false,
    );
    assert_eq!(after_fg.reenable_confirmed_count, None);
    assert_eq!(signals.reenable_count(), 2);
}

#[test]
fn classifies_session_power_uac_and_foreground_notices_and_reconciles_holds() {
    assert_eq!(
        classify_power_broadcast(PBT_APMSUSPEND_VAL),
        Some(SystemNotice::PowerSuspend)
    );
    assert_eq!(
        classify_power_broadcast(PBT_APMRESUMESUSPEND_VAL),
        Some(SystemNotice::PowerResume)
    );
    assert_eq!(
        classify_power_broadcast(PBT_APMRESUMEAUTOMATIC_VAL),
        Some(SystemNotice::PowerResume)
    );
    assert_eq!(
        classify_wts_session_change(WTS_SESSION_LOCK_VAL),
        Some(SystemNotice::SessionLock)
    );
    assert_eq!(
        classify_wts_session_change(WTS_SESSION_UNLOCK_VAL),
        Some(SystemNotice::SessionUnlock)
    );
    assert_eq!(
        classify_wts_session_change(WTS_CONSOLE_DISCONNECT_VAL),
        Some(SystemNotice::SessionDisconnect)
    );
    assert_eq!(
        classify_wts_session_change(WTS_CONSOLE_CONNECT_VAL),
        Some(SystemNotice::SessionConnect)
    );
    assert_eq!(
        classify_wts_session_change(WTS_REMOTE_DISCONNECT_VAL),
        Some(SystemNotice::SessionDisconnect)
    );
    assert_eq!(
        classify_wts_session_change(WTS_REMOTE_CONNECT_VAL),
        Some(SystemNotice::SessionConnect)
    );
    assert_eq!(
        classify_wts_session_change(WTS_SESSION_LOGOFF_VAL),
        Some(SystemNotice::SessionLogoff)
    );
    assert_eq!(
        classify_wts_session_change(WTS_SESSION_LOGON_VAL),
        Some(SystemNotice::SessionLogon)
    );
    assert_eq!(
        classify_win_event(EVENT_SYSTEM_DESKTOPSWITCH_VAL),
        Some(SystemNotice::DesktopSwitch)
    );
    assert_eq!(
        classify_win_event(EVENT_SYSTEM_FOREGROUND_VAL),
        Some(SystemNotice::ForegroundChanged)
    );

    // Suspend / Lock / Disconnect / Logoff must force-release even if GetAsyncKeyState still sees key down.
    for notice in [
        SystemNotice::PowerSuspend,
        SystemNotice::SessionLock,
        SystemNotice::SessionDisconnect,
        SystemNotice::SessionLogoff,
    ] {
        let (mut proc, signals) = make_processor("Right Control", false);
        let _ = proc.process_ll_event(
            ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 100),
            100,
            BASE_MONO_NS,
            BASE_EPOCH_MS,
            false,
        );
        assert!(proc.is_active());
        assert!(signals.is_shortcut_active());

        let outcome = proc.handle_system_notice(
            notice,
            BASE_MONO_NS + 500_000_000,
            BASE_EPOCH_MS + 500,
            |_| true, // even if OS still reports key down at moment of lock/suspend
            false,
        );
        assert_eq!(
            outcome.release_event,
            Some((
                HotkeyEvent {
                    kind: HotkeyEventKind::Up,
                    at_ms: BASE_EPOCH_MS + 500,
                },
                BASE_MONO_NS + 500_000_000,
            )),
            "expected force-release on {notice:?}"
        );
        assert!(!outcome.should_refresh_hook, "{notice:?}");
        assert!(!proc.is_active());
        assert!(!signals.is_shortcut_active());
        assert_eq!(proc.modifiers(), ModifierState::EMPTY);
    }

    // Resume / Unlock / Connect / Logon request hook + layout refresh, preserve a still-held
    // trigger, and release a hold whose key came up while away.
    for notice in [
        SystemNotice::PowerResume,
        SystemNotice::SessionUnlock,
        SystemNotice::SessionConnect,
        SystemNotice::SessionLogon,
    ] {
        let (mut proc, _) = make_processor("Right Control", false);
        let _ = proc.process_ll_event(
            ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 100),
            100,
            BASE_MONO_NS,
            BASE_EPOCH_MS,
            false,
        );
        let still_held = proc.handle_system_notice(
            notice,
            BASE_MONO_NS + 200_000_000,
            BASE_EPOCH_MS + 200,
            |k| k == PhysicalKey::RightControl,
            false,
        );
        assert_eq!(still_held.release_event, None, "{notice:?}");
        assert!(still_held.should_refresh_hook, "{notice:?}");
        assert!(still_held.should_refresh_layout, "{notice:?}");
        assert!(proc.is_active(), "{notice:?}");

        let released = proc.handle_system_notice(
            notice,
            BASE_MONO_NS + 400_000_000,
            BASE_EPOCH_MS + 400,
            |_| false,
            false,
        );
        assert_eq!(
            released.release_event.map(|(ev, _)| ev.kind),
            Some(HotkeyEventKind::Up),
            "{notice:?}"
        );
        assert!(released.should_refresh_hook, "{notice:?}");
        assert!(!proc.is_active(), "{notice:?}");
        assert_eq!(proc.modifiers(), ModifierState::EMPTY, "{notice:?}");
    }

    // DesktopSwitch (UAC / Ctrl+Alt+Del) always forces a release even if OS still reports the key down.
    let (mut uac_proc, _) = make_processor("Right Control", false);
    let _ = uac_proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 100),
        100,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let released = uac_proc.handle_system_notice(
        SystemNotice::DesktopSwitch,
        BASE_MONO_NS + 200_000_000,
        BASE_EPOCH_MS + 200,
        |k| k == PhysicalKey::RightControl,
        false,
    );
    assert_eq!(
        released.release_event.map(|(ev, _)| ev.kind),
        Some(HotkeyEventKind::Up)
    );
    assert!(!uac_proc.is_active());
    assert_eq!(uac_proc.modifiers(), ModifierState::EMPTY);

    // ForegroundChanged when idle must NOT query GetAsyncKeyState at all.
    let mut queries = 0_u32;
    let idle_fg = uac_proc.handle_system_notice(
        SystemNotice::ForegroundChanged,
        BASE_MONO_NS + 300_000_000,
        BASE_EPOCH_MS + 300,
        |_| {
            queries += 1;
            false
        },
        false,
    );
    assert_eq!(queries, 0, "idle foreground switch must not query keys");
    assert_eq!(
        idle_fg,
        NoticeOutcome {
            release_event: None,
            should_refresh_hook: false,
            should_refresh_layout: true,
        }
    );

    // ForegroundChanged while hold was lost in an elevated window emits Up!
    let _ = uac_proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 500),
        500,
        BASE_MONO_NS + 500_000_000,
        BASE_EPOCH_MS + 500,
        false,
    );
    let elevated_return = uac_proc.handle_system_notice(
        SystemNotice::ForegroundChanged,
        BASE_MONO_NS + 900_000_000,
        BASE_EPOCH_MS + 900,
        |_| false,
        false,
    );
    assert_eq!(
        elevated_return.release_event.map(|(ev, _)| ev.kind),
        Some(HotkeyEventKind::Up)
    );
    assert!(!uac_proc.is_active());
}

#[test]
fn update_binding_and_stop_never_leave_a_hold_stuck_and_respect_lock_contention() {
    let initial =
        validate_windows_binding(&HotkeyBinding::modifier_only(Modifier::RightControl)).unwrap();
    let combo =
        validate_windows_binding(&HotkeyBinding::parse("Control+Option+Space").unwrap()).unwrap();
    let shared = SharedWindowsBinding::new(initial);
    let signals = Arc::new(TapSignals::new());
    let mut proc = WindowsHotkeyProcessor::new(
        initial,
        HotkeyConfig::default(),
        Arc::clone(&signals),
        false,
    );

    assert!(!proc.swallow_enabled());

    // Start holding Right Control.
    let down = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 100),
        100,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert_eq!(
        down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(proc.is_active());
    assert!(signals.is_shortcut_active());

    // Simulate mutex contention during binding update: must not block or drop the pending update.
    let mut guard = shared.compiled.lock().unwrap();
    *guard = combo;
    shared
        .generation
        .fetch_add(1, std::sync::atomic::Ordering::Release);

    let contended =
        proc.try_refresh_binding(&shared, BASE_MONO_NS + 100_000_000, BASE_EPOCH_MS + 100);
    assert_eq!(contended, None);
    assert!(proc.is_active());
    assert!(!proc.swallow_enabled());

    drop(guard);

    // Once lock is free, binding update emits synthetic Up for the active hold and enables swallow for the combo!
    let refreshed =
        proc.try_refresh_binding(&shared, BASE_MONO_NS + 200_000_000, BASE_EPOCH_MS + 200);
    assert_eq!(
        refreshed,
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: BASE_EPOCH_MS + 200,
            },
            BASE_MONO_NS + 200_000_000,
        ))
    );
    assert!(!proc.is_active());
    assert!(!signals.is_shortcut_active());
    assert!(proc.swallow_enabled());

    // Switching again while idle emits NO spurious Up.
    shared.publish(initial);
    let idle_refresh =
        proc.try_refresh_binding(&shared, BASE_MONO_NS + 300_000_000, BASE_EPOCH_MS + 300);
    assert_eq!(idle_refresh, None);
    assert!(!proc.swallow_enabled());

    // Stop / rebuild release helper emits Up iff shortcut was active, and is idempotent.
    assert_eq!(
        emit_release_if_active_at(&signals, BASE_MONO_NS + 400_000_000, BASE_EPOCH_MS + 400),
        None
    );
    signals.set_shortcut_active(true);
    let stop_release =
        emit_release_if_active_at(&signals, BASE_MONO_NS + 500_000_000, BASE_EPOCH_MS + 500);
    assert_eq!(
        stop_release,
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: BASE_EPOCH_MS + 500,
            },
            BASE_MONO_NS + 500_000_000,
        ))
    );
    assert!(!signals.is_shortcut_active());
    assert_eq!(
        emit_release_if_active_at(&signals, BASE_MONO_NS + 600_000_000, BASE_EPOCH_MS + 600),
        None
    );
}

#[test]
fn swallowed_combo_survives_foreground_change_when_async_state_reports_swallowed_key_up() {
    let (mut proc, _) = make_processor("Control+Shift+Space", false);

    let _ = proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = proc.process_ll_event(
        ll_down(VK_LSHIFT, SCAN_LSHIFT, 0, 1_010),
        1_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let down = proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_020),
        1_020,
        BASE_MONO_NS + 20_000_000,
        BASE_EPOCH_MS + 20,
        false,
    );
    assert_eq!(
        down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(down.decision.swallow);
    assert!(proc.is_active());

    // Windows excludes the swallowed Space key-down from GetAsyncKeyState, so async state
    // reports LeftControl and LeftShift down but Space up during a foreground change.
    let fg = proc.handle_system_notice(
        SystemNotice::ForegroundChanged,
        BASE_MONO_NS + 200_000_000,
        BASE_EPOCH_MS + 200,
        |k| matches!(k, PhysicalKey::LeftControl | PhysicalKey::LeftShift),
        false,
    );
    assert_eq!(
        fg.release_event, None,
        "foreground reconcile must not end a swallowed combo hold early"
    );
    assert!(proc.is_active());

    // Auto-repeat of the still-held Space must stay swallowed and must not start a second hold.
    let repeat = proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_520),
        1_520,
        BASE_MONO_NS + 520_000_000,
        BASE_EPOCH_MS + 520,
        false,
    );
    assert_eq!(repeat.decision.event, None);
    assert!(repeat.decision.swallow);
}

#[test]
fn swallowed_combo_keeps_consuming_repeats_and_break_after_modifier_release_or_rebind() {
    // 1. Modifier released before Space: repeats and final Space break must still be swallowed.
    let (mut proc, _) = make_processor("Control+Space", false);
    let _ = proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let down = proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_010),
        1_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    assert_eq!(
        down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(down.decision.swallow);

    let mod_up = proc.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 1_100),
        1_100,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    assert_eq!(
        mod_up.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Up)
    );
    assert!(!proc.is_active());

    let space_repeat = proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_600),
        1_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        false,
    );
    assert_eq!(space_repeat.decision.event, None);
    assert!(
        space_repeat.decision.swallow,
        "repeat of a swallowed key must stay swallowed after modifier release"
    );

    let space_up = proc.process_ll_event(
        ll_up(VK_SPACE, 0x39, 0, 1_700),
        1_700,
        BASE_MONO_NS + 700_000_000,
        BASE_EPOCH_MS + 700,
        false,
    );
    assert_eq!(space_up.decision.event, None);
    assert!(
        space_up.decision.swallow,
        "matching break of a swallowed key must stay swallowed after modifier release"
    );

    // Next fresh Space press without Ctrl is normal typing and must NOT be swallowed.
    let fresh_space = proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_900),
        1_900,
        BASE_MONO_NS + 900_000_000,
        BASE_EPOCH_MS + 900,
        false,
    );
    assert_eq!(fresh_space.decision.event, None);
    assert!(!fresh_space.decision.swallow);

    // 2. Binding changes to modifier-only while Space is held: repeats and break stay swallowed.
    let (mut rebind_proc, _) = make_processor("Control+Space", false);
    let _ = rebind_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        2_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = rebind_proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_010),
        2_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let rctrl_binding =
        validate_windows_binding(&HotkeyBinding::modifier_only(Modifier::RightControl)).unwrap();
    let release = rebind_proc.apply_binding_update(
        rctrl_binding,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
    );
    assert_eq!(release.map(|(ev, _)| ev.kind), Some(HotkeyEventKind::Up));

    let rep_after_rebind = rebind_proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_500),
        2_500,
        BASE_MONO_NS + 500_000_000,
        BASE_EPOCH_MS + 500,
        false,
    );
    assert!(rep_after_rebind.decision.swallow);
    let up_after_rebind = rebind_proc.process_ll_event(
        ll_up(VK_SPACE, 0x39, 0, 2_600),
        2_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        false,
    );
    assert!(up_after_rebind.decision.swallow);
}

#[test]
fn reconcile_never_adds_unseen_modifiers_from_async_key_state() {
    let (mut proc, _) = make_processor("Right Control", false);

    // An injected Left Control press is ignored by the decoder, even though GetAsyncKeyState sees it down.
    let injected_lctrl = ll_down(VK_LCONTROL, SCAN_LCTRL, LLKHF_INJECTED, 1_000);
    let _ = proc.process_ll_event(injected_lctrl, 1_000, BASE_MONO_NS, BASE_EPOCH_MS, false);
    assert_eq!(proc.modifiers(), ModifierState::EMPTY);

    // Reconcile while GetAsyncKeyState reports LeftControl down (e.g. remapper, paste, or stale AltGr).
    let _ = proc.reconcile(
        BASE_MONO_NS + 50_000_000,
        BASE_EPOCH_MS + 50,
        |k| k == PhysicalKey::LeftControl,
        false,
        false,
    );
    assert_eq!(
        proc.modifiers(),
        ModifierState::EMPTY,
        "reconcile must clear keys only and never add unseen modifiers"
    );

    // Physical Right Control must still activate normally.
    let down = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 1_100),
        1_100,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    assert_eq!(
        down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
}

#[test]
fn desktop_switch_always_force_releases_active_hold() {
    let (mut proc, signals) = make_processor("Right Control", false);
    let _ = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 100),
        100,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert!(proc.is_active());

    // Even if OS still reports RightControl down when the out-of-context DesktopSwitch arrives,
    // the hold must end immediately.
    let outcome = proc.handle_system_notice(
        SystemNotice::DesktopSwitch,
        BASE_MONO_NS + 150_000_000,
        BASE_EPOCH_MS + 150,
        |k| k == PhysicalKey::RightControl,
        false,
    );
    assert_eq!(
        outcome.release_event.map(|(ev, _)| ev.kind),
        Some(HotkeyEventKind::Up)
    );
    assert!(!proc.is_active());
    assert!(!signals.is_shortcut_active());
    assert_eq!(proc.modifiers(), ModifierState::EMPTY);
}

#[test]
fn backward_wall_clock_jump_does_not_turn_hold_into_tap_or_double_tap() {
    let (mut proc, _) = make_processor("Right Control", false);

    let down = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 10_000),
        10_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS + 10_000,
        false,
    );
    assert_eq!(
        down.decision.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: BASE_EPOCH_MS + 10_000,
        })
    );

    // Wall clock jumps backward 5 seconds during a 1-second hold (1000 ms > 300 ms max tap).
    let up = proc.process_ll_event(
        ll_up(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 11_000),
        11_000,
        BASE_MONO_NS + 1_000_000_000,
        BASE_EPOCH_MS + 6_000,
        false,
    );
    assert_eq!(
        up.decision.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Up,
            at_ms: BASE_EPOCH_MS + 6_000,
        })
    );

    // Pressing again 150 ms later must emit Down, NOT DoubleTap.
    let next = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 11_150),
        11_150,
        BASE_MONO_NS + 1_150_000_000,
        BASE_EPOCH_MS + 6_150,
        false,
    );
    assert_eq!(
        next.decision.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: BASE_EPOCH_MS + 6_150,
        })
    );
    assert_eq!(down.time_source, WindowsEventTimeSource::TickCount);
    assert_eq!(
        proc.first_event_time_source(),
        Some(WindowsEventTimeSource::TickCount)
    );

    // Forward wall-clock jump during a genuine quick double-tap still detects DoubleTap.
    let (mut dt_proc, _) = make_processor("Right Control", false);
    let _ = dt_proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 0),
        10_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert_eq!(
        dt_proc.first_event_time_source(),
        Some(WindowsEventTimeSource::CallbackTime)
    );
    let _ = dt_proc.process_ll_event(
        ll_up(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 10_100),
        10_100,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 10_100,
        false,
    );
    let second = dt_proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 10_220),
        10_220,
        BASE_MONO_NS + 220_000_000,
        BASE_EPOCH_MS + 20_220,
        false,
    );
    assert_eq!(
        second.decision.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::DoubleTap,
            at_ms: BASE_EPOCH_MS + 20_220,
        })
    );
}

#[test]
fn raw_input_break_for_active_binding_key_ends_hold_and_requests_repair_immediately() {
    // 1. Modifier-only hold: hook dies after Down; a single Raw Input break ends the hold at once.
    let (mut proc, signals) = make_processor("Right Control", false);
    let down = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert_eq!(
        down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(proc.is_active());

    // Raw Input delivers the matching make, then hook dies, then Raw Input delivers the break.
    let raw_down = proc.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: VK_CONTROL as u16,
            make_code: SCAN_LCTRL as u16,
            flags: RI_KEY_E0,
        },
        BASE_MONO_NS + 1_000_000,
        BASE_EPOCH_MS + 1,
        |k| k == PhysicalKey::RightControl,
    );
    assert_eq!(raw_down.release_event, None);
    assert!(!raw_down.should_reinstall_hook);

    let raw_up = proc.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: VK_CONTROL as u16,
            make_code: SCAN_LCTRL as u16,
            flags: RI_KEY_E0 | RI_KEY_BREAK,
        },
        BASE_MONO_NS + 400_000_000,
        BASE_EPOCH_MS + 400,
        |_| true, // even if GetAsyncKeyState lags behind the raw break
    );
    assert_eq!(
        raw_up.release_event,
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: BASE_EPOCH_MS + 400,
            },
            BASE_MONO_NS + 400_000_000,
        ))
    );
    assert!(raw_up.should_reinstall_hook);
    assert!(!proc.is_active());
    assert!(!signals.is_shortcut_active());

    // A follow-up hold timer tick or reconcile emits no duplicate Up.
    let dup = proc.reconcile(
        BASE_MONO_NS + 650_000_000,
        BASE_EPOCH_MS + 650,
        |_| false,
        false,
        false,
    );
    assert_eq!(dup, None);

    // 2. Swallowed combo hold: Space break in Raw Input ends the hold even though async state is false.
    let (mut combo, _) = make_processor("Control+Shift+Space", false);
    let _ = combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        2_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = combo.process_ll_event(
        ll_down(VK_LSHIFT, SCAN_LSHIFT, 0, 2_010),
        2_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let _ = combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_020),
        2_020,
        BASE_MONO_NS + 20_000_000,
        BASE_EPOCH_MS + 20,
        false,
    );
    let _ = combo.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: VK_SPACE as u16,
            make_code: 0x39,
            flags: 0,
        },
        BASE_MONO_NS + 21_000_000,
        BASE_EPOCH_MS + 21,
        |k| matches!(k, PhysicalKey::LeftControl | PhysicalKey::LeftShift),
    );
    assert!(combo.is_active());

    let space_raw_up = combo.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: VK_SPACE as u16,
            make_code: 0x39,
            flags: RI_KEY_BREAK,
        },
        BASE_MONO_NS + 500_000_000,
        BASE_EPOCH_MS + 500,
        |k| matches!(k, PhysicalKey::LeftControl | PhysicalKey::LeftShift),
    );
    assert_eq!(
        space_raw_up.release_event.map(|(ev, _)| ev.kind),
        Some(HotkeyEventKind::Up)
    );
    assert!(space_raw_up.should_reinstall_hook);
    assert!(!combo.is_active());
}

#[test]
fn rapid_binding_publishes_never_apply_the_same_binding_twice() {
    let initial =
        validate_windows_binding(&HotkeyBinding::modifier_only(Modifier::RightControl)).unwrap();
    let binding_a =
        validate_windows_binding(&HotkeyBinding::parse("Control+Space").unwrap()).unwrap();
    let binding_b =
        validate_windows_binding(&HotkeyBinding::modifier_only(Modifier::LeftControl)).unwrap();

    let shared = Arc::new(SharedWindowsBinding::new(initial));
    let signals = Arc::new(TapSignals::new());
    let mut proc = WindowsHotkeyProcessor::new(
        initial,
        HotkeyConfig::default(),
        Arc::clone(&signals),
        false,
    );

    // Publish A then B before the processor refreshes; generation is bumped under the write lock
    // and reread under the read guard, so one refresh catches up to B and a second refresh is a no-op.
    shared.publish(binding_a);
    shared.publish(binding_b);

    let first = proc.try_refresh_binding(&shared, BASE_MONO_NS, BASE_EPOCH_MS);
    assert_eq!(first, None);

    // Start a hold under B (Left Control).
    let down = proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    assert_eq!(
        down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(proc.is_active());

    // A second refresh must NOT re-apply B or cut off the hold.
    let second = proc.try_refresh_binding(&shared, BASE_MONO_NS + 20_000_000, BASE_EPOCH_MS + 20);
    assert_eq!(second, None);
    assert!(proc.is_active());

    // Concurrent publish stress test: holding compiled lock observes generation always matching the published value.
    let writer_shared = Arc::clone(&shared);
    let writer = std::thread::spawn(move || {
        for i in 0..500_u32 {
            let next = if i % 2 == 0 { binding_a } else { binding_b };
            writer_shared.publish(next);
        }
    });
    let mut last_gen = shared.generation.load(std::sync::atomic::Ordering::Acquire);
    while !writer.is_finished() {
        if let Ok(guard) = shared.compiled.try_lock() {
            let gen_now = shared.generation.load(std::sync::atomic::Ordering::Acquire);
            assert!(gen_now >= last_gen);
            last_gen = gen_now;
            drop(guard);
        }
    }
    writer.join().unwrap();
}

#[test]
fn begin_stop_rejects_new_presses_while_still_consuming_swallowed_key_break() {
    let (mut proc, _) = make_processor("Right Control", false);
    proc.begin_stop();

    let press = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert_eq!(press.decision.event, None);
    assert!(!proc.is_active());

    // Swallowed combo active when stop begins: repeats and break stay swallowed, no new Down.
    let (mut combo, _) = make_processor("Control+Space", false);
    let _ = combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        2_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_010),
        2_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    assert!(combo.is_active());

    combo.begin_stop();
    let rep = combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_500),
        2_500,
        BASE_MONO_NS + 500_000_000,
        BASE_EPOCH_MS + 500,
        false,
    );
    assert_eq!(rep.decision.event, None);
    assert!(rep.decision.swallow);

    let up = combo.process_ll_event(
        ll_up(VK_SPACE, 0x39, 0, 2_600),
        2_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        false,
    );
    assert_eq!(up.decision.event.map(|e| e.kind), Some(HotkeyEventKind::Up));
    assert!(up.decision.swallow);
    assert!(!combo.is_active());

    // Subsequent press after stop produces nothing.
    let after = combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_700),
        2_700,
        BASE_MONO_NS + 700_000_000,
        BASE_EPOCH_MS + 700,
        false,
    );
    assert_eq!(after.decision.event, None);
    assert!(!after.decision.swallow);

    // CallbackDeliveryGate suppresses queued Down/DoubleTap once stop begins without emitting an
    // orphan Up, and guarantees an already-delivered hold gets exactly one Up.
    let signals = TapSignals::new();
    let gate = CallbackDeliveryGate::new();
    assert!(!gate.should_deliver(HotkeyEventKind::Down, true));
    assert!(!gate.should_deliver(HotkeyEventKind::DoubleTap, true));
    assert_eq!(
        gate.take_stop_release(&signals, BASE_MONO_NS, BASE_EPOCH_MS),
        None
    );

    assert!(gate.should_deliver(HotkeyEventKind::Down, false));
    assert_eq!(
        gate.take_stop_release(&signals, BASE_MONO_NS + 10_000_000, BASE_EPOCH_MS + 10)
            .map(|(ev, _)| ev.kind),
        Some(HotkeyEventKind::Up)
    );
    assert_eq!(
        gate.take_stop_release(&signals, BASE_MONO_NS + 20_000_000, BASE_EPOCH_MS + 20),
        None
    );

    // If Up was already delivered while stopping, take_stop_release emits no duplicate Up.
    assert!(gate.should_deliver(HotkeyEventKind::Down, false));
    assert!(gate.should_deliver(HotkeyEventKind::Up, true));
    assert_eq!(
        gate.take_stop_release(&signals, BASE_MONO_NS + 30_000_000, BASE_EPOCH_MS + 30),
        None
    );
}

#[test]
fn witness_handles_burst_over_eight_keys_without_false_reinstall() {
    let (mut proc, signals) = make_processor("Right Control", false);

    // 15 hardware LL key-downs arrive before their 15 Raw Input packets are drained.
    for i in 0..15_u32 {
        let vk = u32::from(b'A') + i;
        let _ = proc.process_ll_event(
            ll_down(vk, 0x1E + i, 0, 1_000 + i),
            1_000 + i,
            BASE_MONO_NS + u64::from(i) * 1_000_000,
            BASE_EPOCH_MS + u64::from(i),
            false,
        );
    }

    for i in 0..15_u32 {
        let vk = (u32::from(b'A') + i) as u16;
        let raw = proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey: vk,
                make_code: (0x1E + i) as u16,
                flags: 0,
            },
            BASE_MONO_NS + u64::from(20 + i) * 1_000_000,
            BASE_EPOCH_MS + u64::from(20 + i),
            |_| false,
        );
        assert_eq!(
            raw.witness,
            WitnessDecision::Healthy,
            "raw packet #{i} in a 15-key healthy burst must match its LL event"
        );
        assert!(!raw.should_reinstall_hook);
    }
    assert_eq!(signals.reenable_count(), 0);
}

#[test]
fn witness_does_not_count_unproven_reinstall_or_single_unmatched_ensure_active() {
    let (mut proc, signals) = make_processor("Right Control", false);

    // 1. One unmatched raw packet before explicit ensure_active must NOT count as Reenabled.
    let single = proc.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: u16::from(b'A'),
            make_code: 0x1E,
            flags: 0,
        },
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        |_| false,
    );
    assert_eq!(single.witness, WitnessDecision::Watch);
    assert_eq!(
        proc.complete_hook_refresh(true, true, false, 100),
        EnsureActiveOutcome::AlreadyEnabled,
        "explicit ensure_active must not treat one unmatched packet as a dead hook"
    );
    assert_eq!(signals.reenable_count(), 0);

    // 2. Elevated foreground / swallowing hook: 3 unmatched packets trigger one reinstall,
    //    then packets stay unmatched -> must back off and count ZERO re-enables!
    for i in 0..3_u64 {
        let _ = proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey: u16::from(b'A') + i as u16,
                make_code: 0x1E + i as u16,
                flags: 0,
            },
            BASE_MONO_NS + (1_000 + i * 20) * 1_000_000,
            BASE_EPOCH_MS + 1_000 + i * 20,
            |_| false,
        );
    }
    assert_eq!(
        proc.complete_hook_refresh(true, true, true, 1_060),
        EnsureActiveOutcome::AlreadyEnabled,
        "witness reinstall must wait for LL+Raw recovery proof before counting re-enable"
    );
    assert_eq!(signals.reenable_count(), 0);

    // Packets continue staying unmatched (elevated window): still zero re-enables, and backs off.
    for i in 0..3_u64 {
        let res = proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey: u16::from(b'D') + i as u16,
                make_code: 0x20 + i as u16,
                flags: 0,
            },
            BASE_MONO_NS + (1_200 + i * 20) * 1_000_000,
            BASE_EPOCH_MS + 1_200 + i * 20,
            |_| false,
        );
        if i == 2 {
            assert_eq!(res.witness, WitnessDecision::SuppressedByCooldown);
            assert!(!res.should_reinstall_hook);
        }
    }
    assert_eq!(signals.reenable_count(), 0);
}

#[test]
fn altgr_over_rdp_with_left_control_binding_emits_zero_ctrl_events_even_across_tick_boundary() {
    // 1. Left Control binding on AltGr layout: RDP 0x1D LCtrl + VK_RMENU straddling a 15.6 ms tick (+16 ms)
    //    must emit ZERO events for either Ctrl edge (never Down+Up that would start Toggle recording).
    let (mut lctrl_proc, _) = make_processor("Left Control", false);

    let r1 = lctrl_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    assert_eq!(
        r1.decision.event, None,
        "ambiguous 0x1D Left Control must be deferred on AltGr layout when binding involves left Control"
    );

    let r2 = lctrl_proc.process_ll_event(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 1_016),
        1_016,
        BASE_MONO_NS + 16_000_000,
        BASE_EPOCH_MS + 16,
        true,
    );
    assert_eq!(r2.decision.event, None);
    assert_eq!(lctrl_proc.modifiers(), ModifierState::RIGHT_OPTION);
    assert!(!lctrl_proc.is_active());

    let r3 = lctrl_proc.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 1_150),
        1_150,
        BASE_MONO_NS + 150_000_000,
        BASE_EPOCH_MS + 150,
        true,
    );
    assert_eq!(r3.decision.event, None);

    let r4 = lctrl_proc.process_ll_event(
        ll_up(VK_RMENU, 0x38, LLKHF_EXTENDED, 1_166),
        1_166,
        BASE_MONO_NS + 166_000_000,
        BASE_EPOCH_MS + 166,
        true,
    );
    assert_eq!(r4.decision.event, None);
    assert_eq!(lctrl_proc.modifiers(), ModifierState::EMPTY);

    // 2. Right Option binding on AltGr layout: RDP 0x1D LCtrl + VK_RMENU at +16 ms must still pair!
    let (mut ropt_proc, _) = make_processor("Right Option", false);
    let _ = ropt_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        2_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    let ralt = ropt_proc.process_ll_event(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 2_016),
        2_016,
        BASE_MONO_NS + 16_000_000,
        BASE_EPOCH_MS + 16,
        true,
    );
    assert_eq!(
        ralt.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down),
        "Right Option must activate cleanly when RDP AltGr pair straddles a 15.6 ms tick"
    );
    assert_eq!(ropt_proc.modifiers(), ModifierState::RIGHT_OPTION);
}

#[test]
fn altgr_deferral_preserves_timestamps_quick_taps_combos_and_adds_no_delay_for_other_bindings() {
    // 1. Quick Left Control tap (20 ms) on AltGr layout flushes Down with original timestamp then emits Up.
    let (mut lctrl, _) = make_processor("Left Control", false);
    let d1 = lctrl.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    assert!(d1.arm_altgr_defer_timer);
    assert_eq!(d1.ordered_events(), [None, None]);

    let u1 = lctrl.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 1_020),
        1_020,
        BASE_MONO_NS + 20_000_000,
        BASE_EPOCH_MS + 20,
        true,
    );
    assert!(u1.cancel_altgr_defer_timer);
    assert_eq!(
        u1.ordered_events(),
        [
            Some((
                HotkeyEvent {
                    kind: HotkeyEventKind::Down,
                    at_ms: BASE_EPOCH_MS,
                },
                BASE_MONO_NS,
            )),
            Some((
                HotkeyEvent {
                    kind: HotkeyEventKind::Up,
                    at_ms: BASE_EPOCH_MS + 20,
                },
                BASE_MONO_NS + 20_000_000,
            )),
        ]
    );

    // Second tap within 350 ms still recognizes DoubleTap when flushed!
    let _ = lctrl.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_150),
        1_150,
        BASE_MONO_NS + 150_000_000,
        BASE_EPOCH_MS + 150,
        true,
    );
    let dt = lctrl.flush_deferred_lctrl();
    assert_eq!(
        dt,
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::DoubleTap,
                at_ms: BASE_EPOCH_MS + 150,
            },
            BASE_MONO_NS + 150_000_000,
        ))
    );

    // 2. Control+Space on AltGr layout: Left Control deferred, then Space 10 ms later flushes LCtrl and fires immediately.
    let (mut combo, _) = make_processor("Control+Space", false);
    let c1 = combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        2_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    assert!(c1.arm_altgr_defer_timer);
    let c2 = combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_010),
        2_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        true,
    );
    assert!(c2.cancel_altgr_defer_timer);
    assert_eq!(
        c2.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(c2.decision.swallow);

    // 3. Binding that does not involve left Control adds NO delay on AltGr layout.
    let (mut rctrl, _) = make_processor("Right Control", false);
    let non_left = rctrl.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 3_000),
        3_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        true,
    );
    assert!(!non_left.arm_altgr_defer_timer);
    assert!(!rctrl.has_pending_deferred_lctrl());
    assert_eq!(rctrl.modifiers(), ModifierState::LEFT_CONTROL);

    // 4. LayoutAltGrCache tracks foreground HKL switches and on_layout_refreshed flushes non-AltGr immediately.
    assert!(event_needs_layout_check(ll_down(
        VK_LCONTROL,
        SCAN_LCTRL,
        0,
        1
    )));
    assert!(event_needs_layout_check(ll_down(
        VK_RMENU,
        0x38,
        LLKHF_EXTENDED,
        1
    )));
    assert!(!event_needs_layout_check(ll_down(
        VK_LCONTROL,
        SCAN_ALTGR_LCTRL,
        0,
        1
    )));
    assert!(!event_needs_layout_check(ll_down(VK_SPACE, 0x39, 0, 1)));

    let mut cache = LayoutAltGrCache::new(0x0409, false); // US
    assert_eq!(
        cache.check_hkl(0x0409),
        LayoutLookup::Known { has_altgr: false }
    );
    assert_eq!(cache.check_hkl(0x0407), LayoutLookup::NeedsRefresh); // switched to DE in-place
    cache.record_probed(0x0407, true);
    assert_eq!(
        cache.check_hkl(0x0407),
        LayoutLookup::Known { has_altgr: true }
    );
    // Switching back to already-probed US hits cache with no probe needed.
    assert_eq!(
        cache.check_hkl(0x0409),
        LayoutLookup::Known { has_altgr: false }
    );

    // Deferred LCtrl triggered while layout HKL was unprobed flushes immediately once probed as non-AltGr.
    let (mut unknown_lctrl, _) = make_processor("Left Control", false);
    let pending = unknown_lctrl.process_ll_event_with_layout_lookup(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 4_000),
        4_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        LayoutLookup::NeedsRefresh,
    );
    assert!(pending.arm_altgr_defer_timer);
    assert_eq!(pending.decision.event, None);
    let flushed_us = unknown_lctrl.on_layout_refreshed(false);
    assert_eq!(
        flushed_us,
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::Down,
                at_ms: BASE_EPOCH_MS,
            },
            BASE_MONO_NS,
        ))
    );
}

#[test]
fn menu_mask_triggers_for_alt_and_win_bindings_and_swallowed_alt_win_combos_only() {
    // 1. Combo with Alt whose key is swallowed -> needs_menu_mask = true.
    let (mut alt_combo, _) = make_processor("Control+Option+Space", false);
    let _ = alt_combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = alt_combo.process_ll_event(
        ll_down(VK_LMENU, 0x38, LLKHF_ALTDOWN, 1_010),
        1_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let sp = alt_combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, LLKHF_ALTDOWN, 1_020),
        1_020,
        BASE_MONO_NS + 20_000_000,
        BASE_EPOCH_MS + 20,
        false,
    );
    assert!(sp.decision.swallow);
    assert!(sp.needs_menu_mask);

    // 2. Combo with Win whose key is swallowed -> needs_menu_mask = true.
    let (mut win_combo, _) = make_processor("Command+Shift+Space", false);
    let _ = win_combo.process_ll_event(
        ll_down(VK_LWIN, 0x5B, LLKHF_EXTENDED, 2_000),
        2_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = win_combo.process_ll_event(
        ll_down(VK_LSHIFT, SCAN_LSHIFT, 0, 2_010),
        2_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let wsp = win_combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_020),
        2_020,
        BASE_MONO_NS + 20_000_000,
        BASE_EPOCH_MS + 20,
        false,
    );
    assert!(wsp.decision.swallow);
    assert!(wsp.needs_menu_mask);

    // 3. Alt-only and Win-only bindings -> needs_menu_mask = true on press, false on release.
    let (mut alt_only, _) = make_processor("Right Option", false);
    let ad = alt_only.process_ll_event(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED | LLKHF_ALTDOWN, 3_000),
        3_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert!(ad.needs_menu_mask);
    let au = alt_only.process_ll_event(
        ll_up(VK_RMENU, 0x38, LLKHF_EXTENDED, 3_200),
        3_200,
        BASE_MONO_NS + 200_000_000,
        BASE_EPOCH_MS + 200,
        false,
    );
    assert!(!au.needs_menu_mask);

    let (mut win_only, _) = make_processor("Left Command", false);
    let wd = win_only.process_ll_event(
        ll_down(VK_LWIN, 0x5B, LLKHF_EXTENDED, 4_000),
        4_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert!(wd.needs_menu_mask);

    // 4. Right Control and Control+Shift+Space do NOT trigger menu mask.
    let (mut rctrl, _) = make_processor("Right Control", false);
    let rc = rctrl.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 5_000),
        5_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert!(!rc.needs_menu_mask);

    let (mut cs_space, _) = make_processor("Control+Shift+Space", false);
    let _ = cs_space.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 6_000),
        6_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = cs_space.process_ll_event(
        ll_down(VK_LSHIFT, SCAN_LSHIFT, 0, 6_010),
        6_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let csp = cs_space.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 6_020),
        6_020,
        BASE_MONO_NS + 20_000_000,
        BASE_EPOCH_MS + 20,
        false,
    );
    assert!(csp.decision.swallow);
    assert!(!csp.needs_menu_mask);

    // 5. The tagged 0xE8 menu mask event is ignored by our own hook and rejected as a raw hardware key.
    let mut mask_ev = ll_down(u32::from(VK_MENU_MASK), 0, LLKHF_INJECTED, 7_000);
    mask_ev.extra_info = INPUT_MARKER;
    assert_eq!(
        filter_ll_event(mask_ev.extra_info, mask_ev.flags, true),
        EventFilterOutcome::IgnoreMarker
    );
    assert_eq!(
        decode_raw_keyboard_packet(RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: VK_MENU_MASK,
            make_code: 0,
            flags: 0,
        }),
        None
    );
}

#[test]
fn overrun_make_code_and_unmapped_raw_packets_are_ignored_by_witness() {
    let (mut proc, _) = make_processor("Right Control", false);

    // Overrun packet with valid VKey ('A') but MakeCode 0xFF must be completely ignored.
    for i in 0..5_u64 {
        let res = proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey: u16::from(b'A'),
                make_code: KEYBOARD_OVERRUN_MAKE_CODE,
                flags: 0,
            },
            BASE_MONO_NS + i * 10_000_000,
            BASE_EPOCH_MS + i * 10,
            |_| false,
        );
        assert!(res.ignored);
        assert!(!res.should_reinstall_hook);
    }

    // Unmapped VKeys (0x00, 0xE7 VK_PACKET, 0xE8 mask, 0x3A unassigned, 0xFF) are ignored.
    for vkey in [0x00_u16, 0x01, 0x3A, 0xE7, VK_MENU_MASK, 0xFF] {
        let res = proc.process_raw_keyboard_packet(
            RawKeyboardPacket {
                is_keyboard_type: true,
                has_device: true,
                vkey,
                make_code: 0x1E,
                flags: 0,
            },
            BASE_MONO_NS + 100_000_000,
            BASE_EPOCH_MS + 100,
            |_| false,
        );
        assert!(res.ignored, "vkey 0x{vkey:02X} must be ignored");
        assert!(!res.should_reinstall_hook);
    }
    assert!(!proc.is_witness_reinstall_still_needed());
}

#[test]
fn callback_panic_does_not_drop_remaining_events_and_class_init_retries_after_failure() {
    let mut delivered = Vec::new();
    deliver_event_batch([1_u32, 2, 3], |item| {
        if item == 1 {
            panic!("simulated callback panic");
        }
        delivered.push(item);
    });
    assert_eq!(delivered, vec![2, 3]);

    let cache = RetryUntilOkOnce::new();
    let mut attempts = 0_u32;
    let first: Result<(), u32> = cache.get_or_try_init(|| {
        attempts += 1;
        Err(1410)
    });
    assert_eq!(first, Err(1410));
    assert_eq!(attempts, 1);

    // Failed registration must NOT be cached: next attempt retries and succeeds.
    let second: Result<(), u32> = cache.get_or_try_init(|| {
        attempts += 1;
        Ok(())
    });
    assert_eq!(second, Ok(()));
    assert_eq!(attempts, 2);

    // Successful registration IS cached: closure does not run again.
    let third: Result<(), u32> = cache.get_or_try_init(|| {
        attempts += 1;
        Err(999)
    });
    assert_eq!(third, Ok(()));
    assert_eq!(attempts, 2);
}

#[test]
fn thread_stop_joins_prompt_thread_detaches_on_timeout_and_never_self_joins() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    // 1. Cooperative thread exits promptly -> Joined.
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let stop_bg = Arc::clone(&stop);
    let done_bg = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        while !stop_bg.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(2));
        }
        done_bg.store(true, Ordering::Release);
    });
    let outcome = wait_and_join_thread(handle, Duration::from_secs(1), |step| {
        stop.store(true, Ordering::Release);
        if done.load(Ordering::Acquire) {
            return true;
        }
        std::thread::sleep(step.min(Duration::from_millis(2)));
        done.load(Ordering::Acquire)
    });
    assert_eq!(outcome, ThreadStopOutcome::Joined);

    // 2. Wedged thread past deadline -> DetachedTimedOut promptly without hanging.
    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let wedged = std::thread::spawn(move || {
        let _ = gate_rx.recv();
    });
    let started = Instant::now();
    let timed_out = wait_and_join_thread(wedged, Duration::from_millis(40), |step| {
        std::thread::sleep(step);
        false
    });
    assert_eq!(timed_out, ThreadStopOutcome::DetachedTimedOut);
    assert!(started.elapsed() < Duration::from_millis(500));
    drop(gate_tx);

    // 3. Stopping from inside the listener thread itself -> DetachedSelfThread, no deadlock.
    let (handle_tx, handle_rx) = std::sync::mpsc::channel::<std::thread::JoinHandle<()>>();
    let (res_tx, res_rx) = std::sync::mpsc::channel::<ThreadStopOutcome>();
    let self_thread = std::thread::spawn(move || {
        let own_handle = handle_rx.recv().unwrap();
        let outcome = wait_and_join_thread(own_handle, Duration::from_secs(1), |_| false);
        let _ = res_tx.send(outcome);
    });
    handle_tx.send(self_thread).unwrap();
    assert_eq!(
        res_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        ThreadStopOutcome::DetachedSelfThread
    );
}

#[test]
fn raw_input_ownership_coordinates_process_owner_and_never_removes_another_windows_registration() {
    let hwnd_a = 0x1000_usize;
    let hwnd_b = 0x2000_usize;
    let shell_hwnd = 0x9000_usize;

    assert_eq!(
        inspect_keyboard_raw_input_ownership(&[], hwnd_a),
        RawInputOwnership::Unregistered
    );
    assert_eq!(
        inspect_keyboard_raw_input_ownership(
            &[RawInputRegistrationEntry {
                usage_page: HID_USAGE_PAGE_GENERIC,
                usage: HID_USAGE_GENERIC_KEYBOARD,
                hwnd_target: hwnd_a,
            }],
            hwnd_a
        ),
        RawInputOwnership::OwnedBySelf
    );
    assert_eq!(
        inspect_keyboard_raw_input_ownership(
            &[RawInputRegistrationEntry {
                usage_page: HID_USAGE_PAGE_GENERIC,
                usage: HID_USAGE_GENERIC_KEYBOARD,
                hwnd_target: shell_hwnd,
            }],
            hwnd_a
        ),
        RawInputOwnership::OwnedByOther(shell_hwnd)
    );

    let registry = RawInputOwnerRegistry::new();

    // Listener A claims Raw Input.
    let mut reg_calls = 0_u32;
    assert_eq!(
        registry.try_claim(hwnd_a, RawInputOwnership::Unregistered, || {
            reg_calls += 1;
            true
        }),
        RawInputClaimOutcome::Claimed
    );
    assert_eq!(reg_calls, 1);

    // Listener B sees A owns it and does NOT clobber A's registration.
    assert_eq!(
        registry.try_claim(hwnd_b, RawInputOwnership::Unregistered, || {
            reg_calls += 1;
            true
        }),
        RawInputClaimOutcome::OwnedByOther
    );
    assert_eq!(reg_calls, 1);

    // If an external shell displaced A, A's stop MUST NOT call RIDEV_REMOVE!
    let mut unreg_calls = 0_u32;
    assert!(!registry.release_if_owned(
        hwnd_a,
        RawInputOwnership::OwnedByOther(shell_hwnd),
        || unreg_calls += 1,
    ));
    assert_eq!(unreg_calls, 0);

    // Once shell clears it and A released ownership, B can claim it and remove only its own.
    assert_eq!(
        registry.try_claim(hwnd_b, RawInputOwnership::Unregistered, || {
            reg_calls += 1;
            true
        }),
        RawInputClaimOutcome::Claimed
    );
    assert_eq!(reg_calls, 2);
    assert!(registry.release_if_owned(hwnd_b, RawInputOwnership::OwnedBySelf, || unreg_calls += 1));
    assert_eq!(unreg_calls, 1);

    // If external shell owns Raw Input at OS level, listener does not overwrite it.
    assert_eq!(
        registry.try_claim(hwnd_a, RawInputOwnership::OwnedByOther(shell_hwnd), || {
            reg_calls += 1;
            true
        }),
        RawInputClaimOutcome::OwnedByOther
    );
    assert_eq!(reg_calls, 2);
}

#[test]
fn windows_health_tracks_registrations_hook_error_time_source_and_ignored_injected_binding_matches()
{
    let health = WindowsHealthSignals::new();
    assert_eq!(health.snapshot(), WindowsHotkeyHealth::default());

    health.set_keyboard_hook_live(true);
    health.set_raw_input_registered(true);
    health.set_witness_is_raw_input_target(true);
    health.set_wts_session_registered(false);
    health.set_power_notify_registered(true);
    health.set_desktop_win_event_registered(true);
    health.set_foreground_win_event_registered(true);
    health.record_hook_install_error(1428);
    health.record_first_event_time_source(WindowsEventTimeSource::TickCount);
    // Subsequent time source updates do not overwrite the first-event source.
    health.record_first_event_time_source(WindowsEventTimeSource::CallbackTime);
    assert_eq!(health.record_ignored_injected_binding_event(), 1);

    let snap = health.snapshot();
    assert!(snap.keyboard_hook_live);
    assert!(snap.raw_input_registered);
    assert!(snap.witness_is_raw_input_target);
    assert!(!snap.wts_session_registered);
    assert!(snap.power_notify_registered);
    assert!(snap.desktop_win_event_registered);
    assert!(snap.foreground_win_event_registered);
    assert_eq!(snap.ignored_injected_binding_events, 1);
    assert_eq!(snap.last_hook_install_error, Some(1428));
    assert_eq!(
        snap.first_event_time_source,
        Some(WindowsEventTimeSource::TickCount)
    );

    health.clear_live_registrations();
    let stopped = health.snapshot();
    assert!(!stopped.keyboard_hook_live);
    assert!(!stopped.raw_input_registered);
    assert!(!stopped.witness_is_raw_input_target);
    assert_eq!(stopped.last_hook_install_error, Some(1428));
    assert_eq!(stopped.ignored_injected_binding_events, 1);

    // Processor counts ignored injected presses that match a modifier-only binding (e.g. Parsec/Synergy),
    // skips repeats and non-matching keys, and never counts Onset's own INPUT_MARKER events.
    let (mut mod_proc, _) = make_processor("Right Control", false);
    let r1 = mod_proc.process_ll_event(
        ll_down(
            VK_RCONTROL,
            SCAN_LCTRL,
            LLKHF_EXTENDED | LLKHF_INJECTED,
            100,
        ),
        100,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert!(r1.ignored);
    assert!(r1.ignored_injected_matched_binding);
    // Repeat while injected modifier is held does not double-count.
    let r1_rep = mod_proc.process_ll_event(
        ll_down(
            VK_RCONTROL,
            SCAN_LCTRL,
            LLKHF_EXTENDED | LLKHF_INJECTED,
            150,
        ),
        150,
        BASE_MONO_NS + 50_000_000,
        BASE_EPOCH_MS + 50,
        false,
    );
    assert!(!r1_rep.ignored_injected_matched_binding);
    let _ = mod_proc.process_ll_event(
        ll_up(
            VK_RCONTROL,
            SCAN_LCTRL,
            LLKHF_EXTENDED | LLKHF_INJECTED,
            200,
        ),
        200,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    // Non-matching injected key does not increment count.
    let other = mod_proc.process_ll_event(
        ll_down(u32::from(b'A'), 0x1E, LLKHF_INJECTED, 250),
        250,
        BASE_MONO_NS + 150_000_000,
        BASE_EPOCH_MS + 150,
        false,
    );
    assert!(!other.ignored_injected_matched_binding);
    assert_eq!(mod_proc.ignored_injected_binding_events(), 1);

    // Combo binding: injected Ctrl+V matches once; plain injected V or INPUT_MARKER Ctrl+V does not.
    let (mut combo_proc, _) = make_processor("Control+V", false);
    let plain_v = combo_proc.process_ll_event(
        ll_down(u32::from(b'V'), 0x2F, LLKHF_INJECTED, 300),
        300,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert!(!plain_v.ignored_injected_matched_binding);

    let _ = combo_proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, LLKHF_INJECTED, 400),
        400,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    let inj_combo = combo_proc.process_ll_event(
        ll_down(u32::from(b'V'), 0x2F, LLKHF_INJECTED, 410),
        410,
        BASE_MONO_NS + 110_000_000,
        BASE_EPOCH_MS + 110,
        false,
    );
    assert!(inj_combo.ignored);
    assert!(inj_combo.ignored_injected_matched_binding);
    assert_eq!(combo_proc.ignored_injected_binding_events(), 1);

    let mut marker_v = ll_down(u32::from(b'V'), 0x2F, LLKHF_INJECTED, 420);
    marker_v.extra_info = INPUT_MARKER;
    let marker_res = combo_proc.process_ll_event(
        marker_v,
        420,
        BASE_MONO_NS + 120_000_000,
        BASE_EPOCH_MS + 120,
        false,
    );
    assert!(marker_res.ignored);
    assert!(!marker_res.ignored_injected_matched_binding);
    assert_eq!(combo_proc.ignored_injected_binding_events(), 1);
}

#[test]
fn decoder_populates_distinct_monotonic_and_epoch_timestamps_on_key_inputs() {
    let mut decoder = WindowsKeyDecoder::new();

    let ctrl = decoder
        .decode(
            ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
            12_345,
            BASE_EPOCH_MS + 10,
            false,
        )
        .expect("Left Control down");
    assert_eq!(ctrl.monotonic_ms, 12_345);
    assert_eq!(ctrl.epoch_ms, BASE_EPOCH_MS + 10);
    assert!(!ctrl.is_repeat);

    let space_down = decoder
        .decode(
            ll_down(VK_SPACE, 0x39, 0, 1_020),
            12_365,
            BASE_EPOCH_MS + 30,
            false,
        )
        .expect("Space down");
    assert_eq!(space_down.monotonic_ms, 12_365);
    assert_eq!(space_down.epoch_ms, BASE_EPOCH_MS + 30);
    assert!(!space_down.is_repeat);

    let space_rep = decoder
        .decode(
            ll_down(VK_SPACE, 0x39, 0, 1_520),
            12_865,
            BASE_EPOCH_MS - 5_000,
            false,
        )
        .expect("Space repeat");
    assert_eq!(space_rep.monotonic_ms, 12_865);
    assert_eq!(space_rep.epoch_ms, BASE_EPOCH_MS - 5_000);
    assert!(space_rep.is_repeat);

    let space_up = decoder
        .decode(
            ll_up(VK_SPACE, 0x39, 0, 1_600),
            12_945,
            BASE_EPOCH_MS - 4_920,
            false,
        )
        .expect("Space up");
    assert_eq!(space_up.monotonic_ms, 12_945);
    assert_eq!(space_up.epoch_ms, BASE_EPOCH_MS - 4_920);
    assert!(!space_up.is_repeat);

    // AltGr 0x1D rollback pair carries both timestamps on both emitted inputs.
    let mut altgr_decoder = WindowsKeyDecoder::new();
    let _ = altgr_decoder.decode_inputs(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        20_000,
        BASE_EPOCH_MS + 100,
        true,
    );
    let pair = altgr_decoder.decode_inputs(
        ll_down(VK_RMENU, 0x38, LLKHF_EXTENDED, 2_010),
        20_010,
        BASE_EPOCH_MS + 110,
        true,
    );
    match pair {
        DecodedKeyInputs::Two(rollback, ralt) => {
            assert_eq!(rollback.key, PhysicalKey::LeftControl);
            assert_eq!(rollback.monotonic_ms, 20_010);
            assert_eq!(rollback.epoch_ms, BASE_EPOCH_MS + 110);
            assert_eq!(ralt.key, PhysicalKey::RightOption);
            assert_eq!(ralt.monotonic_ms, 20_010);
            assert_eq!(ralt.epoch_ms, BASE_EPOCH_MS + 110);
        }
        other => panic!("expected AltGr rollback pair, got {other:?}"),
    }
}

#[test]
fn shared_binding_try_publish_leaves_old_binding_and_hold_intact_on_notify_error() {
    let initial =
        validate_windows_binding(&HotkeyBinding::modifier_only(Modifier::RightControl)).unwrap();
    let next = validate_windows_binding(&HotkeyBinding::parse("Control+Space").unwrap()).unwrap();
    let shared = Arc::new(SharedWindowsBinding::new(initial));
    let signals = Arc::new(TapSignals::new());
    let mut proc = WindowsHotkeyProcessor::new(
        initial,
        HotkeyConfig::default(),
        Arc::clone(&signals),
        false,
    );

    // Start an active hold on Right Control.
    let down = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 100),
        100,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert_eq!(
        down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(proc.is_active());

    // Simulate PostMessageW failing: try_publish must NOT publish the new binding or bump generation.
    let err = shared
        .try_publish(next, || Err::<(), _>("post failed"))
        .unwrap_err();
    assert_eq!(err, "post failed");
    assert_eq!(
        shared.generation.load(std::sync::atomic::Ordering::Acquire),
        0
    );
    assert_eq!(*shared.compiled.lock().unwrap(), initial);

    // Neither try_refresh_binding nor refresh_binding sees a change; active hold stays intact.
    assert_eq!(
        proc.try_refresh_binding(&shared, BASE_MONO_NS + 50_000_000, BASE_EPOCH_MS + 50),
        None
    );
    assert_eq!(
        proc.refresh_binding(&shared, BASE_MONO_NS + 60_000_000, BASE_EPOCH_MS + 60),
        None
    );
    assert!(proc.is_active());
    assert!(!proc.swallow_enabled());

    // Releasing Right Control still emits Up for the original binding.
    let up = proc.process_ll_event(
        ll_up(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 400),
        400,
        BASE_MONO_NS + 300_000_000,
        BASE_EPOCH_MS + 300,
        false,
    );
    assert_eq!(up.decision.event.map(|e| e.kind), Some(HotkeyEventKind::Up));
    assert!(!proc.is_active());

    // Start a second hold, then publish with a concurrent listener wakeup that calls
    // refresh_binding BEFORE notify() returns: refresh_binding must wait for the lock and see `next`.
    let _ = proc.process_ll_event(
        ll_down(VK_RCONTROL, SCAN_LCTRL, LLKHF_EXTENDED, 500),
        500,
        BASE_MONO_NS + 400_000_000,
        BASE_EPOCH_MS + 400,
        false,
    );
    assert!(proc.is_active());

    let (wake_tx, wake_rx) = std::sync::mpsc::channel::<()>();
    let shared_for_listener = Arc::clone(&shared);
    let listener_thread = std::thread::spawn(move || {
        wake_rx.recv().unwrap();
        let release = proc.refresh_binding(
            &shared_for_listener,
            BASE_MONO_NS + 500_000_000,
            BASE_EPOCH_MS + 500,
        );
        (release, proc.swallow_enabled(), proc.is_active())
    });

    shared
        .try_publish(next, || {
            wake_tx.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
            Ok::<(), ()>(())
        })
        .unwrap();

    let (release, swallow_enabled, still_active) = listener_thread.join().unwrap();
    assert_eq!(
        release,
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: BASE_EPOCH_MS + 500,
            },
            BASE_MONO_NS + 500_000_000,
        ))
    );
    assert!(swallow_enabled);
    assert!(!still_active);
    assert_eq!(
        shared.generation.load(std::sync::atomic::Ordering::Acquire),
        1
    );
}

#[test]
fn combo_suppressed_state_handles_re_pressed_modifier_missed_key_up_and_reconcile() {
    // 1. Modifier lifts first -> Suppressed: re-pressing Ctrl while Space repeats must stay
    //    swallowed and never start a second hold, even after a foreground reconcile where
    //    GetAsyncKeyState reports the swallowed Space as up.
    let (mut proc, _) = make_processor("Control+Space", false);
    let _ = proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let down = proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_010),
        1_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    assert_eq!(
        down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(down.decision.swallow);

    let ctrl_up = proc.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 1_200),
        1_200,
        BASE_MONO_NS + 200_000_000,
        BASE_EPOCH_MS + 200,
        false,
    );
    assert_eq!(
        ctrl_up.decision.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Up,
            at_ms: BASE_EPOCH_MS + 200,
        })
    );
    assert!(!proc.is_active());

    // Foreground reconcile while Space is still physically held (GetAsyncKeyState returns false).
    let fg = proc.handle_system_notice(
        SystemNotice::ForegroundChanged,
        BASE_MONO_NS + 250_000_000,
        BASE_EPOCH_MS + 250,
        |_| false,
        false,
    );
    assert_eq!(fg.release_event, None);

    // User presses Ctrl back down while Space is still held -> Space auto-repeat must stay
    // swallowed and must NOT start a second recording.
    let _ = proc.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_300),
        1_300,
        BASE_MONO_NS + 300_000_000,
        BASE_EPOCH_MS + 300,
        false,
    );
    let rep_with_ctrl = proc.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_510),
        1_510,
        BASE_MONO_NS + 510_000_000,
        BASE_EPOCH_MS + 510,
        false,
    );
    assert_eq!(rep_with_ctrl.decision.event, None);
    assert!(rep_with_ctrl.decision.swallow);
    assert!(!proc.is_active());

    let space_up = proc.process_ll_event(
        ll_up(VK_SPACE, 0x39, 0, 1_600),
        1_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        false,
    );
    assert_eq!(space_up.decision.event, None);
    assert!(space_up.decision.swallow);

    // 2. Modifier release missed during hold -> reconcile emits Up with epoch_ms and transitions
    //    shared state machine to Suppressed while keeping Space tracked so repeats stay swallowed.
    let (mut missed_mod, _) = make_processor("Control+Space", false);
    let _ = missed_mod.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        2_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = missed_mod.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_010),
        2_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let rec = missed_mod.reconcile(
        BASE_MONO_NS + 300_000_000,
        BASE_EPOCH_MS + 300,
        |_| false, // LeftControl is up; GetAsyncKeyState also reports swallowed Space as up
        false,
        false,
    );
    assert_eq!(
        rec,
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: BASE_EPOCH_MS + 300,
            },
            BASE_MONO_NS + 300_000_000,
        ))
    );
    assert!(!missed_mod.is_active());
    let rep_after_rec = missed_mod.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_510),
        2_510,
        BASE_MONO_NS + 510_000_000,
        BASE_EPOCH_MS + 510,
        false,
    );
    assert_eq!(rep_after_rec.decision.event, None);
    assert!(rep_after_rec.decision.swallow);
    let up_after_rec = missed_mod.process_ll_event(
        ll_up(VK_SPACE, 0x39, 0, 2_600),
        2_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        false,
    );
    assert_eq!(up_after_rec.decision.event, None);
    assert!(up_after_rec.decision.swallow);

    // 3. Space key-up missed while Suppressed (Raw Input sees unmatched Space break, no reconcile):
    //    a fresh Control+Space press starts a new hold instead of looking like a repeat.
    let (mut missed_up_combo, _) = make_processor("Control+Space", false);
    let _ = missed_up_combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 3_000),
        3_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = missed_up_combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 3_010),
        3_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let _ = missed_up_combo.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 3_100),
        3_100,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    let _ = missed_up_combo.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: VK_SPACE as u16,
            make_code: 0x39,
            flags: RI_KEY_BREAK,
        },
        BASE_MONO_NS + 150_000_000,
        BASE_EPOCH_MS + 150,
        |_| false,
    );
    let _ = missed_up_combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 3_500),
        3_500,
        BASE_MONO_NS + 500_000_000,
        BASE_EPOCH_MS + 500,
        false,
    );
    let fresh_hold = missed_up_combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 3_510),
        3_510,
        BASE_MONO_NS + 510_000_000,
        BASE_EPOCH_MS + 510,
        false,
    );
    assert_eq!(
        fresh_hold.decision.event,
        Some(HotkeyEvent {
            kind: HotkeyEventKind::Down,
            at_ms: BASE_EPOCH_MS + 510,
        })
    );
    assert!(fresh_hold.decision.swallow);
    assert!(missed_up_combo.is_active());

    // 4. Space key-up missed while Suppressed (Raw Input sees unmatched Space break, no reconcile):
    //    a fresh plain Space press passes through BOTH KeyDown and KeyUp without swallowing either.
    let (mut missed_up_plain, _) = make_processor("Control+Space", false);
    let _ = missed_up_plain.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 4_000),
        4_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = missed_up_plain.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 4_010),
        4_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let _ = missed_up_plain.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 4_100),
        4_100,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    let _ = missed_up_plain.process_raw_keyboard_packet(
        RawKeyboardPacket {
            is_keyboard_type: true,
            has_device: true,
            vkey: VK_SPACE as u16,
            make_code: 0x39,
            flags: RI_KEY_BREAK,
        },
        BASE_MONO_NS + 150_000_000,
        BASE_EPOCH_MS + 150,
        |_| false,
    );
    let plain_down = missed_up_plain.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 4_500),
        4_500,
        BASE_MONO_NS + 500_000_000,
        BASE_EPOCH_MS + 500,
        false,
    );
    assert_eq!(plain_down.decision.event, None);
    assert!(!plain_down.decision.swallow);
    let plain_up = missed_up_plain.process_ll_event(
        ll_up(VK_SPACE, 0x39, 0, 4_580),
        4_580,
        BASE_MONO_NS + 580_000_000,
        BASE_EPOCH_MS + 580,
        false,
    );
    assert_eq!(plain_up.decision.event, None);
    assert!(
        !plain_up.decision.swallow,
        "plain Space KeyUp after pass-through KeyDown must not be swallowed"
    );
}

#[test]
fn is_repeat_stays_accurate_across_swallowed_key_hook_reinstall_and_binding_update() {
    // 1. Key held across a hook reinstall (swallowed combo active, swallowed combo suppressed,
    //    and non-swallowed key): repeats must keep is_repeat=true and never start a second hold
    //    or duplicate Cancel.
    let (mut reinstall_active, _) = make_processor("Control+Space", false);
    let _ = reinstall_active.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 1_000),
        1_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = reinstall_active.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_010),
        1_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let _ = reinstall_active.complete_hook_refresh(true, true, false, 500_200);
    assert_eq!(
        reinstall_active.reconcile(
            BASE_MONO_NS + 200_000_000,
            BASE_EPOCH_MS + 200,
            |k| k == PhysicalKey::LeftControl, // GetAsyncKeyState misses swallowed Space
            false,
            false,
        ),
        None
    );
    let rep_after_reinstall = reinstall_active.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 1_510),
        1_510,
        BASE_MONO_NS + 510_000_000,
        BASE_EPOCH_MS + 510,
        false,
    );
    assert_eq!(rep_after_reinstall.decision.event, None);
    assert!(rep_after_reinstall.decision.swallow);
    assert!(reinstall_active.is_active());

    // Swallowed combo in Suppressed across hook reinstall: re-pressing Ctrl + Space repeat
    // must NOT look like a fresh key-down and start a second hold.
    let (mut reinstall_suppressed, _) = make_processor("Control+Space", false);
    let _ = reinstall_suppressed.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_000),
        2_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = reinstall_suppressed.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_010),
        2_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    let _ = reinstall_suppressed.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 2_100),
        2_100,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        false,
    );
    let _ = reinstall_suppressed.complete_hook_refresh(true, true, false, 500_200);
    assert_eq!(
        reinstall_suppressed.reconcile(
            BASE_MONO_NS + 200_000_000,
            BASE_EPOCH_MS + 200,
            |_| false, // Ctrl is up, GetAsyncKeyState misses swallowed Space
            false,
            false,
        ),
        None
    );
    let _ = reinstall_suppressed.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 2_250),
        2_250,
        BASE_MONO_NS + 250_000_000,
        BASE_EPOCH_MS + 250,
        false,
    );
    let rep_in_suppressed = reinstall_suppressed.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 2_510),
        2_510,
        BASE_MONO_NS + 510_000_000,
        BASE_EPOCH_MS + 510,
        false,
    );
    assert_eq!(
        rep_in_suppressed.decision.event, None,
        "Space repeat after hook reinstall in Suppressed must not start a second hold"
    );
    assert!(rep_in_suppressed.decision.swallow);
    assert!(!reinstall_suppressed.is_active());

    // Non-swallowed key (Escape) held across hook reinstall keeps is_repeat=true.
    let (mut reinstall_esc, _) = make_processor("Right Control", false);
    let esc_down = reinstall_esc.process_ll_event(
        ll_down(VK_ESCAPE, 0x01, 0, 3_000),
        3_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    assert_eq!(
        esc_down.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Cancel)
    );
    let _ = reinstall_esc.complete_hook_refresh(true, true, false, 500_100);
    let _ = reinstall_esc.reconcile(
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        |k| k == PhysicalKey::Escape,
        false,
        false,
    );
    let esc_rep = reinstall_esc.process_ll_event(
        ll_down(VK_ESCAPE, 0x01, 0, 3_500),
        3_500,
        BASE_MONO_NS + 500_000_000,
        BASE_EPOCH_MS + 500,
        false,
    );
    assert_eq!(
        esc_rep.decision.event, None,
        "Escape repeat after hook reinstall must not emit a duplicate Cancel"
    );

    // 2. Key held across a binding update:
    //    2a. Rebind Control+Space -> Option+Space while Space is held (swallowed), followed by
    //        WM_APP_BINDING_UPDATED's reconcile: Space repeat with Option held must NOT start a hold.
    let initial_combo =
        validate_windows_binding(&HotkeyBinding::parse("Control+Space").unwrap()).unwrap();
    let next_combo =
        validate_windows_binding(&HotkeyBinding::parse("Option+Space").unwrap()).unwrap();
    let shared = SharedWindowsBinding::new(initial_combo);
    let signals = Arc::new(TapSignals::new());
    let mut rebind_combo = WindowsHotkeyProcessor::new(
        initial_combo,
        HotkeyConfig::default(),
        Arc::clone(&signals),
        false,
    );

    let _ = rebind_combo.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 4_000),
        4_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let _ = rebind_combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 4_010),
        4_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    assert!(rebind_combo.is_active());

    shared.publish(next_combo);
    let rel =
        rebind_combo.refresh_binding(&shared, BASE_MONO_NS + 100_000_000, BASE_EPOCH_MS + 100);
    assert_eq!(rel.map(|(ev, _)| ev.kind), Some(HotkeyEventKind::Up));
    let _ = rebind_combo.reconcile(
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        |k| k == PhysicalKey::LeftControl, // GetAsyncKeyState misses swallowed Space
        false,
        false,
    );

    // Switch modifier from LeftControl to LeftOption while keeping Space held down.
    let _ = rebind_combo.process_ll_event(
        ll_up(VK_LCONTROL, SCAN_LCTRL, 0, 4_150),
        4_150,
        BASE_MONO_NS + 150_000_000,
        BASE_EPOCH_MS + 150,
        false,
    );
    let _ = rebind_combo.process_ll_event(
        ll_down(VK_LMENU, 0x38, LLKHF_ALTDOWN, 4_160),
        4_160,
        BASE_MONO_NS + 160_000_000,
        BASE_EPOCH_MS + 160,
        false,
    );
    let rep_under_new_binding = rebind_combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, LLKHF_ALTDOWN, 4_510),
        4_510,
        BASE_MONO_NS + 510_000_000,
        BASE_EPOCH_MS + 510,
        false,
    );
    assert_eq!(
        rep_under_new_binding.decision.event, None,
        "Space repeat held across binding update must not trigger the new Option+Space binding"
    );
    assert!(rep_under_new_binding.decision.swallow);
    assert!(!rebind_combo.is_active());

    let space_up = rebind_combo.process_ll_event(
        ll_up(VK_SPACE, 0x39, LLKHF_ALTDOWN, 4_600),
        4_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        false,
    );
    assert_eq!(space_up.decision.event, None);
    assert!(space_up.decision.swallow);

    // Next fresh Space press with Option held starts a recording cleanly.
    let fresh_new = rebind_combo.process_ll_event(
        ll_down(VK_SPACE, 0x39, LLKHF_ALTDOWN, 4_700),
        4_700,
        BASE_MONO_NS + 700_000_000,
        BASE_EPOCH_MS + 700,
        false,
    );
    assert_eq!(
        fresh_new.decision.event.map(|e| e.kind),
        Some(HotkeyEventKind::Down)
    );
    assert!(fresh_new.decision.swallow);

    //    2b. Rebind Right Control -> Control+Space while non-swallowed LeftControl + Space are
    //        held: reconcile keeps Space in decoder (GetAsyncKeyState is true), Space repeat does
    //        not trigger a hold, and Space Up passes through because Space Down was not swallowed.
    let (mut non_swallowed_rebind, _) = make_processor("Right Control", false);
    let _ = non_swallowed_rebind.process_ll_event(
        ll_down(VK_LCONTROL, SCAN_LCTRL, 0, 5_000),
        5_000,
        BASE_MONO_NS,
        BASE_EPOCH_MS,
        false,
    );
    let initial_space = non_swallowed_rebind.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 5_010),
        5_010,
        BASE_MONO_NS + 10_000_000,
        BASE_EPOCH_MS + 10,
        false,
    );
    assert!(!initial_space.decision.swallow);

    let _ = non_swallowed_rebind.apply_binding_update(
        initial_combo,
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
    );
    let _ = non_swallowed_rebind.reconcile(
        BASE_MONO_NS + 100_000_000,
        BASE_EPOCH_MS + 100,
        |k| matches!(k, PhysicalKey::LeftControl | PhysicalKey::Space),
        false,
        false,
    );
    let rep_non_swallowed = non_swallowed_rebind.process_ll_event(
        ll_down(VK_SPACE, 0x39, 0, 5_510),
        5_510,
        BASE_MONO_NS + 510_000_000,
        BASE_EPOCH_MS + 510,
        false,
    );
    assert_eq!(rep_non_swallowed.decision.event, None);
    assert!(!non_swallowed_rebind.is_active());
    let up_non_swallowed = non_swallowed_rebind.process_ll_event(
        ll_up(VK_SPACE, 0x39, 0, 5_600),
        5_600,
        BASE_MONO_NS + 600_000_000,
        BASE_EPOCH_MS + 600,
        false,
    );
    assert_eq!(up_non_swallowed.decision.event, None);
    assert!(
        !up_non_swallowed.decision.swallow,
        "Space KeyUp must pass through when initial Space KeyDown was not swallowed"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn platform_listener_validate_and_update_binding_agree_with_windows_validation() {
    use inflect_core::HotkeyListener;
    use inflect_platform::PlatformHotkeyListener;

    let mut listener = PlatformHotkeyListener::new();
    let cases = [
        HotkeyBinding::fn_key(),
        HotkeyBinding::parse("Fn+Space").unwrap(),
        HotkeyBinding::parse("Control+Fn+A").unwrap(),
        HotkeyBinding {
            modifiers: vec![Modifier::Control],
            key: Some("pgup".to_owned()),
        },
        HotkeyBinding {
            modifiers: Vec::new(),
            key: Some("Space".to_owned()),
        },
        HotkeyBinding::modifier_only(Modifier::RightControl),
        HotkeyBinding::parse("Control+Option+Space").unwrap(),
        HotkeyBinding::parse("F12").unwrap(),
    ];

    for binding in &cases {
        let expected = validate_windows_binding(binding).map(|_| ());
        let validated = listener.validate_binding(binding);
        let updated = listener.update_binding(binding);
        assert_eq!(
            validated.is_ok(),
            expected.is_ok(),
            "validate_binding disagreed for {binding:?}: got {validated:?}, expected {expected:?}"
        );
        assert_eq!(
            updated.is_ok(),
            expected.is_ok(),
            "stopped update_binding disagreed for {binding:?}: got {updated:?}, expected {expected:?}"
        );
    }
}
