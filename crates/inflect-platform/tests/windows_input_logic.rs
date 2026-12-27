// Failure modes covered:
// 1. GetAsyncKeyState low-bit (0x0001, "pressed since last call") is misread as currently held down, adding needless latency or spurious key-ups.
// 2. Waiting for modifier release sleeps even when no interfering modifier is held, or loops past the bounded timeout.
// 3. Synthetic key events omit `INPUT_MARKER` in `dwExtraInfo`, causing the shortcut listener to react to Onset's own paste.
// 4. Held Win/Alt keys are released before Ctrl down (triggering Start Menu or window menu bar), held Shift-only after Ctrl down, held Ctrl gets released, or AltGr Right Alt is released after Ctrl down.
// 5. Partial SendInput leaves synthetic key-downs stuck or reads stale GetLastError on a positive short count.
// 6. UIPI check fails to block Medium->High or AccessDenied, or restores over a silently dropped Unknown-UIPI paste.
// 7. Paste steps run out of order (modifiers polled after clipboard write, restore timer started before SendInput, foreground HWND or clipboard generation not rechecked before SendInput).
// 9. The taskbar is the foreground window after a tray click, the paste goes there and is reported as inserted while the text is lost; or the user's focus moves while the clipboard is being rechecked and the chord is sent anyway.
// 8. Failed write after EmptyClipboard loses the snapshot, private copy cancels a real restore, elevated target double-writes with engine fallback, or app paste profiles send the wrong chord/restore policy.

use inflect_core::{DeliveryOutcome, InflectError, PasteBehavior, Result};
use inflect_platform::windows::INPUT_MARKER;
use inflect_platform::windows::clipboard_logic::{
    CF_UNICODETEXT, CapturedFormat, ClipboardContent, ClipboardSnapshot, RestoreSchedule,
    RestoreStateMachine, SnapshotCompleteness, WriteOptions, encode_utf16_clipboard,
};
use inflect_platform::windows::input_logic::{
    ClipboardLock, ClipboardWriteError, DeliveryBackend, DeliveryConfig, ELEVATED_TARGET_ERROR,
    ForegroundTarget, INTEGRITY_HIGH, KeyAction, MODIFIER_POLL_INTERVAL, MODIFIER_RELEASE_TIMEOUT,
    ModifierSnapshot, PasteChord, PasteProfile, RestorePolicy, SHELL_TARGET_ERROR, SelfPrivilege,
    TargetTokenProbe, UipiAccess, VK_INSERT, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V, build_paste_key_sequence_for,
    deliver_with_backend, evaluate_uipi_access, paste_and_put_back_with_backend,
    paste_profile_for_exe, send_actions_with, unmatched_key_ups,
    wait_for_modifier_release_for_chord,
};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const INTEGRITY_LOW: u32 = 0x1000;
const INTEGRITY_MEDIUM: u32 = 0x2000;
const INTEGRITY_SYSTEM: u32 = 0x4000;
const INTEGRITY_PROTECTED: u32 = 0x5000;

fn ctrl_v(held: ModifierSnapshot) -> Vec<KeyAction> {
    build_paste_key_sequence_for(held, PasteChord::CtrlV, false)
}

fn config() -> DeliveryConfig<'static> {
    DeliveryConfig {
        restore_delay: Duration::from_millis(250),
        modifier_timeout: Duration::from_millis(20),
        modifier_poll_interval: Duration::from_millis(5),
        pasteboard_base_dir: Path::new("/tmp/onset-deliver-test"),
        pasteboard_env: None,
    }
}

/// The keys of a sequence, each with whether it comes up and whether it is an extended key.
fn keys(sequence: &[KeyAction]) -> Vec<(u16, bool, bool)> {
    sequence
        .iter()
        .map(|action| (action.vk, action.key_up, action.extended))
        .collect()
}

#[test]
fn modifier_snapshot_checks_high_bit_only_and_ignores_low_bit() {
    let low_bit_only = ModifierSnapshot::from_async_states(|_| 0x0001);
    assert_eq!(low_bit_only, ModifierSnapshot::default());
    assert!(!low_bit_only.has_interfering_modifiers_for(PasteChord::CtrlV));

    let ctrl_only = ModifierSnapshot::from_async_states(|vk| {
        if vk == VK_LCONTROL || vk == VK_RCONTROL {
            -32768
        } else {
            0x0001
        }
    });
    assert!(ctrl_only.lctrl && ctrl_only.rctrl);
    assert!(!ctrl_only.has_interfering_modifiers_for(PasteChord::CtrlV));
    assert!(ctrl_only.has_interfering_modifiers_for(PasteChord::ShiftInsert));

    let shift_only = ModifierSnapshot {
        lshift: true,
        ..ModifierSnapshot::default()
    };
    assert!(shift_only.has_interfering_modifiers_for(PasteChord::CtrlV));
    assert!(!shift_only.has_interfering_modifiers_for(PasteChord::ShiftInsert));

    for interfering_vk in [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN] {
        let snap =
            ModifierSnapshot::from_async_states(|vk| if vk == interfering_vk { -32767 } else { 0 });
        assert!(
            snap.has_interfering_modifiers_for(PasteChord::CtrlV),
            "expected vk {interfering_vk:#x} to be interfering"
        );
    }
}

#[test]
fn wait_for_modifier_release_has_zero_wait_when_clean_and_bounds_polling_when_held() {
    let mut sleeps = Vec::new();
    let res = wait_for_modifier_release_for_chord(
        PasteChord::CtrlV,
        MODIFIER_RELEASE_TIMEOUT,
        MODIFIER_POLL_INTERVAL,
        ModifierSnapshot::default,
        |d| sleeps.push(d),
    );
    assert!(!res.has_interfering_modifiers_for(PasteChord::CtrlV));
    assert!(sleeps.is_empty(), "must not sleep when no modifier is held");

    // Shift is non-interfering for Shift+Insert -> zero wait.
    let mut shift_sleeps = Vec::new();
    let shift_res = wait_for_modifier_release_for_chord(
        PasteChord::ShiftInsert,
        MODIFIER_RELEASE_TIMEOUT,
        MODIFIER_POLL_INTERVAL,
        || ModifierSnapshot {
            lshift: true,
            ..ModifierSnapshot::default()
        },
        |d| shift_sleeps.push(d),
    );
    assert!(shift_res.lshift);
    assert!(shift_sleeps.is_empty());

    // Releases on 3rd read -> stops early after 2 sleeps.
    let mut reads = 0usize;
    let mut early_sleeps = Vec::new();
    let res = wait_for_modifier_release_for_chord(
        PasteChord::CtrlV,
        Duration::from_millis(80),
        Duration::from_millis(5),
        || {
            reads += 1;
            if reads < 3 {
                ModifierSnapshot {
                    ralt: true,
                    ..ModifierSnapshot::default()
                }
            } else {
                ModifierSnapshot::default()
            }
        },
        |d| early_sleeps.push(d),
    );
    assert!(!res.has_interfering_modifiers_for(PasteChord::CtrlV));
    assert_eq!(early_sleeps.len(), 2);

    // Stuck key -> stops cleanly at bounded timeout and returns still-held state.
    let mut total_slept = Duration::ZERO;
    let stuck = wait_for_modifier_release_for_chord(
        PasteChord::CtrlV,
        Duration::from_millis(23),
        Duration::from_millis(5),
        || ModifierSnapshot {
            lwin: true,
            ..ModifierSnapshot::default()
        },
        |d| total_slept += d,
    );
    assert!(stuck.lwin);
    assert_eq!(total_slept, Duration::from_millis(23));
}

