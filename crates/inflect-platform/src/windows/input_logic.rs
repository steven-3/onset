use crate::windows::INPUT_MARKER;
use crate::windows::clipboard_logic::{
    ClipboardContent, ClipboardSnapshot, PasteboardTarget, RESTORE_RETRY_GIVE_UP, RestoreSchedule,
    RestoreStateMachine, SnapshotAction, WriteOptions, resolve_pasteboard_target,
    write_options_for_delivery,
};
use crate::windows::front_app_logic::executable_filename;
use inflect_core::{DeliveryOutcome, InflectError, PasteBehavior, Result};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MODIFIER_RELEASE_TIMEOUT: Duration = Duration::from_millis(80);
pub const MODIFIER_POLL_INTERVAL: Duration = Duration::from_millis(5);
/// How long a copy keeps trying. A copy is the last place the text can go, and it runs off the
/// hot path, so it waits far longer than one open attempt does.
pub const COPY_ONLY_MAX_WAIT: Duration = Duration::from_secs(1);
pub const COPY_ONLY_RETRY_INTERVAL: Duration = Duration::from_millis(20);
pub const ELEVATED_TARGET_ERROR: &str = "Onset can't type into apps running as administrator";
pub const SELF_TARGET_ERROR: &str = "Onset can't paste into its own window";
pub const SHELL_TARGET_ERROR: &str =
    "The taskbar has the focus, so there is no text box to paste into";

pub const TARGET_CHANGED_ERROR: &str = "Not pasted, because another window came to the front";

/// How long a remote desktop or a virtual machine has to fetch the words, when the clipboard has
/// to be put back after a paste into one.
pub const REMOTE_RESTORE_DELAY: Duration = Duration::from_secs(3);

/// Window classes of the Windows taskbar and its notification area. One of them is the
/// foreground window right after the user clicks a tray icon or closes a tray menu. A paste
/// sent there goes nowhere.
const SHELL_TRAY_CLASSES: [&str; 4] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
];

pub fn is_shell_tray_class(class_name: &str) -> bool {
    SHELL_TRAY_CLASSES.contains(&class_name)
}

pub const VK_INSERT: u16 = 0x2D;
pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_RSHIFT: u16 = 0xA1;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_RCONTROL: u16 = 0xA3;
pub const VK_LMENU: u16 = 0xA4;
pub const VK_RMENU: u16 = 0xA5;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_RWIN: u16 = 0x5C;
pub const VK_V: u16 = 0x56;