#[test]
fn paste_key_sequence_tags_every_event_and_handles_held_modifiers_safely() {
    let clean = ctrl_v(ModifierSnapshot::default());
    assert_eq!(
        clean,
        vec![
            KeyAction::down(VK_LCONTROL, false),
            KeyAction::down(VK_V, false),
            KeyAction::up(VK_V, false),
            KeyAction::up(VK_LCONTROL, false),
        ]
    );

    // Held LWin + RAlt on non-AltGr layout: LCtrl DOWN must precede Win/Alt KEYUP to suppress
    // Start Menu / menu bar, and both LWin/RAlt carry extended=true.
    let win_alt = ctrl_v(ModifierSnapshot {
        lwin: true,
        ralt: true,
        ..ModifierSnapshot::default()
    });
    assert!(win_alt.iter().all(|a| a.extra_info == INPUT_MARKER));
    assert_eq!(win_alt[0].vk, VK_LCONTROL);
    assert!(!win_alt[0].key_up);
    let win_up = win_alt
        .iter()
        .position(|a| a.vk == VK_LWIN && a.key_up && a.extended)
        .expect("LWin key-up with extended flag");
    let ralt_up = win_alt
        .iter()
        .position(|a| a.vk == VK_RMENU && a.key_up && a.extended)
        .expect("RAlt key-up with extended flag");
    let v_down = win_alt
        .iter()
        .position(|a| a.vk == VK_V && !a.key_up)
        .unwrap();
    assert!(win_up < v_down && ralt_up < v_down);
    assert_eq!(win_alt.last().unwrap().vk, VK_LCONTROL);
    assert!(win_alt.last().unwrap().key_up);

    // Held Shift only: Shift KEYUP must precede LCtrl DOWN to avoid Ctrl+Shift layout switch.
    let shift_only = ctrl_v(ModifierSnapshot {
        lshift: true,
        rshift: true,
        ..ModifierSnapshot::default()
    });
    assert!(shift_only.iter().all(|a| a.extra_info == INPUT_MARKER));
    let ctrl_down = shift_only
        .iter()
        .position(|a| a.vk == VK_LCONTROL && !a.key_up)
        .unwrap();
    let lshift_up = shift_only
        .iter()
        .position(|a| a.vk == VK_LSHIFT && a.key_up && !a.extended)
        .unwrap();
    let rshift_up = shift_only
        .iter()
        .position(|a| a.vk == VK_RSHIFT && a.key_up && !a.extended)
        .unwrap();
    assert!(lshift_up < ctrl_down && rshift_up < ctrl_down);

    // Held Alt + Shift: LCtrl DOWN precedes both releases to avoid Alt+Shift toggle and Alt menu.
    let alt_shift = ctrl_v(ModifierSnapshot {
        lalt: true,
        lshift: true,
        ..ModifierSnapshot::default()
    });
    assert_eq!(alt_shift[0].vk, VK_LCONTROL);
    assert!(!alt_shift[0].key_up);
    assert!(
        alt_shift
            .iter()
            .any(|a| a.vk == VK_LMENU && a.key_up && !a.extended)
    );
    assert!(
        alt_shift
            .iter()
            .any(|a| a.vk == VK_LSHIFT && a.key_up && !a.extended)
    );
}

#[test]
fn held_ctrl_sends_v_only_and_altgr_releases_ralt_before_lctrl() {
    // Physically held LCtrl or RCtrl -> send V only, never release user's Ctrl.
    for held in [
        ModifierSnapshot {
            lctrl: true,
            ..ModifierSnapshot::default()
        },
        ModifierSnapshot {
            rctrl: true,
            ..ModifierSnapshot::default()
        },
    ] {
        let seq = build_paste_key_sequence_for(held, PasteChord::CtrlV, false);
        assert!(seq.iter().all(|a| a.extra_info == INPUT_MARKER));
        assert_eq!(
            seq.iter().map(|a| (a.vk, a.key_up)).collect::<Vec<_>>(),
            vec![(VK_V, false), (VK_V, true)]
        );
    }

    // Held LCtrl + LShift -> release Shift, send V only, keep user's Ctrl held.
    let ctrl_shift = build_paste_key_sequence_for(
        ModifierSnapshot {
            lctrl: true,
            lshift: true,
            ..ModifierSnapshot::default()
        },
        PasteChord::CtrlV,
        false,
    );
    assert_eq!(
        ctrl_shift
            .iter()
            .map(|a| (a.vk, a.key_up))
            .collect::<Vec<_>>(),
        vec![(VK_LSHIFT, true), (VK_V, false), (VK_V, true)]
    );

    // Held Right Alt on an AltGr layout (including when Windows also reports synthetic LCtrl)
    // must release RMENU BEFORE LCtrl goes down, and still press/release LCtrl around V.
    for altgr_state in [
        ModifierSnapshot {
            ralt: true,
            ..ModifierSnapshot::default()
        },
        ModifierSnapshot {
            ralt: true,
            lctrl: true,
            ..ModifierSnapshot::default()
        },
    ] {
        let seq = build_paste_key_sequence_for(altgr_state, PasteChord::CtrlV, true);
        assert!(seq.iter().all(|a| a.extra_info == INPUT_MARKER));
        assert_eq!(
            keys(&seq),
            vec![
                (VK_RMENU, true, true),
                (VK_LCONTROL, false, false),
                (VK_V, false, false),
                (VK_V, true, false),
                (VK_LCONTROL, true, false),
            ]
        );
    }

    // Held Right Alt on a non-AltGr layout keeps existing order (LCtrl down before RMENU up).
    let non_altgr = build_paste_key_sequence_for(
        ModifierSnapshot {
            ralt: true,
            ..ModifierSnapshot::default()
        },
        PasteChord::CtrlV,
        false,
    );
    assert_eq!(
        keys(&non_altgr),
        vec![
            (VK_LCONTROL, false, false),
            (VK_RMENU, true, true),
            (VK_V, false, false),
            (VK_V, true, false),
            (VK_LCONTROL, true, false),
        ]
    );

    // Shift+Insert uses extended VK_INSERT and reuses held Shift.
    let shift_ins =
        build_paste_key_sequence_for(ModifierSnapshot::default(), PasteChord::ShiftInsert, false);
    assert_eq!(
        keys(&shift_ins),
        vec![
            (VK_LSHIFT, false, false),
            (VK_INSERT, false, true),
            (VK_INSERT, true, true),
            (VK_LSHIFT, true, false),
        ]
    );
    let shift_held_ins = build_paste_key_sequence_for(
        ModifierSnapshot {
            lshift: true,
            ..ModifierSnapshot::default()
        },
        PasteChord::ShiftInsert,
        false,
    );
    assert_eq!(
        keys(&shift_held_ins),
        vec![(VK_INSERT, false, true), (VK_INSERT, true, true)]
    );
}

#[test]
fn partial_send_input_releases_unmatched_downs_with_marker_and_ignores_last_error_on_short_count() {
    let ctrl_v = ctrl_v(ModifierSnapshot::default());
    assert!(unmatched_key_ups(&ctrl_v, 0).is_empty());
    assert_eq!(
        unmatched_key_ups(&ctrl_v, 1),
        vec![KeyAction::up(VK_LCONTROL, false)]
    );
    assert_eq!(
        unmatched_key_ups(&ctrl_v, 2),
        vec![
            KeyAction::up(VK_V, false),
            KeyAction::up(VK_LCONTROL, false)
        ]
    );
    assert_eq!(
        unmatched_key_ups(&ctrl_v, 3),
        vec![KeyAction::up(VK_LCONTROL, false)]
    );
    assert!(unmatched_key_ups(&ctrl_v, 4).is_empty());

    let shift_ins =
        build_paste_key_sequence_for(ModifierSnapshot::default(), PasteChord::ShiftInsert, false);
    assert_eq!(
        unmatched_key_ups(&shift_ins, 2),
        vec![
            KeyAction::up(VK_INSERT, true),
            KeyAction::up(VK_LSHIFT, false),
        ]
    );

    // Partial insertion (2 of 4) sends marked cleanup key-ups for V and LCtrl, and must not print
    // a stale win32 error code.
    let mut batches: Vec<Vec<KeyAction>> = Vec::new();
    let err = send_actions_with(&ctrl_v, |batch| {
        batches.push(batch.to_vec());
        if batches.len() == 1 {
            (2, Some(999))
        } else {
            (batch.len(), None)
        }
    })
    .unwrap_err();
    assert_eq!(batches.len(), 2);
    assert_eq!(
        batches[1],
        vec![
            KeyAction::up(VK_V, false),
            KeyAction::up(VK_LCONTROL, false)
        ]
    );
    assert!(batches[1].iter().all(|a| a.extra_info == INPUT_MARKER));
    let msg = err.to_string();
    assert!(msg.contains("2/4"), "msg={msg}");
    assert!(!msg.contains("999"), "stale error leaked into msg={msg}");

    // Zero insertion reports GetLastError and sends no cleanup batch.
    let mut zero_batches = 0usize;
    let zero_err = send_actions_with(&ctrl_v, |_| {
        zero_batches += 1;
        (0, Some(5))
    })
    .unwrap_err();
    assert_eq!(zero_batches, 1);
    assert!(zero_err.to_string().contains("win32 error 5"));
}

#[test]
fn paste_profile_table_maps_terminals_and_remote_desktop_clients() {
    for terminal in [
        "mintty.exe",
        "MINTTY.EXE",
        r"C:\Program Files\Git\usr\bin\mintty.exe",
        "putty.exe",
    ] {
        assert_eq!(
            paste_profile_for_exe(Some(terminal)),
            PasteProfile {
                chord: PasteChord::ShiftInsert,
                restore_policy: RestorePolicy::RestoreAfterDelay,
            },
            "unexpected profile for {terminal}"
        );
    }

    for remote in [
        "mstsc.exe",
        "MSTSC.EXE",
        "wfica32.exe",
        "vmconnect.exe",
        "vmware-vmx.exe",
    ] {
        assert_eq!(
            paste_profile_for_exe(Some(remote)),
            PasteProfile {
                chord: PasteChord::CtrlV,
                restore_policy: RestorePolicy::SkipRestore,
            },
            "unexpected profile for {remote}"
        );
    }

    for normal in [None, Some("notepad.exe"), Some("Code.exe")] {
        assert_eq!(
            paste_profile_for_exe(normal),
            PasteProfile {
                chord: PasteChord::CtrlV,
                restore_policy: RestorePolicy::RestoreAfterDelay,
            }
        );
    }
}

#[test]
fn uipi_access_matrix_detects_elevated_targets_without_false_positives() {
    let medium_self = SelfPrivilege {
        pid: 100,
        integrity_rid: Some(INTEGRITY_MEDIUM),
        has_ui_access: false,
    };
    let high_self = SelfPrivilege {
        pid: 100,
        integrity_rid: Some(INTEGRITY_HIGH),
        has_ui_access: false,
    };
    let ui_access_self = SelfPrivilege {
        pid: 100,
        integrity_rid: Some(INTEGRITY_MEDIUM),
        has_ui_access: true,
    };

    // Self is always allowed.
    assert_eq!(
        evaluate_uipi_access(medium_self, 100, TargetTokenProbe::AccessDenied),
        UipiAccess::Allowed
    );
    // Medium -> Low (AppContainer/Store) and Medium -> Medium are allowed.
    assert_eq!(
        evaluate_uipi_access(medium_self, 200, TargetTokenProbe::Integrity(INTEGRITY_LOW)),
        UipiAccess::Allowed
    );
    assert_eq!(
        evaluate_uipi_access(
            medium_self,
            200,
            TargetTokenProbe::Integrity(INTEGRITY_MEDIUM)
        ),
        UipiAccess::Allowed
    );
    // Medium -> High, System, Protected, or AccessDenied are blocked.
    assert_eq!(
        evaluate_uipi_access(
            medium_self,
            200,
            TargetTokenProbe::Integrity(INTEGRITY_HIGH)
        ),
        UipiAccess::BlockedElevated
    );
    assert_eq!(
        evaluate_uipi_access(
            medium_self,
            200,
            TargetTokenProbe::Integrity(INTEGRITY_SYSTEM)
        ),
        UipiAccess::BlockedElevated
    );
    assert_eq!(
        evaluate_uipi_access(medium_self, 200, TargetTokenProbe::AccessDenied),
        UipiAccess::BlockedElevated
    );
    // High -> High is allowed; High -> System is blocked.
    assert_eq!(
        evaluate_uipi_access(high_self, 200, TargetTokenProbe::Integrity(INTEGRITY_HIGH)),
        UipiAccess::Allowed
    );
    assert_eq!(
        evaluate_uipi_access(
            high_self,
            200,
            TargetTokenProbe::Integrity(INTEGRITY_SYSTEM)
        ),
        UipiAccess::BlockedElevated
    );
    // UIAccess -> High is allowed; UIAccess -> Protected is blocked.
    assert_eq!(
        evaluate_uipi_access(
            ui_access_self,
            200,
            TargetTokenProbe::Integrity(INTEGRITY_HIGH)
        ),
        UipiAccess::Allowed
    );
    assert_eq!(
        evaluate_uipi_access(
            ui_access_self,
            200,
            TargetTokenProbe::Integrity(INTEGRITY_PROTECTED)
        ),
        UipiAccess::BlockedElevated
    );
    // Exited/unavailable target or unknown self integrity fails open (`Unknown`).
    assert_eq!(
        evaluate_uipi_access(medium_self, 200, TargetTokenProbe::Unavailable),
        UipiAccess::Unknown
    );
    assert_eq!(
        evaluate_uipi_access(
            SelfPrivilege {
                pid: 100,
                integrity_rid: None,
                has_ui_access: false,
            },
            200,
            TargetTokenProbe::Integrity(INTEGRITY_HIGH),
        ),
        UipiAccess::Unknown
    );
}