pub const INTEGRITY_HIGH: u32 = 0x3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteChord {
    CtrlV,
    ShiftInsert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestorePolicy {
    RestoreAfterDelay,
    SkipRestore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteProfile {
    pub chord: PasteChord,
    pub restore_policy: RestorePolicy,
}

impl Default for PasteProfile {
    fn default() -> Self {
        Self {
            chord: PasteChord::CtrlV,
            restore_policy: RestorePolicy::RestoreAfterDelay,
        }
    }
}

const APP_PASTE_PROFILES: &[(&str, PasteProfile)] = &[
    (
        "mintty.exe",
        PasteProfile {
            chord: PasteChord::ShiftInsert,
            restore_policy: RestorePolicy::RestoreAfterDelay,
        },
    ),
    (
        "putty.exe",
        PasteProfile {
            chord: PasteChord::ShiftInsert,
            restore_policy: RestorePolicy::RestoreAfterDelay,
        },
    ),
    (
        "mstsc.exe",
        PasteProfile {
            chord: PasteChord::CtrlV,
            restore_policy: RestorePolicy::SkipRestore,
        },
    ),
    (
        "wfica32.exe",
        PasteProfile {
            chord: PasteChord::CtrlV,
            restore_policy: RestorePolicy::SkipRestore,
        },
    ),
    (
        "vmconnect.exe",
        PasteProfile {
            chord: PasteChord::CtrlV,
            restore_policy: RestorePolicy::SkipRestore,
        },
    ),
    (
        "vmware-vmx.exe",
        PasteProfile {
            chord: PasteChord::CtrlV,
            restore_policy: RestorePolicy::SkipRestore,
        },
    ),
];

pub fn paste_profile_for_exe(exe_name: Option<&str>) -> PasteProfile {
    let Some(raw) = exe_name else {
        return PasteProfile::default();
    };
    let filename = executable_filename(raw).unwrap_or(raw);
    APP_PASTE_PROFILES
        .iter()
        .find(|(name, _)| filename.eq_ignore_ascii_case(name))
        .map_or_else(PasteProfile::default, |(_, profile)| *profile)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModifierSnapshot {
    pub lshift: bool,
    pub rshift: bool,
    pub lctrl: bool,
    pub rctrl: bool,
    pub lalt: bool,
    pub ralt: bool,
    pub lwin: bool,
    pub rwin: bool,
}

impl ModifierSnapshot {
    pub fn from_async_states(read_state: impl Fn(u16) -> i16) -> Self {
        let is_down = |vk| read_state(vk) < 0;
        Self {
            lshift: is_down(VK_LSHIFT),
            rshift: is_down(VK_RSHIFT),
            lctrl: is_down(VK_LCONTROL),
            rctrl: is_down(VK_RCONTROL),
            lalt: is_down(VK_LMENU),
            ralt: is_down(VK_RMENU),
            lwin: is_down(VK_LWIN),
            rwin: is_down(VK_RWIN),
        }
    }

    pub fn has_interfering_modifiers_for(&self, chord: PasteChord) -> bool {
        match chord {
            PasteChord::CtrlV => {
                self.lshift || self.rshift || self.lalt || self.ralt || self.lwin || self.rwin
            }
            PasteChord::ShiftInsert => {
                self.lctrl || self.rctrl || self.lalt || self.ralt || self.lwin || self.rwin
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyAction {
    pub vk: u16,
    pub key_up: bool,
    pub extended: bool,
    pub extra_info: usize,
}

impl KeyAction {
    pub const fn down(vk: u16, extended: bool) -> Self {
        Self {
            vk,
            key_up: false,
            extended,
            extra_info: INPUT_MARKER,
        }
    }

    pub const fn up(vk: u16, extended: bool) -> Self {
        Self {
            vk,
            key_up: true,
            extended,
            extra_info: INPUT_MARKER,
        }
    }
}

pub fn wait_for_modifier_release_for_chord<R, S>(
    chord: PasteChord,
    timeout: Duration,
    poll_interval: Duration,
    mut read_modifiers: R,
    mut sleep: S,
) -> ModifierSnapshot
where
    R: FnMut() -> ModifierSnapshot,
    S: FnMut(Duration),
{
    let mut snapshot = read_modifiers();
    if !snapshot.has_interfering_modifiers_for(chord)
        || timeout.is_zero()
        || poll_interval.is_zero()
    {
        return snapshot;
    }

    let mut elapsed = Duration::ZERO;
    while elapsed < timeout {
        let step = poll_interval.min(timeout - elapsed);
        if step.is_zero() {
            break;
        }
        sleep(step);
        elapsed += step;
        snapshot = read_modifiers();
        if !snapshot.has_interfering_modifiers_for(chord) {
            break;
        }
    }
    snapshot
}

pub fn build_paste_key_sequence_for(
    held: ModifierSnapshot,
    chord: PasteChord,
    layout_has_altgr: bool,
) -> Vec<KeyAction> {
    let mut actions = Vec::with_capacity(12);
    let altgr_held = held.ralt && layout_has_altgr;

    match chord {
        PasteChord::CtrlV => {
            // On AltGr layouts Windows pairs Right Alt with a synthetic Left Ctrl; releasing
            // Right Alt before Left Ctrl down also clears that synthetic Left Ctrl.
            let physical_ctrl_held = held.rctrl || (held.lctrl && !altgr_held);

            if altgr_held {
                actions.push(KeyAction::up(VK_RMENU, true));
            }

            if physical_ctrl_held {
                if held.lwin {
                    actions.push(KeyAction::up(VK_LWIN, true));
                }
                if held.rwin {
                    actions.push(KeyAction::up(VK_RWIN, true));
                }
                if held.lalt {
                    actions.push(KeyAction::up(VK_LMENU, false));
                }
                if held.ralt && !altgr_held {
                    actions.push(KeyAction::up(VK_RMENU, true));
                }
                if held.lshift {
                    actions.push(KeyAction::up(VK_LSHIFT, false));
                }
                if held.rshift {
                    actions.push(KeyAction::up(VK_RSHIFT, false));
                }
                actions.push(KeyAction::down(VK_V, false));
                actions.push(KeyAction::up(VK_V, false));
            } else {
                let mask_with_ctrl =
                    held.lwin || held.rwin || held.lalt || (held.ralt && !altgr_held);
                if mask_with_ctrl {
                    actions.push(KeyAction::down(VK_LCONTROL, false));
                    if held.lwin {
                        actions.push(KeyAction::up(VK_LWIN, true));
                    }
                    if held.rwin {
                        actions.push(KeyAction::up(VK_RWIN, true));
                    }
                    if held.lalt {
                        actions.push(KeyAction::up(VK_LMENU, false));
                    }
                    if held.ralt && !altgr_held {
                        actions.push(KeyAction::up(VK_RMENU, true));
                    }
                    if held.lshift {
                        actions.push(KeyAction::up(VK_LSHIFT, false));
                    }
                    if held.rshift {
                        actions.push(KeyAction::up(VK_RSHIFT, false));
                    }
                } else {
                    if held.lshift {
                        actions.push(KeyAction::up(VK_LSHIFT, false));
                    }
                    if held.rshift {
                        actions.push(KeyAction::up(VK_RSHIFT, false));
                    }
                    actions.push(KeyAction::down(VK_LCONTROL, false));
                }

                actions.push(KeyAction::down(VK_V, false));
                actions.push(KeyAction::up(VK_V, false));
                actions.push(KeyAction::up(VK_LCONTROL, false));
            }
        }
        PasteChord::ShiftInsert => {
            if altgr_held {
                actions.push(KeyAction::up(VK_RMENU, true));
            }

            let release_lctrl = held.lctrl && !altgr_held;
            let release_rctrl = held.rctrl;
            let need_mask = held.lwin || held.rwin || held.lalt || (held.ralt && !altgr_held);

            if need_mask {
                let mask_with_temp_ctrl = !release_lctrl && !release_rctrl;
                if mask_with_temp_ctrl {
                    actions.push(KeyAction::down(VK_LCONTROL, false));
                }
                if held.lwin {
                    actions.push(KeyAction::up(VK_LWIN, true));
                }
                if held.rwin {
                    actions.push(KeyAction::up(VK_RWIN, true));
                }
                if held.lalt {
                    actions.push(KeyAction::up(VK_LMENU, false));
                }
                if held.ralt && !altgr_held {
                    actions.push(KeyAction::up(VK_RMENU, true));
                }
                if mask_with_temp_ctrl {
                    actions.push(KeyAction::up(VK_LCONTROL, false));
                }
            }
            if release_lctrl {
                actions.push(KeyAction::up(VK_LCONTROL, false));
            }
            if release_rctrl {
                actions.push(KeyAction::up(VK_RCONTROL, true));
            }

            let shift_held = held.lshift || held.rshift;
            if !shift_held {
                actions.push(KeyAction::down(VK_LSHIFT, false));
            }
            actions.push(KeyAction::down(VK_INSERT, true));
            actions.push(KeyAction::up(VK_INSERT, true));
            if !shift_held {
                actions.push(KeyAction::up(VK_LSHIFT, false));
            }
        }
    }

    actions
}

pub fn unmatched_key_ups(actions: &[KeyAction], inserted: usize) -> Vec<KeyAction> {
    let prefix = &actions[..inserted.min(actions.len())];
    let mut pressed: Vec<(u16, bool)> = Vec::new();
    for action in prefix {
        if !action.key_up {
            pressed.push((action.vk, action.extended));
        } else if let Some(pos) = pressed.iter().rposition(|&(vk, _)| vk == action.vk) {
            pressed.remove(pos);
        }
    }
    pressed
        .into_iter()
        .rev()
        .map(|(vk, extended)| KeyAction::up(vk, extended))
        .collect()
}

pub fn send_actions_with<F>(actions: &[KeyAction], mut send_batch: F) -> Result<()>
where
    F: FnMut(&[KeyAction]) -> (usize, Option<u32>),
{
    if actions.is_empty() {
        return Ok(());
    }
    let (sent, last_err) = send_batch(actions);
    if sent == actions.len() {
        return Ok(());
    }
    if sent == 0 {
        let err = last_err.unwrap_or(0);
        return Err(InflectError::Deliver(format!(
            "SendInput inserted 0/{} keyboard events (win32 error {err})",
            actions.len()
        )));
    }
    let cleanup = unmatched_key_ups(actions, sent);
    if !cleanup.is_empty() {
        let _ = send_batch(&cleanup);
    }
    Err(InflectError::Deliver(format!(
        "SendInput inserted {sent}/{} keyboard events",
        actions.len()
    )))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetTokenProbe {
    Integrity(u32),
    AccessDenied,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfPrivilege {
    pub pid: u32,
    pub integrity_rid: Option<u32>,
    pub has_ui_access: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UipiAccess {
    Allowed,
    BlockedElevated,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundTarget {
    pub hwnd: usize,
    pub exe_name: Option<String>,
    /// Window class of `hwnd`, when it could be read.
    pub class_name: Option<String>,
    pub uipi: UipiAccess,
}

/// Returns true when pasting into a window of the current process must be refused.
pub const fn should_block_self_target(
    target_pid: u32,
    self_pid: u32,
    allow_self_target: bool,
) -> bool {
    !allow_self_target && target_pid != 0 && self_pid != 0 && target_pid == self_pid
}

pub fn evaluate_uipi_access(
    self_priv: SelfPrivilege,
    target_pid: u32,
    target_probe: TargetTokenProbe,
) -> UipiAccess {
    if target_pid == 0 {
        return UipiAccess::Unknown;
    }
    if target_pid == self_priv.pid {
        return UipiAccess::Allowed;
    }
    let Some(self_rid) = self_priv.integrity_rid else {
        return UipiAccess::Unknown;
    };

    match target_probe {
        TargetTokenProbe::Unavailable => UipiAccess::Unknown,
        TargetTokenProbe::AccessDenied => UipiAccess::BlockedElevated,
        TargetTokenProbe::Integrity(target_rid) => {
            if target_rid <= self_rid || (self_priv.has_ui_access && target_rid <= INTEGRITY_HIGH) {
                UipiAccess::Allowed
            } else {
                UipiAccess::BlockedElevated
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardWriteError {
    /// Failed before calling `EmptyClipboard`; the clipboard is still intact.
    BeforeEmpty(InflectError),
    /// Failed after `EmptyClipboard` succeeded; caller must restore any captured snapshot.
    AfterEmpty(InflectError),
}

impl ClipboardWriteError {
    pub fn into_error(self) -> InflectError {
        match self {
            Self::BeforeEmpty(err) | Self::AfterEmpty(err) => err,
        }
    }
}

pub trait ClipboardLock {
    fn content(&self) -> ClipboardContent;
    fn capture_snapshot(&self) -> ClipboardSnapshot;
    fn write_text(
        &self,
        text: &str,
        opts: WriteOptions,
    ) -> std::result::Result<u32, ClipboardWriteError>;
    fn restore_snapshot(&self, snapshot: &ClipboardSnapshot) -> Result<()>;
}

pub trait DeliveryBackend {
    fn inspect_foreground_target(&self) -> ForegroundTarget;
    fn current_foreground_hwnd(&self) -> usize;
    fn is_blocked_self_target(&self, _hwnd: usize) -> bool {
        false
    }
    fn clipboard_sequence_number(&self) -> u32;
    fn active_layout_has_altgr(&self) -> bool;
    fn with_clipboard_lock<R>(&self, f: impl FnOnce(&dyn ClipboardLock) -> Result<R>) -> Result<R>;
    fn write_private_clipboard(&self, target: &Path, text: &str) -> Result<()>;
    fn read_modifiers(&self) -> ModifierSnapshot;
    fn sleep(&self, duration: Duration);
    fn send_key_sequence(&self, actions: &[KeyAction]) -> Result<()>;
    fn arm_restore_worker(&self);
    fn now(&self) -> Instant;
}

pub struct DeliveryConfig<'a> {
    pub restore_delay: Duration,
    pub modifier_timeout: Duration,
    pub modifier_poll_interval: Duration,
    pub pasteboard_base_dir: &'a Path,
    pub pasteboard_env: Option<&'a str>,
}

fn write_clipboard_only(
    backend: &impl DeliveryBackend,
    restore_state: &Mutex<RestoreStateMachine>,
    text: &str,
    config: &DeliveryConfig<'_>,
) -> Result<()> {
    let target =
        resolve_pasteboard_target(config.pasteboard_base_dir, config.pasteboard_env, false);
    match target {
        PasteboardTarget::PrivateFile(path) => {
            backend.write_private_clipboard(&path, text)?;
            Ok(())
        }
        PasteboardTarget::SystemClipboard => {
            let deadline = backend.now() + COPY_ONLY_MAX_WAIT;
            loop {
                let attempt = backend.with_clipboard_lock(|lock| {
                    lock.write_text(
                        text,
                        WriteOptions {
                            exclude_from_history: false,
                            paste_generation: None,
                        },
                    )
                    .map_err(ClipboardWriteError::into_error)?;
                    let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
                    guard.forget();
                    Ok(())
                });
                match attempt {
                    Ok(()) => return Ok(()),
                    Err(err) if backend.now() >= deadline => return Err(err),
                    // Busy clipboard or a failed write. Writing the same text again is safe.
                    Err(_) => backend.sleep(COPY_ONLY_RETRY_INTERVAL),
                }
            }
        }
    }
}

/// How often the words are put on the clipboard when something else takes their place before the
/// paste. One round is a copy the user made just then. More is a program that rewrites every copy.
const PUT_TEXT_ATTEMPTS: u32 = 3;

/// Puts `text` on the clipboard for the paste, and returns its generation and whether the content
/// from before comes back after it. A copy the user makes meanwhile becomes the content that comes
/// back, and the words go on the clipboard again.
fn put_text_for_paste(
    backend: &impl DeliveryBackend,
    restore_state: &Mutex<RestoreStateMachine>,
    text: &str,
    behavior: &PasteBehavior,
    want_restore: bool,
) -> Result<(u64, bool)> {
    for _ in 0..PUT_TEXT_ATTEMPTS {
        let (generation, written_seq, effective_restore) =
            write_text_for_paste(backend, restore_state, text, behavior, want_restore)
                .inspect_err(|_| cancel_unsent(restore_state))?;
        let is_ours = backend.clipboard_sequence_number() == written_seq
            || backend
                .with_clipboard_lock(|lock| {
                    Ok(lock.content() == ClipboardContent::Paste(generation))
                })
                .unwrap_or(false);
        if is_ours {
            return Ok((generation, effective_restore));
        }
    }
    cancel_unsent(restore_state);
    Err(InflectError::Deliver(
        "clipboard changed before paste".to_owned(),
    ))
}

/// Forgets the restore of words that were written and not pasted. One that waits for its time
/// after an earlier paste stays.
fn cancel_unsent(restore_state: &Mutex<RestoreStateMachine>) {
    let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(pending) = &guard.pending
        && pending.schedule == RestoreSchedule::InFlight
    {
        let generation = pending.generation;
        guard.cancel_if_generation(generation);
    }
}

fn cancel_restore(restore_state: &Mutex<RestoreStateMachine>, generation: u64) {
    let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
    guard.cancel_if_generation(generation);
}

/// Puts the clipboard back at once, after words that were not pasted.
fn put_back(
    backend: &impl DeliveryBackend,
    restore_state: &Mutex<RestoreStateMachine>,
    generation: u64,
    effective_restore: bool,
) {
    if effective_restore {
        let rollback = backend.with_clipboard_lock(|lock| {
            let content = lock.content();
            let taken = {
                let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.take_restore_entry_if_generation(generation, content)
            };
            if let Some((pending, snapshot)) = taken
                && let Err(restore_err) = lock.restore_snapshot(&snapshot)
            {
                let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
                if guard.pending.is_none() {
                    guard.pending = Some(pending);
                    guard.preserved_snapshot = Some(snapshot);
                }
                return Err(restore_err);
            }
            Ok(())
        });
        if rollback.is_err() {
            let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
            guard.schedule_restore(
                generation,
                backend.now(),
                Duration::ZERO,
                RESTORE_RETRY_GIVE_UP,
            );
            drop(guard);
            backend.arm_restore_worker();
        }
    } else {
        cancel_restore(restore_state, generation);
    }
}

/// One attempt of `put_text_for_paste`. Also returns the clipboard's number after the write.
fn write_text_for_paste(
    backend: &impl DeliveryBackend,
    restore_state: &Mutex<RestoreStateMachine>,
    text: &str,
    behavior: &PasteBehavior,
    want_restore: bool,
) -> Result<(u64, u32, bool)> {
    backend.with_clipboard_lock(|lock| {
        let content = lock.content();
        let (action, generation) = {
            let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
            let action = guard.decide_snapshot(content, want_restore);
            let generation = guard.next_generation();
            (action, generation)
        };
        let captured = match action {
            SnapshotAction::CaptureFresh => Some(lock.capture_snapshot()),
            SnapshotAction::ReusePreserved | SnapshotAction::DropPreserved => None,
        };
        let effective_restore = match action {
            SnapshotAction::CaptureFresh => captured
                .as_ref()
                .is_some_and(ClipboardSnapshot::should_restore),
            SnapshotAction::ReusePreserved => true,
            SnapshotAction::DropPreserved => false,
        };
        let write_opts = write_options_for_delivery(behavior).with_generation(generation);
        match lock.write_text(text, write_opts) {
            Ok(written_seq) => {
                let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.record_in_flight(generation, captured, effective_restore);
                Ok((generation, written_seq, effective_restore))
            }
            Err(ClipboardWriteError::BeforeEmpty(err)) => Err(err),
            Err(ClipboardWriteError::AfterEmpty(err)) => {
                let rollback = {
                    let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
                    let preserved = guard.preserved_snapshot.take();
                    guard.pending = None;
                    captured.or(preserved)
                };
                if let Some(snap) = rollback.as_ref().filter(|s| s.should_restore()) {
                    let _ = lock.restore_snapshot(snap);
                }
                Err(err)
            }
        }
    })
}

pub fn deliver_with_backend(
    backend: &impl DeliveryBackend,
    restore_state: &Mutex<RestoreStateMachine>,
    text: &str,
    behavior: &PasteBehavior,
    config: &DeliveryConfig<'_>,
) -> Result<DeliveryOutcome> {
    deliver(backend, restore_state, text, behavior, config, false)
}

/// For words that are safe elsewhere: pastes them, and leaves the clipboard as it was, also when
/// they do not reach a window.
pub fn paste_and_put_back_with_backend(
    backend: &impl DeliveryBackend,
    restore_state: &Mutex<RestoreStateMachine>,
    text: &str,
    config: &DeliveryConfig<'_>,
) -> Result<DeliveryOutcome> {
    let behavior = PasteBehavior {
        paste_at_cursor: true,
        restore_clipboard: true,
    };
    deliver(backend, restore_state, text, &behavior, config, true)
}

fn deliver(
    backend: &impl DeliveryBackend,
    restore_state: &Mutex<RestoreStateMachine>,
    text: &str,
    behavior: &PasteBehavior,
    config: &DeliveryConfig<'_>,
    always_put_back: bool,
) -> Result<DeliveryOutcome> {
    if text.is_empty() {
        return Err(InflectError::Deliver(
            "cannot deliver empty text".to_owned(),
        ));
    }
    if text.contains('\0') {
        return Err(InflectError::Deliver(
            "cannot deliver text containing embedded NUL characters".to_owned(),
        ));
    }

    if !behavior.paste_at_cursor {
        write_clipboard_only(backend, restore_state, text, config)?;
        return Ok(DeliveryOutcome::CopiedToClipboard);
    }

    let target = backend.inspect_foreground_target();
    if backend.is_blocked_self_target(target.hwnd) {
        // Leave the clipboard write to the caller (`inflect-engine/src/runtime/delivery.rs`),
        // which copies once on error and reports clipboard fallback.
        return Err(InflectError::Deliver(SELF_TARGET_ERROR.to_owned()));
    }
    if target
        .class_name
        .as_deref()
        .is_some_and(is_shell_tray_class)
    {
        // Same contract as above: the caller copies once and reports the clipboard fallback.
        return Err(InflectError::Deliver(SHELL_TARGET_ERROR.to_owned()));
    }
    if target.uipi == UipiAccess::BlockedElevated {
        // Leave the clipboard write to the caller (`inflect-engine/src/runtime/delivery.rs`),
        // which copies once on error while preserving `ELEVATED_TARGET_ERROR`.
        return Err(InflectError::Deliver(ELEVATED_TARGET_ERROR.to_owned()));
    }

    let profile = paste_profile_for_exe(target.exe_name.as_deref());
    let fetches_at_once = profile.restore_policy == RestorePolicy::RestoreAfterDelay;
    let want_restore = always_put_back
        || (behavior.restore_clipboard && fetches_at_once && target.uipi != UipiAccess::Unknown);
    let restore_delay = if fetches_at_once {
        config.restore_delay
    } else {
        config.restore_delay.max(REMOTE_RESTORE_DELAY)
    };

    wait_for_modifier_release_for_chord(
        profile.chord,
        config.modifier_timeout,
        config.modifier_poll_interval,
        || backend.read_modifiers(),
        |d| backend.sleep(d),
    );

    let (generation, effective_restore) =
        put_text_for_paste(backend, restore_state, text, behavior, want_restore)?;

    // Read again, because the work on the clipboard takes time. A Ctrl let go meanwhile would
    // leave a bare V, which types the letter.
    let held = backend.read_modifiers();
    let layout_has_altgr = held.ralt && backend.active_layout_has_altgr();
    let actions = build_paste_key_sequence_for(held, profile.chord, layout_has_altgr);

    // Last check before the keys go out, after every step that can take time: reopening the
    // clipboard above may wait on another program. Windows does not bind injected keys to a
    // window, so this narrows the race and cannot close it.
    let current_hwnd = backend.current_foreground_hwnd();
    if target.hwnd == 0 || current_hwnd != target.hwnd {
        if always_put_back {
            put_back(backend, restore_state, generation, effective_restore);
            return Err(InflectError::Deliver(TARGET_CHANGED_ERROR.to_owned()));
        }
        cancel_restore(restore_state, generation);
        // The text is on the clipboard and was just confirmed to be ours, and no restore will
        // remove it. Report the copy. An error would make the caller write it a second time.
        return Ok(DeliveryOutcome::CopiedToClipboard);
    }

    if let Err(err) = backend.send_key_sequence(&actions) {
        put_back(backend, restore_state, generation, effective_restore);
        return Err(err);
    }

    if effective_restore {
        let sent_at = backend.now();
        {
            let mut guard = restore_state.lock().unwrap_or_else(|e| e.into_inner());
            guard.schedule_restore(generation, sent_at, restore_delay, RESTORE_RETRY_GIVE_UP);
        }
        backend.arm_restore_worker();
    }
    Ok(DeliveryOutcome::Pasted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::clipboard_logic::SnapshotCompleteness;
    use std::cell::{Cell, RefCell};

    // Failure modes covered:
    // 1. Foreground window belonging to Onset's own process is pasted into instead of
    //    failing with InflectError::Deliver so the engine's clipboard fallback runs.
    // 2. Blocking a self-process target touches the clipboard or sends keystrokes before
    //    returning the delivery error.
    // 3. The engine's clipboard-only fallback (paste_at_cursor = false) gets blocked by
    //    the self-process paste guard instead of copying to the clipboard.
    // 4. An explicit opt-in (allow_self_target = true, used by paste-check) still blocks
    //    self-process targets, or blocks other processes when allow_self_target = false.

    struct SelfTargetBackend {
        clipboard_writes: Cell<usize>,
        sent_keys: Cell<usize>,
        armed_worker: Cell<usize>,
        text: RefCell<Option<String>>,
    }

    impl SelfTargetBackend {
        fn new() -> Self {
            Self {
                clipboard_writes: Cell::new(0),
                sent_keys: Cell::new(0),
                armed_worker: Cell::new(0),
                text: RefCell::new(Some("original".to_owned())),
            }
        }
    }

    impl ClipboardLock for SelfTargetBackend {
        fn content(&self) -> ClipboardContent {
            ClipboardContent::Other
        }
        fn capture_snapshot(&self) -> ClipboardSnapshot {
            ClipboardSnapshot {
                formats: Vec::new(),
                truncated: false,
                completeness: SnapshotCompleteness::EmptyClipboard,
            }
        }
        fn write_text(
            &self,
            text: &str,
            _opts: WriteOptions,
        ) -> std::result::Result<u32, ClipboardWriteError> {
            self.clipboard_writes.set(self.clipboard_writes.get() + 1);
            *self.text.borrow_mut() = Some(text.to_owned());
            Ok(2)
        }
        fn restore_snapshot(&self, _snapshot: &ClipboardSnapshot) -> Result<()> {
            Ok(())
        }
    }

    impl DeliveryBackend for SelfTargetBackend {
        fn inspect_foreground_target(&self) -> ForegroundTarget {
            ForegroundTarget {
                hwnd: 0x4242,
                exe_name: None,
                class_name: None,
                uipi: UipiAccess::Allowed,
            }
        }
        fn current_foreground_hwnd(&self) -> usize {
            0x4242
        }
        fn is_blocked_self_target(&self, hwnd: usize) -> bool {
            hwnd == 0x4242
        }
        fn clipboard_sequence_number(&self) -> u32 {
            2
        }
        fn active_layout_has_altgr(&self) -> bool {
            false
        }
        fn with_clipboard_lock<R>(
            &self,
            f: impl FnOnce(&dyn ClipboardLock) -> Result<R>,
        ) -> Result<R> {
            f(self)
        }
        fn write_private_clipboard(&self, _target: &Path, _text: &str) -> Result<()> {
            Ok(())
        }
        fn read_modifiers(&self) -> ModifierSnapshot {
            ModifierSnapshot::default()
        }
        fn sleep(&self, _duration: Duration) {}
        fn send_key_sequence(&self, _actions: &[KeyAction]) -> Result<()> {
            self.sent_keys.set(self.sent_keys.get() + 1);
            Ok(())
        }
        fn arm_restore_worker(&self) {
            self.armed_worker.set(self.armed_worker.get() + 1);
        }
        fn now(&self) -> Instant {
            Instant::now()
        }
    }

    #[test]
    fn self_target_policy_blocks_same_pid_unless_explicitly_opted_in() {
        assert!(should_block_self_target(1234, 1234, false));
        assert!(!should_block_self_target(1234, 1234, true));
        assert!(!should_block_self_target(5678, 1234, false));
        assert!(!should_block_self_target(0, 1234, false));
        assert!(!should_block_self_target(1234, 0, false));
    }

    #[test]
    fn deliver_rejects_self_target_without_touching_clipboard_and_allows_fallback_copy() {
        let cfg = DeliveryConfig {
            restore_delay: Duration::from_millis(250),
            modifier_timeout: Duration::from_millis(20),
            modifier_poll_interval: Duration::from_millis(5),
            pasteboard_base_dir: Path::new("/tmp/onset-self-target-test"),
            pasteboard_env: None,
        };
        let backend = SelfTargetBackend::new();
        let state = Mutex::new(RestoreStateMachine::default());

        let err = deliver_with_backend(&backend, &state, "hello", &PasteBehavior::default(), &cfg)
            .unwrap_err();
        assert_eq!(err, InflectError::Deliver(SELF_TARGET_ERROR.to_owned()));
        assert_eq!(backend.clipboard_writes.get(), 0);
        assert_eq!(backend.sent_keys.get(), 0);
        assert_eq!(backend.armed_worker.get(), 0);
        assert_eq!(backend.text.borrow().as_deref(), Some("original"));

        // Clipboard-only fallback (paste_at_cursor = false) still succeeds once.
        let fallback = deliver_with_backend(
            &backend,
            &state,
            "hello",
            &PasteBehavior {
                paste_at_cursor: false,
                restore_clipboard: false,
            },
            &cfg,
        )
        .unwrap();
        assert_eq!(fallback, DeliveryOutcome::CopiedToClipboard);
        assert_eq!(backend.clipboard_writes.get(), 1);
        assert_eq!(backend.sent_keys.get(), 0);
        assert_eq!(backend.text.borrow().as_deref(), Some("hello"));
    }
}