#[derive(Clone, Copy)]
enum SimulatedWriteFailure {
    None,
    BeforeEmpty,
    AfterEmpty,
}

struct FakeBackend {
    uipi: UipiAccess,
    initial_hwnd: usize,
    current_hwnd: Cell<usize>,
    exe_name: Option<String>,
    class_name: Option<String>,
    layout_has_altgr: bool,
    altgr_queries: Cell<usize>,
    seq: RefCell<u32>,
    seq_bump_on_close: u32,
    seq_bump_on_read: u32,
    paste_generation: RefCell<Option<u64>>,
    uncapturable_clipboard: bool,
    write_failure: Cell<SimulatedWriteFailure>,
    fail_lock_after_send: Cell<bool>,
    system_text: RefCell<Option<String>>,
    write_count: Cell<usize>,
    last_write_opts: RefCell<Option<WriteOptions>>,
    private_writes: RefCell<Vec<(PathBuf, String)>>,
    restored_snapshots: RefCell<Vec<ClipboardSnapshot>>,
    sent_keys: RefCell<Vec<Vec<KeyAction>>>,
    fail_send: bool,
    send_duration: Duration,
    worker_armed: RefCell<usize>,
    modifiers: RefCell<ModifierSnapshot>,
    clear_modifiers_after_sleeps: Cell<usize>,
    sleep_calls: Cell<usize>,
    change_hwnd_after_write: Option<usize>,
    change_hwnd_on_reread: Option<usize>,
    lock_attempts: Cell<usize>,
    busy_lock_attempts: Cell<usize>,
    /// What the user copies right after each write, one each.
    user_copies_after_write: RefCell<VecDeque<String>>,
    /// The keys held once the clipboard has the words.
    modifiers_after_write: Option<ModifierSnapshot>,
    /// The clipboard is busy when it is looked at again.
    busy_after_write: Cell<bool>,
    events: RefCell<Vec<&'static str>>,
    now: Cell<Instant>,
}

impl FakeBackend {
    fn new(initial: &str) -> Self {
        Self {
            uipi: UipiAccess::Allowed,
            initial_hwnd: 0x1001,
            current_hwnd: Cell::new(0x1001),
            exe_name: Some("notepad.exe".to_owned()),
            class_name: Some("Notepad".to_owned()),
            layout_has_altgr: false,
            altgr_queries: Cell::new(0),
            seq: RefCell::new(10),
            seq_bump_on_close: 0,
            seq_bump_on_read: 0,
            paste_generation: RefCell::new(None),
            uncapturable_clipboard: false,
            write_failure: Cell::new(SimulatedWriteFailure::None),
            fail_lock_after_send: Cell::new(false),
            system_text: RefCell::new(Some(initial.to_owned())),
            write_count: Cell::new(0),
            last_write_opts: RefCell::new(None),
            private_writes: RefCell::new(Vec::new()),
            restored_snapshots: RefCell::new(Vec::new()),
            sent_keys: RefCell::new(Vec::new()),
            fail_send: false,
            send_duration: Duration::ZERO,
            worker_armed: RefCell::new(0),
            modifiers: RefCell::new(ModifierSnapshot::default()),
            clear_modifiers_after_sleeps: Cell::new(0),
            sleep_calls: Cell::new(0),
            change_hwnd_after_write: None,
            change_hwnd_on_reread: None,
            lock_attempts: Cell::new(0),
            busy_lock_attempts: Cell::new(0),
            user_copies_after_write: RefCell::default(),
            modifiers_after_write: None,
            busy_after_write: Cell::new(false),
            events: RefCell::new(Vec::new()),
            now: Cell::new(Instant::now()),
        }
    }

    fn simulate_target_read(&self) {
        let mut seq = self.seq.borrow_mut();
        *seq = seq.wrapping_add(self.seq_bump_on_read);
    }
}

impl ClipboardLock for FakeBackend {
    fn content(&self) -> ClipboardContent {
        match *self.paste_generation.borrow() {
            Some(generation) => ClipboardContent::Paste(generation),
            None if self.system_text.borrow().is_none() => ClipboardContent::Empty,
            None => ClipboardContent::Other,
        }
    }

    fn capture_snapshot(&self) -> ClipboardSnapshot {
        if self.uncapturable_clipboard {
            return ClipboardSnapshot::uncaptured();
        }
        let formats = self
            .system_text
            .borrow()
            .as_ref()
            .map(|t| {
                vec![CapturedFormat {
                    id: CF_UNICODETEXT,
                    name: None,
                    data: encode_utf16_clipboard(t).unwrap(),
                }]
            })
            .unwrap_or_default();
        let completeness = if formats.is_empty() {
            SnapshotCompleteness::EmptyClipboard
        } else {
            SnapshotCompleteness::Complete
        };
        ClipboardSnapshot {
            formats,
            truncated: false,
            completeness,
        }
    }

    fn write_text(
        &self,
        text: &str,
        opts: WriteOptions,
    ) -> std::result::Result<u32, ClipboardWriteError> {
        self.events.borrow_mut().push("write_text");
        match self.write_failure.get() {
            SimulatedWriteFailure::BeforeEmpty => {
                return Err(ClipboardWriteError::BeforeEmpty(InflectError::Deliver(
                    "simulated GlobalAlloc failure".to_owned(),
                )));
            }
            SimulatedWriteFailure::AfterEmpty => {
                *self.system_text.borrow_mut() = None;
                *self.paste_generation.borrow_mut() = None;
                return Err(ClipboardWriteError::AfterEmpty(InflectError::Deliver(
                    "simulated SetClipboardData failure".to_owned(),
                )));
            }
            SimulatedWriteFailure::None => {}
        }
        self.write_count.set(self.write_count.get() + 1);
        *self.system_text.borrow_mut() = Some(text.to_owned());
        *self.last_write_opts.borrow_mut() = Some(opts);
        *self.paste_generation.borrow_mut() = opts.paste_generation;
        let mut seq = self.seq.borrow_mut();
        *seq = seq.wrapping_add(1);
        Ok(*seq)
    }

    fn restore_snapshot(&self, snapshot: &ClipboardSnapshot) -> Result<()> {
        if !snapshot.should_restore() {
            return Ok(());
        }
        self.restored_snapshots.borrow_mut().push(snapshot.clone());
        *self.paste_generation.borrow_mut() = None;
        if let Some(first) = snapshot.formats.first() {
            *self.system_text.borrow_mut() = Some(
                inflect_platform::windows::clipboard_logic::decode_utf16_clipboard(&first.data),
            );
        } else {
            *self.system_text.borrow_mut() = None;
        }
        let mut seq = self.seq.borrow_mut();
        *seq = seq.wrapping_add(1);
        Ok(())
    }
}

impl DeliveryBackend for FakeBackend {
    fn inspect_foreground_target(&self) -> ForegroundTarget {
        ForegroundTarget {
            hwnd: self.initial_hwnd,
            exe_name: self.exe_name.clone(),
            class_name: self.class_name.clone(),
            uipi: self.uipi,
        }
    }

    fn current_foreground_hwnd(&self) -> usize {
        self.current_hwnd.get()
    }

    fn clipboard_sequence_number(&self) -> u32 {
        *self.seq.borrow()
    }

    fn active_layout_has_altgr(&self) -> bool {
        self.altgr_queries.set(self.altgr_queries.get() + 1);
        self.layout_has_altgr
    }

    fn with_clipboard_lock<R>(&self, f: impl FnOnce(&dyn ClipboardLock) -> Result<R>) -> Result<R> {
        self.lock_attempts.set(self.lock_attempts.get() + 1);
        if self.busy_lock_attempts.get() > 0 {
            self.busy_lock_attempts
                .set(self.busy_lock_attempts.get() - 1);
            return Err(InflectError::Deliver("clipboard is busy".to_owned()));
        }
        if self.fail_lock_after_send.get() && !self.sent_keys.borrow().is_empty() {
            return Err(InflectError::Deliver("clipboard busy".to_owned()));
        }
        let writes_before = self.write_count.get();
        let res = f(self);
        if self.seq_bump_on_close > 0 {
            let mut seq = self.seq.borrow_mut();
            *seq = seq.wrapping_add(self.seq_bump_on_close);
        }
        if self.write_count.get() == writes_before
            && writes_before > 0
            && let Some(new_hwnd) = self.change_hwnd_on_reread
        {
            self.current_hwnd.set(new_hwnd);
        }
        if self.write_count.get() > writes_before {
            if let Some(new_hwnd) = self.change_hwnd_after_write {
                self.current_hwnd.set(new_hwnd);
            }
            if self.busy_after_write.take() {
                self.busy_lock_attempts.set(1);
            }
            if let Some(held) = self.modifiers_after_write {
                *self.modifiers.borrow_mut() = held;
            }
            if let Some(user_text) = self.user_copies_after_write.borrow_mut().pop_front() {
                *self.system_text.borrow_mut() = Some(user_text);
                *self.paste_generation.borrow_mut() = None;
                let mut seq = self.seq.borrow_mut();
                *seq = seq.wrapping_add(1);
            }
        }
        res
    }

    fn write_private_clipboard(&self, target: &Path, text: &str) -> Result<()> {
        self.private_writes
            .borrow_mut()
            .push((target.to_path_buf(), text.to_owned()));
        Ok(())
    }

    fn read_modifiers(&self) -> ModifierSnapshot {
        *self.modifiers.borrow()
    }

    fn sleep(&self, duration: Duration) {
        self.events.borrow_mut().push("sleep");
        self.now.set(self.now.get() + duration);
        let calls = self.sleep_calls.get() + 1;
        self.sleep_calls.set(calls);
        let clear_after = self.clear_modifiers_after_sleeps.get();
        if clear_after > 0 && calls >= clear_after {
            *self.modifiers.borrow_mut() = ModifierSnapshot::default();
        }
    }

    fn send_key_sequence(&self, actions: &[KeyAction]) -> Result<()> {
        self.events.borrow_mut().push("send_keys");
        self.now.set(self.now.get() + self.send_duration);
        self.sent_keys.borrow_mut().push(actions.to_vec());
        if self.fail_send {
            Err(InflectError::Deliver(
                "synthetic SendInput failure".to_owned(),
            ))
        } else {
            Ok(())
        }
    }

    fn arm_restore_worker(&self) {
        *self.worker_armed.borrow_mut() += 1;
    }

    fn now(&self) -> Instant {
        self.now.get()
    }
}

/// Puts back what is due after the paste, and returns the text on the clipboard then.
fn comes_back(backend: &FakeBackend, state: &Mutex<RestoreStateMachine>) -> Option<String> {
    let mut state = state.lock().unwrap();
    let generation = state.pending.as_ref()?.generation;
    let later = backend.now() + Duration::from_millis(250);
    let (_, snapshot) = state.take_due_for_worker(generation, later, backend.content())?;
    backend.restore_snapshot(&snapshot).unwrap();
    backend.system_text.borrow().clone()
}

#[test]
fn deliver_with_backend_handles_validation_normal_paste_send_failure_and_private_pasteboard() {
    let cfg = config();

    // Empty text and embedded NUL rejected before touching clipboard.
    let backend = FakeBackend::new("orig");
    let state = Mutex::new(RestoreStateMachine::default());
    assert!(matches!(
        deliver_with_backend(&backend, &state, "", &PasteBehavior::default(), &cfg),
        Err(InflectError::Deliver(_))
    ));
    assert!(matches!(
        deliver_with_backend(
            &backend,
            &state,
            "hello\0world",
            &PasteBehavior::default(),
            &cfg
        ),
        Err(InflectError::Deliver(_))
    ));
    assert!(matches!(
        deliver_with_backend(
            &backend,
            &state,
            "hello\0world",
            &PasteBehavior {
                paste_at_cursor: false,
                restore_clipboard: false,
            },
            &cfg
        ),
        Err(InflectError::Deliver(_))
    ));
    assert_eq!(backend.system_text.borrow().as_deref(), Some("orig"));

    // Normal paste with restore: seq moves on close and read, yet generation marker keeps restore working.
    let mut normal = FakeBackend::new("orig");
    normal.seq_bump_on_close = 1;
    normal.seq_bump_on_read = 2;
    let normal_state = Mutex::new(RestoreStateMachine::default());
    let out = deliver_with_backend(
        &normal,
        &normal_state,
        "dictated",
        &PasteBehavior::default(),
        &cfg,
    )
    .unwrap();
    assert_eq!(out, DeliveryOutcome::Pasted);
    let write_opts = normal.last_write_opts.borrow().unwrap();
    assert!(write_opts.exclude_from_history);
    assert!(write_opts.paste_generation.is_some());
    assert_eq!(normal.altgr_queries.get(), 0, "no AltGr query when ralt up");
    assert_eq!(normal.sent_keys.borrow().len(), 1);
    assert_eq!(*normal.worker_armed.borrow(), 1);
    normal.simulate_target_read();
    assert!(comes_back(&normal, &normal_state).is_some());

    // Uncapturable non-empty clipboard skips restore and leaves dictated text on clipboard.
    let mut uncapturable = FakeBackend::new("huge-image");
    uncapturable.uncapturable_clipboard = true;
    let uncap_state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(
            &uncapturable,
            &uncap_state,
            "keep dictated text",
            &PasteBehavior::default(),
            &cfg,
        )
        .unwrap(),
        DeliveryOutcome::Pasted
    );
    assert_eq!(*uncapturable.worker_armed.borrow(), 0);
    assert!(uncap_state.lock().unwrap().pending.is_none());
    assert_eq!(
        uncapturable.system_text.borrow().as_deref(),
        Some("keep dictated text")
    );

    // SendInput failure immediately restores snapshot instead of leaving dictated text behind.
    let mut failing = FakeBackend::new("orig");
    failing.fail_send = true;
    let failing_state = Mutex::new(RestoreStateMachine::default());
    assert!(
        deliver_with_backend(
            &failing,
            &failing_state,
            "dictated",
            &PasteBehavior::default(),
            &cfg
        )
        .is_err()
    );
    assert_eq!(failing.restored_snapshots.borrow().len(), 1);
    assert_eq!(*failing.worker_armed.borrow(), 0);
    assert!(failing_state.lock().unwrap().pending.is_none());

    // SendInput failure + busy clipboard on rollback arms worker immediately so wait_idle never hangs.
    let mut busy_rollback = FakeBackend::new("orig");
    busy_rollback.fail_send = true;
    busy_rollback.fail_lock_after_send.set(true);
    let busy_state = Mutex::new(RestoreStateMachine::default());
    assert!(
        deliver_with_backend(
            &busy_rollback,
            &busy_state,
            "dictated",
            &PasteBehavior::default(),
            &cfg
        )
        .is_err()
    );
    assert_eq!(*busy_rollback.worker_armed.borrow(), 1);
    assert!(matches!(
        busy_state
            .lock()
            .unwrap()
            .pending
            .as_ref()
            .map(|p| p.schedule),
        Some(RestoreSchedule::Scheduled { .. })
    ));

    // Clipboard-only with INFLECT_PASTEBOARD writes private file and NEVER touches system clipboard.
    let isolated_cfg = DeliveryConfig {
        pasteboard_env: Some("app.onset.check.test"),
        ..cfg
    };
    let isolated = FakeBackend::new("keep-real-clipboard");
    let isolated_state = Mutex::new(RestoreStateMachine::default());
    let res = deliver_with_backend(
        &isolated,
        &isolated_state,
        "isolated copy",
        &PasteBehavior {
            paste_at_cursor: false,
            restore_clipboard: false,
        },
        &isolated_cfg,
    )
    .unwrap();
    assert_eq!(res, DeliveryOutcome::CopiedToClipboard);
    assert_eq!(
        isolated.system_text.borrow().as_deref(),
        Some("keep-real-clipboard")
    );
    assert_eq!(isolated.private_writes.borrow().len(), 1);
    assert_eq!(isolated.private_writes.borrow()[0].1, "isolated copy");
}

#[test]
fn paste_step_order_waits_for_modifiers_first_rechecks_target_and_clipboard_and_starts_timer_after_send()
 {
    let cfg = DeliveryConfig {
        modifier_timeout: Duration::from_millis(50),
        modifier_poll_interval: Duration::from_millis(10),
        ..config()
    };

    // Modifier wait happens BEFORE write_text, and restore delay starts AFTER send_key_sequence.
    let mut ordered = FakeBackend::new("orig");
    *ordered.modifiers.borrow_mut() = ModifierSnapshot {
        lshift: true,
        ..ModifierSnapshot::default()
    };
    ordered.clear_modifiers_after_sleeps.set(2);
    ordered.send_duration = Duration::from_millis(40);
    let t_start = ordered.now();
    let state = Mutex::new(RestoreStateMachine::default());

    assert_eq!(
        deliver_with_backend(&ordered, &state, "hello", &PasteBehavior::default(), &cfg).unwrap(),
        DeliveryOutcome::Pasted
    );
    assert_eq!(
        *ordered.events.borrow(),
        vec!["sleep", "sleep", "write_text", "send_keys"]
    );
    // Total elapsed: 20ms modifier wait + 40ms send_keys = 60ms.
    // Restore delay of 250ms must start at t_start + 60ms => due_at == t_start + 310ms.
    let due_at = match state.lock().unwrap().pending.as_ref().unwrap().schedule {
        RestoreSchedule::Scheduled { due_at, .. } => due_at,
        RestoreSchedule::InFlight => panic!("expected scheduled restore"),
    };
    assert_eq!(due_at, t_start + Duration::from_millis(310));

    // Foreground window changed before SendInput -> send NO keys, leave text on clipboard, cancel restore.
    let mut fg_changed = FakeBackend::new("orig");
    fg_changed.change_hwnd_after_write = Some(0x9999);
    let fg_state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(
            &fg_changed,
            &fg_state,
            "do not paste into wrong app",
            &PasteBehavior::default(),
            &cfg,
        )
        .unwrap(),
        DeliveryOutcome::CopiedToClipboard
    );
    assert!(fg_changed.sent_keys.borrow().is_empty());
    assert_eq!(*fg_changed.worker_armed.borrow(), 0);
    assert!(fg_state.lock().unwrap().pending.is_none());
    assert_eq!(
        fg_changed.system_text.borrow().as_deref(),
        Some("do not paste into wrong app")
    );
}

// Failure modes: the user copies something while Onset pastes, and the copy is lost, or the words
// are neither pasted nor copied.
#[test]
fn a_copy_made_just_before_the_paste_comes_back_after_it() {
    let cfg = config();
    let paste = |backend: &FakeBackend, state: &Mutex<RestoreStateMachine>| {
        deliver_with_backend(backend, state, "dictation", &PasteBehavior::default(), &cfg)
    };
    let copied = FakeBackend::new("before");
    copied
        .user_copies_after_write
        .borrow_mut()
        .push_back("copied meanwhile".to_owned());
    let state = Mutex::default();
    assert_eq!(paste(&copied, &state), Ok(DeliveryOutcome::Pasted));
    assert_eq!(copied.sent_keys.borrow().len(), 1);
    assert_eq!(copied.system_text.borrow().as_deref(), Some("dictation"));
    assert_eq!(
        comes_back(&copied, &state).as_deref(),
        Some("copied meanwhile")
    );

    // Nobody copied: the clipboard was only busy at the second look. The words of the first
    // attempt are not what comes back.
    let mut busy = FakeBackend::new("before");
    busy.seq_bump_on_close = 1;
    busy.busy_after_write.set(true);
    let state = Mutex::default();
    assert_eq!(paste(&busy, &state), Ok(DeliveryOutcome::Pasted));
    assert_eq!(comes_back(&busy, &state).as_deref(), Some("before"));

    // A program that rewrites every copy does not hold the paste up for ever.
    let rewritten = FakeBackend::new("before");
    rewritten
        .user_copies_after_write
        .borrow_mut()
        .extend((0..9).map(|n| format!("rewritten {n}")));
    let state = Mutex::default();
    assert!(paste(&rewritten, &state).is_err());
    assert!(rewritten.sent_keys.borrow().is_empty());
    assert!(state.lock().unwrap().pending.is_none());
}

// Failure mode: Ctrl was held when the paste began and is up when V goes down, which types a v.
#[test]
fn the_keys_fit_what_is_held_after_the_work_on_the_clipboard() {
    let cfg = config();
    let ctrl = ModifierSnapshot {
        rctrl: true,
        ..ModifierSnapshot::default()
    };
    let none = ModifierSnapshot::default();
    for (before, after) in [(ctrl, none), (none, ctrl)] {
        let mut backend = FakeBackend::new("before");
        *backend.modifiers.borrow_mut() = before;
        backend.modifiers_after_write = Some(after);
        deliver_with_backend(
            &backend,
            &Mutex::default(),
            "dictation",
            &PasteBehavior::default(),
            &cfg,
        )
        .unwrap();
        assert_eq!(backend.sent_keys.borrow()[0], ctrl_v(after));
    }
}

#[test]
fn failed_write_after_empty_restores_snapshot_and_clears_pending_while_before_empty_preserves_state()
 {
    let cfg = config();

    // Failure BEFORE EmptyClipboard leaves clipboard and any prior pending restore untouched.
    let before_empty = FakeBackend::new("orig-intact");
    let state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(
            &before_empty,
            &state,
            "first",
            &PasteBehavior::default(),
            &cfg
        )
        .unwrap(),
        DeliveryOutcome::Pasted
    );
    before_empty
        .write_failure
        .set(SimulatedWriteFailure::BeforeEmpty);
    assert!(
        deliver_with_backend(
            &before_empty,
            &state,
            "second",
            &PasteBehavior::default(),
            &cfg
        )
        .is_err()
    );
    assert!(before_empty.restored_snapshots.borrow().is_empty());
    assert!(state.lock().unwrap().pending.is_some());
    assert_eq!(before_empty.system_text.borrow().as_deref(), Some("first"));

    // Failure AFTER EmptyClipboard on fresh dictation restores captured snapshot and clears pending.
    let after_empty = FakeBackend::new("orig-to-restore");
    after_empty
        .write_failure
        .set(SimulatedWriteFailure::AfterEmpty);
    let after_state = Mutex::new(RestoreStateMachine::default());
    assert!(
        deliver_with_backend(
            &after_empty,
            &after_state,
            "failed-write",
            &PasteBehavior::default(),
            &cfg,
        )
        .is_err()
    );
    assert_eq!(after_empty.restored_snapshots.borrow().len(), 1);
    assert_eq!(
        after_empty.system_text.borrow().as_deref(),
        Some("orig-to-restore")
    );
    assert!(after_state.lock().unwrap().pending.is_none());
    assert!(after_state.lock().unwrap().preserved_snapshot.is_none());

    // Failure AFTER EmptyClipboard on second rapid dictation restores the preserved ORIGINAL snapshot.
    let rapid_fail = FakeBackend::new("very-original");
    let rapid_state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(
            &rapid_fail,
            &rapid_state,
            "dictation-1",
            &PasteBehavior::default(),
            &cfg,
        )
        .unwrap(),
        DeliveryOutcome::Pasted
    );
    rapid_fail
        .write_failure
        .set(SimulatedWriteFailure::AfterEmpty);
    assert!(
        deliver_with_backend(
            &rapid_fail,
            &rapid_state,
            "dictation-2",
            &PasteBehavior::default(),
            &cfg,
        )
        .is_err()
    );
    assert_eq!(rapid_fail.restored_snapshots.borrow().len(), 1);
    assert_eq!(
        rapid_fail.system_text.borrow().as_deref(),
        Some("very-original")
    );
    assert!(rapid_state.lock().unwrap().pending.is_none());
}

#[test]
fn private_copy_preserves_pending_real_restore_unknown_uipi_skips_restore_elevated_writes_once_and_profiles_apply()
 {
    let cfg = DeliveryConfig {
        pasteboard_env: Some("app.onset.check.isolated"),
        ..config()
    };

    // Item 12 (A16): private-file copy must not touch a pending real clipboard restore.
    let backend = FakeBackend::new("orig-real");
    let state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(&backend, &state, "pasted", &PasteBehavior::default(), &cfg).unwrap(),
        DeliveryOutcome::Pasted
    );
    assert!(state.lock().unwrap().pending.is_some());
    assert_eq!(
        deliver_with_backend(
            &backend,
            &state,
            "private-only",
            &PasteBehavior {
                paste_at_cursor: false,
                restore_clipboard: false,
            },
            &cfg,
        )
        .unwrap(),
        DeliveryOutcome::CopiedToClipboard
    );
    assert!(
        state.lock().unwrap().pending.is_some(),
        "private-file copy cancelled pending real restore"
    );

    // Item 11 (O13): Unknown UIPI pastes without arming restore, leaving text on clipboard.
    let mut unknown = FakeBackend::new("orig-unknown");
    unknown.uipi = UipiAccess::Unknown;
    let unknown_state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(
            &unknown,
            &unknown_state,
            "unknown-target",
            &PasteBehavior::default(),
            &cfg,
        )
        .unwrap(),
        DeliveryOutcome::Pasted
    );
    assert_eq!(unknown.sent_keys.borrow().len(), 1);
    assert_eq!(*unknown.worker_armed.borrow(), 0);
    assert!(unknown_state.lock().unwrap().pending.is_none());
    assert_eq!(
        unknown.system_text.borrow().as_deref(),
        Some("unknown-target")
    );

    // Item 13 (A6): BlockedElevated returns error without writing clipboard; engine fallback then
    // writes once (total = 1 system clipboard write, no keys sent).
    let sys_cfg = DeliveryConfig {
        pasteboard_env: None,
        ..cfg
    };
    let mut elevated = FakeBackend::new("keep-before-engine-fallback");
    elevated.uipi = UipiAccess::BlockedElevated;
    let elevated_state = Mutex::new(RestoreStateMachine::default());
    let err = deliver_with_backend(
        &elevated,
        &elevated_state,
        "admin-text",
        &PasteBehavior::default(),
        &sys_cfg,
    )
    .unwrap_err();
    assert_eq!(err, InflectError::Deliver(ELEVATED_TARGET_ERROR.to_owned()));
    assert_eq!(elevated.write_count.get(), 0);
    assert!(elevated.sent_keys.borrow().is_empty());
    // Simulate inflect-engine/src/runtime/delivery.rs:86-101 fallback copy:
    let fallback_out = deliver_with_backend(
        &elevated,
        &elevated_state,
        "admin-text",
        &PasteBehavior {
            paste_at_cursor: false,
            restore_clipboard: false,
        },
        &sys_cfg,
    )
    .unwrap();
    assert_eq!(fallback_out, DeliveryOutcome::CopiedToClipboard);
    assert_eq!(elevated.write_count.get(), 1);
    assert_eq!(elevated.system_text.borrow().as_deref(), Some("admin-text"));
    assert_eq!(
        *elevated.last_write_opts.borrow(),
        Some(WriteOptions {
            exclude_from_history: false,
            paste_generation: None,
        })
    );

    // Item 17: mintty.exe gets Shift+Insert and arms restore; mstsc.exe gets Ctrl+V and skips restore.
    let mut mintty = FakeBackend::new("orig-mintty");
    mintty.exe_name = Some("mintty.exe".to_owned());
    let mintty_state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(
            &mintty,
            &mintty_state,
            "ls -la",
            &PasteBehavior::default(),
            &sys_cfg,
        )
        .unwrap(),
        DeliveryOutcome::Pasted
    );
    assert!(
        mintty.sent_keys.borrow()[0]
            .iter()
            .any(|a| a.vk == VK_INSERT && !a.key_up && a.extended)
    );
    assert_eq!(*mintty.worker_armed.borrow(), 1);

    let mut rdp = FakeBackend::new("orig-rdp");
    rdp.exe_name = Some("mstsc.exe".to_owned());
    let rdp_state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(
            &rdp,
            &rdp_state,
            "remote text",
            &PasteBehavior::default(),
            &sys_cfg,
        )
        .unwrap(),
        DeliveryOutcome::Pasted
    );
    assert!(
        rdp.sent_keys.borrow()[0]
            .iter()
            .any(|a| a.vk == VK_V && !a.key_up)
    );
    assert_eq!(*rdp.worker_armed.borrow(), 0);
    assert!(rdp_state.lock().unwrap().pending.is_none());
}

#[test]
fn the_taskbar_in_the_foreground_is_refused_before_the_clipboard_is_touched() {
    let cfg = config();
    for class in [
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "NotifyIconOverflowWindow",
        "TopLevelWindowForOverflowXamlIsland",
    ] {
        let mut backend = FakeBackend::new("orig");
        backend.exe_name = Some("explorer.exe".to_owned());
        backend.class_name = Some(class.to_owned());
        let state = Mutex::new(RestoreStateMachine::default());

        let err = deliver_with_backend(&backend, &state, "hello", &PasteBehavior::default(), &cfg)
            .unwrap_err();

        assert_eq!(
            err,
            InflectError::Deliver(SHELL_TARGET_ERROR.to_owned()),
            "{class}"
        );
        assert_eq!(backend.lock_attempts.get(), 0, "{class}");
        assert_eq!(backend.write_count.get(), 0, "{class}");
        assert!(backend.sent_keys.borrow().is_empty(), "{class}");
        assert_eq!(backend.system_text.borrow().as_deref(), Some("orig"));
    }

    // An ordinary Explorer window, such as a folder's address bar, is still a paste target.
    let mut folder = FakeBackend::new("orig");
    folder.exe_name = Some("explorer.exe".to_owned());
    folder.class_name = Some("CabinetWClass".to_owned());
    let state = Mutex::new(RestoreStateMachine::default());
    assert_eq!(
        deliver_with_backend(&folder, &state, "hello", &PasteBehavior::default(), &cfg).unwrap(),
        DeliveryOutcome::Pasted
    );
}

#[test]
fn a_focus_change_while_the_clipboard_is_rechecked_stops_the_paste() {
    let cfg = config();
    let mut backend = FakeBackend::new("orig");
    // Another program touches the clipboard as the lock closes, so delivery opens it again to
    // check that the text is still ours. The user's focus moves during that second open.
    backend.seq_bump_on_close = 1;
    backend.change_hwnd_on_reread = Some(0x2002);
    let state = Mutex::new(RestoreStateMachine::default());

    let outcome =
        deliver_with_backend(&backend, &state, "hello", &PasteBehavior::default(), &cfg).unwrap();

    // The text was written and checked before the focus moved. It stays where it is: writing
    // it a second time would only add a chance to lose it.
    assert_eq!(outcome, DeliveryOutcome::CopiedToClipboard);
    assert!(backend.sent_keys.borrow().is_empty());
    assert_eq!(backend.write_count.get(), 1);
    assert_eq!(backend.system_text.borrow().as_deref(), Some("hello"));
    assert!(
        state.lock().unwrap().pending.is_none(),
        "no restore may later remove the text"
    );
}

const COPY_ONLY: PasteBehavior = PasteBehavior {
    paste_at_cursor: false,
    restore_clipboard: false,
};

// Failure mode: the copy is the last place the dictation can go, another program holds the
// clipboard a little longer than one open attempt waits, and the text is dropped.
#[test]
fn a_copy_outwaits_a_clipboard_that_is_busy_for_a_moment() {
    let cfg = config();
    let backend = FakeBackend::new("orig");
    backend.busy_lock_attempts.set(3);
    let state = Mutex::new(RestoreStateMachine::default());

    let outcome = deliver_with_backend(&backend, &state, "hello", &COPY_ONLY, &cfg).unwrap();

    assert_eq!(outcome, DeliveryOutcome::CopiedToClipboard);
    assert_eq!(backend.system_text.borrow().as_deref(), Some("hello"));
}

#[test]
fn a_copy_gives_up_on_a_clipboard_that_never_frees() {
    let cfg = config();
    let backend = FakeBackend::new("orig");
    backend.busy_lock_attempts.set(usize::MAX);
    let state = Mutex::new(RestoreStateMachine::default());
    let started = backend.now.get();

    let err = deliver_with_backend(&backend, &state, "hello", &COPY_ONLY, &cfg).unwrap_err();

    assert_eq!(err, InflectError::Deliver("clipboard is busy".to_owned()));
    let waited = backend.now.get() - started;
    assert!(
        waited >= Duration::from_millis(500) && waited <= Duration::from_secs(2),
        "waited {waited:?}"
    );
    assert_eq!(backend.system_text.borrow().as_deref(), Some("orig"));
}

#[test]
fn a_paste_that_puts_back_never_leaves_the_words_on_the_clipboard() {
    let cfg = DeliveryConfig {
        restore_delay: Duration::from_millis(250),
        modifier_timeout: Duration::from_millis(20),
        modifier_poll_interval: Duration::from_millis(5),
        pasteboard_base_dir: Path::new("/tmp/onset-put-back-test"),
        pasteboard_env: None,
    };
    let paste = |backend: &FakeBackend| {
        let state = Mutex::new(RestoreStateMachine::default());
        let result = paste_and_put_back_with_backend(backend, &state, "again", &cfg);
        (result, state)
    };

    // It goes back later, also where a dictation stays: an app Windows says nothing of, and a
    // remote desktop, which gets more time to fetch the words.
    let mut unknown = FakeBackend::new("mine");
    unknown.uipi = UipiAccess::Unknown;
    let mut remote = FakeBackend::new("mine");
    remote.exe_name = Some("mstsc.exe".to_owned());
    for backend in [FakeBackend::new("mine"), unknown, remote] {
        let (result, state) = paste(&backend);
        assert_eq!(result.unwrap(), DeliveryOutcome::Pasted);
        assert_eq!(*backend.worker_armed.borrow(), 1);
        assert!(state.lock().unwrap().pending.is_some());
    }

    // It goes back at once when nothing was pasted.
    let mut left = FakeBackend::new("mine");
    left.change_hwnd_after_write = Some(0x2002);
    let mut blocked = FakeBackend::new("mine");
    blocked.fail_send = true;
    for backend in [left, blocked] {
        let (result, state) = paste(&backend);
        assert!(result.is_err());
        assert_eq!(backend.system_text.borrow().as_deref(), Some("mine"));
        assert!(state.lock().unwrap().pending.is_none());
    }

    // The keys of the shortcut are still down: they are let go before Ctrl+V.
    let held = FakeBackend::new("mine");
    *held.modifiers.borrow_mut() = ModifierSnapshot {
        lwin: true,
        lalt: true,
        ..ModifierSnapshot::default()
    };
    paste(&held).0.unwrap();
    let sent = held.sent_keys.borrow();
    let at = |vk: u16, up: bool| {
        let mut keys = sent[0].iter();
        keys.position(|key| key.vk == vk && key.key_up == up)
            .unwrap()
    };
    assert!(at(VK_LWIN, true) < at(VK_V, false) && at(VK_LMENU, true) < at(VK_V, false));
    assert!(at(VK_LCONTROL, false) < at(VK_V, false));
}
