use crate::hotkey::state::{
    CompiledBinding, DispatchDecision, HotkeyConfig, HotkeyStateMachine, KeyEventKind, KeyInput,
    ModifierState, PhysicalKey,
};
use crate::hotkey::tap_select::TapSignals;
use crate::windows::INPUT_MARKER;
use crate::windows::keycodes::{
    ALL_WINDOWS_MODIFIER_KEYS, KEYBOARD_OVERRUN_MAKE_CODE, LLKHF_EXTENDED, LLKHF_INJECTED,
    LLKHF_LOWER_IL_INJECTED, RI_KEY_BREAK, RI_KEY_E0, VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU,
    is_altgr_synthetic_lctrl_scan, is_mapped_keyboard_vk, vk_to_physical,
};
use inflect_core::{HotkeyEvent, HotkeyEventKind, HotkeyTimestampUnit, Modifier};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const ACCEPT_INJECTED_ENV: &str = "INFLECT_HOTKEY_ACCEPT_INJECTED";
/// Maximum plausible delivery delay between `KBDLLHOOKSTRUCT.time` and the hook callback.
pub const EVENT_TIMESTAMP_PLAUSIBILITY_MS: u64 = 5_000;
/// Maximum interval between a `0x1D` Left Control and Right Alt key-down on an AltGr layout for
/// the Left Control to be treated as an RDP/VM synthetic AltGr prefix. Widened beyond two
/// 15.6 ms `GetTickCount` ticks so pairs straddling a tick boundary still match.
pub const ALTGR_PAIR_WINDOW_MS: u32 = 40;
/// One-shot timer used while an ambiguous `0x1D` Left Control press is held back on an AltGr
/// layout for a binding that involves Left Control.
pub const ALTGR_DEFER_TIMER_MS: u32 = ALTGR_PAIR_WINDOW_MS;
/// Number of consecutive unmatched hardware Raw Input keyboard events required before the witness
/// concludes `WH_KEYBOARD_LL` was silently evicted and triggers an automatic reinstall.
pub const RAW_WITNESS_AUTO_REINSTALL_THRESHOLD: u32 = 3;
/// Initial backoff after an unproven witness reinstall when Raw Input packets remain unmatched.
pub const WITNESS_REINSTALL_COOLDOWN_MS: u64 = 5_000;
/// Maximum exponential backoff between witness probe reinstalls while LL callbacks stay absent.
pub const WITNESS_REINSTALL_MAX_COOLDOWN_MS: u64 = 60_000;
/// Maximum delivery skew between a `WH_KEYBOARD_LL` callback and its matching `WM_INPUT` packet.
pub const WITNESS_MATCH_WINDOW_MS: u64 = 2_000;
/// Maximum unmatched recent LL events retained for matching against queued `WM_INPUT` packets.
pub const WITNESS_EVENT_CAPACITY: usize = 64;
const WITNESS_UNMATCHED_RAW_CAPACITY: usize = 16;

pub const HOLD_POLL_INTERVAL_MS: u32 = 250;
pub const STOP_JOIN_TIMEOUT: Duration = Duration::from_secs(2);
pub const HID_USAGE_PAGE_GENERIC: u16 = 0x01;
pub const HID_USAGE_GENERIC_KEYBOARD: u16 = 0x06;

pub const WM_KEYDOWN_MSG: u32 = 0x0100;
pub const WM_KEYUP_MSG: u32 = 0x0101;
pub const WM_SYSKEYDOWN_MSG: u32 = 0x0104;
pub const WM_SYSKEYUP_MSG: u32 = 0x0105;

pub const PBT_APMSUSPEND_VAL: usize = 0x0004;
pub const PBT_APMRESUMECRITICAL_VAL: usize = 0x0006;
pub const PBT_APMRESUMESUSPEND_VAL: usize = 0x0007;
pub const PBT_APMRESUMESTANDBY_VAL: usize = 0x0008;
pub const PBT_APMRESUMEAUTOMATIC_VAL: usize = 0x0012;

pub const WTS_CONSOLE_CONNECT_VAL: usize = 0x1;
pub const WTS_CONSOLE_DISCONNECT_VAL: usize = 0x2;
pub const WTS_REMOTE_CONNECT_VAL: usize = 0x3;
pub const WTS_REMOTE_DISCONNECT_VAL: usize = 0x4;
pub const WTS_SESSION_LOGON_VAL: usize = 0x5;
pub const WTS_SESSION_LOGOFF_VAL: usize = 0x6;
pub const WTS_SESSION_LOCK_VAL: usize = 0x7;
pub const WTS_SESSION_UNLOCK_VAL: usize = 0x8;

pub const EVENT_SYSTEM_FOREGROUND_VAL: u32 = 0x0003;
pub const EVENT_SYSTEM_DESKTOPSWITCH_VAL: u32 = 0x0020;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawKeyTransition {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawLlKeyEvent {
    pub transition: RawKeyTransition,
    pub vk_code: u32,
    pub scan_code: u32,
    pub flags: u32,
    pub time_ms: u32,
    pub extra_info: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventFilterOutcome {
    IgnoreMarker,
    IgnoreInjected,
    Accept,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsEventTimeSource {
    TickCount,
    CallbackTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawKeyboardPacket {
    pub is_keyboard_type: bool,
    pub has_device: bool,
    pub vkey: u16,
    pub make_code: u16,
    pub flags: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedRawKey {
    pub key: PhysicalKey,
    pub transition: RawKeyTransition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawKeyboardProcessResult {
    pub witness: WitnessDecision,
    pub release_event: Option<(HotkeyEvent, u64)>,
    pub should_reinstall_hook: bool,
    pub reenable_confirmed_count: Option<u64>,
    pub ignored: bool,
}

impl RawKeyboardProcessResult {
    pub const fn ignored() -> Self {
        Self {
            witness: WitnessDecision::Healthy,
            release_event: None,
            should_reinstall_hook: false,
            reenable_confirmed_count: None,
            ignored: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedWindowsEventTime {
    pub source: WindowsEventTimeSource,
    pub monotonic_ns: u64,
    pub epoch_ms: u64,
}

impl ResolvedWindowsEventTime {
    pub const fn monotonic_ms(&self) -> u64 {
        self.monotonic_ns / 1_000_000
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemNotice {
    PowerSuspend,
    PowerResume,
    SessionLock,
    SessionUnlock,
    SessionDisconnect,
    SessionConnect,
    SessionLogoff,
    SessionLogon,
    DesktopSwitch,
    ForegroundChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticePlan {
    pub reconcile_keys: bool,
    pub reconcile_only_if_active: bool,
    pub force_release_hold: bool,
    pub refresh_hook: bool,
    pub refresh_layout: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WitnessDecision {
    Healthy,
    Watch,
    ReinstallHook,
    SuppressedByCooldown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnsureActiveOutcome {
    AlreadyEnabled,
    Reenabled { count: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodedKeyInputs {
    None,
    One(KeyInput),
    Two(KeyInput, KeyInput),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutLookup {
    Known { has_altgr: bool },
    NeedsRefresh,
}

#[derive(Debug, Clone)]
pub struct LayoutAltGrCache {
    current_hkl: isize,
    current_has_altgr: bool,
    entries: [Option<(isize, bool)>; 8],
    next_slot: usize,
}

impl LayoutAltGrCache {
    pub fn new(initial_hkl: isize, initial_has_altgr: bool) -> Self {
        let mut entries = [None; 8];
        let mut next_slot = 0;
        if initial_hkl != 0 {
            entries[0] = Some((initial_hkl, initial_has_altgr));
            next_slot = 1;
        }
        Self {
            current_hkl: initial_hkl,
            current_has_altgr: initial_has_altgr,
            entries,
            next_slot,
        }
    }

    pub fn current_hkl(&self) -> isize {
        self.current_hkl
    }

    pub fn current_has_altgr(&self) -> bool {
        self.current_has_altgr
    }

    pub fn check_hkl(&mut self, fg_hkl: isize) -> LayoutLookup {
        if fg_hkl == 0 || fg_hkl == self.current_hkl {
            return LayoutLookup::Known {
                has_altgr: self.current_has_altgr,
            };
        }
        if let Some((_, has_altgr)) = self
            .entries
            .iter()
            .flatten()
            .copied()
            .find(|(hkl, _)| *hkl == fg_hkl)
        {
            self.current_hkl = fg_hkl;
            self.current_has_altgr = has_altgr;
            return LayoutLookup::Known { has_altgr };
        }
        LayoutLookup::NeedsRefresh
    }

    pub fn record_probed(&mut self, hkl: isize, has_altgr: bool) {
        self.current_hkl = hkl;
        self.current_has_altgr = has_altgr;
        if hkl == 0 {
            return;
        }
        for slot in &mut self.entries {
            if let Some((existing, val)) = slot
                && *existing == hkl
            {
                *val = has_altgr;
                return;
            }
        }
        let idx = self.next_slot % self.entries.len();
        self.next_slot = self.next_slot.wrapping_add(1);
        self.entries[idx] = Some((hkl, has_altgr));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LlProcessResult {
    pub prior_event: Option<(HotkeyEvent, u64)>,
    pub decision: DispatchDecision,
    pub monotonic_ns: u64,
    pub time_source: WindowsEventTimeSource,
    pub first_event_triggered: bool,
    pub reenable_confirmed_count: Option<u64>,
    pub needs_menu_mask: bool,
    pub arm_altgr_defer_timer: bool,
    pub cancel_altgr_defer_timer: bool,
    pub ignored_injected_matched_binding: bool,
    pub ignored: bool,
}

impl LlProcessResult {
    pub fn ordered_events(&self) -> [Option<(HotkeyEvent, u64)>; 2] {
        [
            self.prior_event,
            self.decision.event.map(|ev| (ev, self.monotonic_ns)),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeOutcome {
    pub release_event: Option<(HotkeyEvent, u64)>,
    pub should_refresh_hook: bool,
    pub should_refresh_layout: bool,
}

pub struct SharedWindowsBinding {
    pub compiled: Mutex<CompiledBinding>,
    pub generation: AtomicU64,
}

impl SharedWindowsBinding {
    pub fn new(initial: CompiledBinding) -> Self {
        Self {
            compiled: Mutex::new(initial),
            generation: AtomicU64::new(0),
        }
    }

    pub fn publish(&self, compiled: CompiledBinding) {
        let _ = self.try_publish(compiled, || Ok::<(), ()>(()));
    }

    pub fn try_publish<E>(
        &self,
        compiled: CompiledBinding,
        notify: impl FnOnce() -> std::result::Result<(), E>,
    ) -> std::result::Result<(), E> {
        let mut guard = self.compiled.lock().unwrap_or_else(|err| err.into_inner());
        notify()?;
        *guard = compiled;
        self.generation.fetch_add(1, Ordering::Release);
        drop(guard);
        Ok(())
    }
}

pub fn parse_accept_injected_env(value: Option<&str>) -> bool {
    value == Some("1")
}

pub fn decode_ll_transition(wparam: usize) -> Option<RawKeyTransition> {
    match wparam as u32 {
        WM_KEYDOWN_MSG | WM_SYSKEYDOWN_MSG => Some(RawKeyTransition::Down),
        WM_KEYUP_MSG | WM_SYSKEYUP_MSG => Some(RawKeyTransition::Up),
        _ => None,
    }
}

pub fn filter_ll_event(extra_info: usize, flags: u32, accept_injected: bool) -> EventFilterOutcome {
    if extra_info == INPUT_MARKER {
        return EventFilterOutcome::IgnoreMarker;
    }
    if (flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED)) != 0 && !accept_injected {
        return EventFilterOutcome::IgnoreInjected;
    }
    EventFilterOutcome::Accept
}

/// Resolves `KBDLLHOOKSTRUCT.time` (32-bit wrapping `GetTickCount` milliseconds) against the
/// current tick count, monotonic clock, and engine wall-clock epoch milliseconds.
pub fn resolve_windows_event_time(
    raw_tick_ms: u32,
    now_tick_ms: u32,
    now_monotonic_ns: u64,
    now_epoch_ms: u64,
) -> ResolvedWindowsEventTime {
    let fallback = ResolvedWindowsEventTime {
        source: WindowsEventTimeSource::CallbackTime,
        monotonic_ns: now_monotonic_ns,
        epoch_ms: now_epoch_ms,
    };
    if raw_tick_ms == 0 {
        return fallback;
    }
    let age_ms = u64::from(now_tick_ms.wrapping_sub(raw_tick_ms));
    if age_ms > EVENT_TIMESTAMP_PLAUSIBILITY_MS {
        return fallback;
    }
    ResolvedWindowsEventTime {
        source: WindowsEventTimeSource::TickCount,
        monotonic_ns: now_monotonic_ns.saturating_sub(age_ms.saturating_mul(1_000_000)),
        epoch_ms: now_epoch_ms.saturating_sub(age_ms),
    }
}

pub fn classify_power_broadcast(wparam: usize) -> Option<SystemNotice> {
    match wparam {
        PBT_APMSUSPEND_VAL => Some(SystemNotice::PowerSuspend),
        PBT_APMRESUMESUSPEND_VAL
        | PBT_APMRESUMEAUTOMATIC_VAL
        | PBT_APMRESUMECRITICAL_VAL
        | PBT_APMRESUMESTANDBY_VAL => Some(SystemNotice::PowerResume),
        _ => None,
    }
}

pub fn classify_wts_session_change(wparam: usize) -> Option<SystemNotice> {
    match wparam {
        WTS_SESSION_LOCK_VAL => Some(SystemNotice::SessionLock),
        WTS_SESSION_UNLOCK_VAL => Some(SystemNotice::SessionUnlock),
        WTS_CONSOLE_DISCONNECT_VAL | WTS_REMOTE_DISCONNECT_VAL => {
            Some(SystemNotice::SessionDisconnect)
        }
        WTS_CONSOLE_CONNECT_VAL | WTS_REMOTE_CONNECT_VAL => Some(SystemNotice::SessionConnect),
        WTS_SESSION_LOGOFF_VAL => Some(SystemNotice::SessionLogoff),
        WTS_SESSION_LOGON_VAL => Some(SystemNotice::SessionLogon),
        _ => None,
    }
}

pub fn classify_win_event(event: u32) -> Option<SystemNotice> {
    match event {
        EVENT_SYSTEM_DESKTOPSWITCH_VAL => Some(SystemNotice::DesktopSwitch),
        EVENT_SYSTEM_FOREGROUND_VAL => Some(SystemNotice::ForegroundChanged),
        _ => None,
    }
}

pub fn plan_system_notice(notice: SystemNotice) -> NoticePlan {
    match notice {
        SystemNotice::PowerSuspend
        | SystemNotice::SessionLock
        | SystemNotice::SessionDisconnect
        | SystemNotice::SessionLogoff => NoticePlan {
            reconcile_keys: true,
            reconcile_only_if_active: false,
            force_release_hold: true,
            refresh_hook: false,
            refresh_layout: false,
        },
        SystemNotice::PowerResume
        | SystemNotice::SessionUnlock
        | SystemNotice::SessionConnect
        | SystemNotice::SessionLogon => NoticePlan {
            reconcile_keys: true,
            reconcile_only_if_active: false,
            force_release_hold: false,
            refresh_hook: true,
            refresh_layout: true,
        },
        SystemNotice::DesktopSwitch => NoticePlan {
            reconcile_keys: true,
            reconcile_only_if_active: false,
            force_release_hold: true,
            refresh_hook: false,
            refresh_layout: true,
        },
        SystemNotice::ForegroundChanged => NoticePlan {
            reconcile_keys: true,
            reconcile_only_if_active: true,
            force_release_hold: false,
            refresh_hook: false,
            refresh_layout: true,
        },
    }
}

/// Filters `WM_INPUT` packets to genuine hardware keyboard events.
/// Synthetic `SendInput` packets carry `hDevice == null`, and fake/overrun HID packets carry
/// `VKey == 0xFF` without a matching `WH_KEYBOARD_LL` callback.
pub fn raw_keyboard_packet_is_hardware_key(
    is_keyboard_type: bool,
    has_device: bool,
    vkey: u16,
    make_code: u16,
) -> bool {
    is_keyboard_type
        && has_device
        && make_code != KEYBOARD_OVERRUN_MAKE_CODE
        && is_mapped_keyboard_vk(vkey)
}

pub fn decode_raw_keyboard_packet(packet: RawKeyboardPacket) -> Option<DecodedRawKey> {
    if !raw_keyboard_packet_is_hardware_key(
        packet.is_keyboard_type,
        packet.has_device,
        packet.vkey,
        packet.make_code,
    ) {
        return None;
    }
    let extended = (packet.flags & RI_KEY_E0) != 0;
    let transition = if (packet.flags & RI_KEY_BREAK) != 0 {
        RawKeyTransition::Up
    } else {
        RawKeyTransition::Down
    };
    let key = vk_to_physical(
        u32::from(packet.vkey),
        u32::from(packet.make_code),
        extended,
    );
    Some(DecodedRawKey { key, transition })
}

pub fn binding_contains_key(binding: &CompiledBinding, key: PhysicalKey) -> bool {
    match binding {
        CompiledBinding::ModifierOnly(target) => key.matches_modifier(*target),
        CompiledBinding::Combo {
            modifiers,
            modifier_len,
            key: trigger,
            ..
        } => {
            key == *trigger
                || modifiers[..usize::from(*modifier_len)]
                    .iter()
                    .any(|modifier| key.matches_modifier(*modifier))
        }
    }
}

pub fn binding_uses_alt_or_win(binding: &CompiledBinding) -> bool {
    let is_alt_or_win = |m: Modifier| {
        matches!(
            m,
            Modifier::Option
                | Modifier::LeftOption
                | Modifier::RightOption
                | Modifier::Command
                | Modifier::LeftCommand
                | Modifier::RightCommand
        )
    };
    match binding {
        CompiledBinding::ModifierOnly(target) => is_alt_or_win(*target),
        CompiledBinding::Combo {
            modifiers,
            modifier_len,
            ..
        } => modifiers[..usize::from(*modifier_len)]
            .iter()
            .copied()
            .any(is_alt_or_win),
    }
}

pub fn binding_involves_left_control(binding: &CompiledBinding) -> bool {
    let involves = |m: Modifier| matches!(m, Modifier::Control | Modifier::LeftControl);
    match binding {
        CompiledBinding::ModifierOnly(target) => involves(*target),
        CompiledBinding::Combo {
            modifiers,
            modifier_len,
            ..
        } => modifiers[..usize::from(*modifier_len)]
            .iter()
            .copied()
            .any(involves),
    }
}

pub fn event_needs_layout_check(event: RawLlKeyEvent) -> bool {
    let extended = (event.flags & LLKHF_EXTENDED) != 0;
    let is_ordinary_lctrl =
        !is_altgr_synthetic_lctrl_scan(event.vk_code, event.scan_code, extended)
            && (event.vk_code == VK_LCONTROL || (event.vk_code == VK_CONTROL && !extended));
    let is_ralt = event.vk_code == VK_RMENU || (event.vk_code == VK_MENU && extended);
    is_ordinary_lctrl || is_ralt
}

#[derive(Debug, Clone, Default)]
struct SwallowedKeys {
    slots: [Option<PhysicalKey>; 8],
}

impl SwallowedKeys {
    fn contains(&self, key: PhysicalKey) -> bool {
        self.slots.contains(&Some(key))
    }

    fn insert(&mut self, key: PhysicalKey) {
        if self.contains(key) {
            return;
        }
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(key);
        }
    }

    fn remove(&mut self, key: PhysicalKey) -> bool {
        let mut removed = false;
        for slot in &mut self.slots {
            if *slot == Some(key) {
                *slot = None;
                removed = true;
            }
        }
        removed
    }

    fn retain(&mut self, mut keep: impl FnMut(PhysicalKey) -> bool) {
        for slot in &mut self.slots {
            if let Some(key) = *slot
                && !keep(key)
            {
                *slot = None;
            }
        }
    }

    fn extend_from(&mut self, other: &Self) {
        for key in other.slots.iter().flatten().copied() {
            self.insert(key);
        }
    }

    fn clear(&mut self) {
        self.slots = [None; 8];
    }

    fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawKeyState {
    Down,
    MatchedUp,
    UnmatchedUp,
}

#[derive(Debug, Clone, Default)]
struct RawKeyStateTable {
    entries: [Option<(PhysicalKey, RawKeyState)>; 32],
    next_evict: usize,
}

impl RawKeyStateTable {
    fn record_state(&mut self, key: PhysicalKey, state: RawKeyState) {
        for slot in &mut self.entries {
            if let Some((k, existing)) = slot
                && *k == key
            {
                *existing = state;
                return;
            }
        }
        if let Some(slot) = self.entries.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some((key, state));
            return;
        }
        let idx = self.next_evict % self.entries.len();
        self.next_evict = self.next_evict.wrapping_add(1);
        self.entries[idx] = Some((key, state));
    }

    fn record_down(&mut self, key: PhysicalKey) {
        self.record_state(key, RawKeyState::Down);
    }

    fn record_up(&mut self, key: PhysicalKey, matched_ll: bool) {
        let state = if matched_ll {
            RawKeyState::MatchedUp
        } else {
            RawKeyState::UnmatchedUp
        };
        self.record_state(key, state);
    }

    fn mark_up_matched(&mut self, key: PhysicalKey) {
        for slot in &mut self.entries {
            if let Some((k, state)) = slot
                && *k == key
                && *state == RawKeyState::UnmatchedUp
            {
                *state = RawKeyState::MatchedUp;
            }
        }
    }

    fn take_unmatched_up(&mut self, key: PhysicalKey) -> bool {
        let mut took = false;
        for slot in &mut self.entries {
            if *slot == Some((key, RawKeyState::UnmatchedUp)) {
                *slot = None;
                took = true;
            }
        }
        took
    }

    fn clear_up_for(&mut self, key: PhysicalKey) {
        for slot in &mut self.entries {
            if let Some((k, state)) = slot
                && *k == key
                && matches!(state, RawKeyState::MatchedUp | RawKeyState::UnmatchedUp)
            {
                *slot = None;
            }
        }
    }

    fn is_up(&self, key: PhysicalKey) -> bool {
        self.entries.iter().flatten().any(|(k, state)| {
            *k == key && matches!(state, RawKeyState::MatchedUp | RawKeyState::UnmatchedUp)
        })
    }

    fn clear(&mut self) {
        self.entries = [None; 32];
        self.next_evict = 0;
    }
}

#[derive(Debug, Clone, Default)]
pub struct WindowsKeyDecoder {
    modifiers: ModifierState,
    pressed_non_modifiers: [Option<PhysicalKey>; 16],
    pending_lctrl_down_ms: Option<u32>,
    altgr_paired_lctrl_active: bool,
    altgr_lctrl_up_grace_ms: Option<u32>,
}

impl WindowsKeyDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn modifiers(&self) -> ModifierState {
        self.modifiers
    }

    pub fn has_tracked_keys(&self) -> bool {
        !self.modifiers.is_empty() || self.pressed_non_modifiers.iter().any(Option::is_some)
    }

    pub fn decode(
        &mut self,
        event: RawLlKeyEvent,
        monotonic_ms: u64,
        epoch_ms: u64,
        layout_has_altgr: bool,
    ) -> Option<KeyInput> {
        match self.decode_inputs(event, monotonic_ms, epoch_ms, layout_has_altgr) {
            DecodedKeyInputs::None => None,
            DecodedKeyInputs::One(input) | DecodedKeyInputs::Two(_, input) => Some(input),
        }
    }

    pub fn decode_inputs(
        &mut self,
        event: RawLlKeyEvent,
        monotonic_ms: u64,
        epoch_ms: u64,
        layout_has_altgr: bool,
    ) -> DecodedKeyInputs {
        let extended = (event.flags & LLKHF_EXTENDED) != 0;
        if is_altgr_synthetic_lctrl_scan(event.vk_code, event.scan_code, extended) {
            return DecodedKeyInputs::None;
        }

        let key = vk_to_physical(event.vk_code, event.scan_code, extended);
        if key.is_modifier() {
            return self.decode_modifier(key, event, monotonic_ms, epoch_ms, layout_has_altgr);
        }

        self.pending_lctrl_down_ms = None;
        self.altgr_lctrl_up_grace_ms = None;

        match event.transition {
            RawKeyTransition::Down => {
                let is_repeat = self.contains_non_modifier(key);
                if !is_repeat {
                    self.insert_non_modifier(key);
                }
                DecodedKeyInputs::One(KeyInput {
                    kind: KeyEventKind::KeyDown,
                    key,
                    modifiers: self.modifiers,
                    is_repeat,
                    monotonic_ms,
                    epoch_ms,
                })
            }
            RawKeyTransition::Up => {
                self.remove_non_modifier(key);
                DecodedKeyInputs::One(KeyInput {
                    kind: KeyEventKind::KeyUp,
                    key,
                    modifiers: self.modifiers,
                    is_repeat: false,
                    monotonic_ms,
                    epoch_ms,
                })
            }
        }
    }

    fn decode_modifier(
        &mut self,
        key: PhysicalKey,
        event: RawLlKeyEvent,
        monotonic_ms: u64,
        epoch_ms: u64,
        layout_has_altgr: bool,
    ) -> DecodedKeyInputs {
        let bit = ModifierState::from_physical_key(key);

        match event.transition {
            RawKeyTransition::Down => {
                let mut rollback_lctrl: Option<KeyInput> = None;

                if key == PhysicalKey::RightOption {
                    self.altgr_lctrl_up_grace_ms = None;
                    if layout_has_altgr
                        && let Some(lctrl_ms) = self.pending_lctrl_down_ms.take()
                        && event.time_ms.wrapping_sub(lctrl_ms) <= ALTGR_PAIR_WINDOW_MS
                    {
                        self.modifiers = self.modifiers.without(ModifierState::LEFT_CONTROL);
                        self.altgr_paired_lctrl_active = true;
                        rollback_lctrl = Some(KeyInput {
                            kind: KeyEventKind::ModifierChanged { pressed: false },
                            key: PhysicalKey::LeftControl,
                            modifiers: self.modifiers,
                            is_repeat: false,
                            monotonic_ms,
                            epoch_ms,
                        });
                    }
                } else if key == PhysicalKey::LeftControl {
                    self.altgr_lctrl_up_grace_ms = None;
                    if self.altgr_paired_lctrl_active {
                        return DecodedKeyInputs::None;
                    }
                    if !self.modifiers.contains(ModifierState::LEFT_CONTROL) {
                        self.pending_lctrl_down_ms = Some(event.time_ms);
                    }
                } else {
                    self.pending_lctrl_down_ms = None;
                    self.altgr_lctrl_up_grace_ms = None;
                }

                if self.modifiers.contains(bit) {
                    return match rollback_lctrl {
                        Some(rb) => DecodedKeyInputs::One(rb),
                        None => DecodedKeyInputs::None,
                    };
                }

                self.modifiers = self.modifiers.union(bit);
                let primary = KeyInput {
                    kind: KeyEventKind::ModifierChanged { pressed: true },
                    key,
                    modifiers: self.modifiers,
                    is_repeat: false,
                    monotonic_ms,
                    epoch_ms,
                };
                match rollback_lctrl {
                    Some(rb) => DecodedKeyInputs::Two(rb, primary),
                    None => DecodedKeyInputs::One(primary),
                }
            }
            RawKeyTransition::Up => {
                self.pending_lctrl_down_ms = None;

                if key == PhysicalKey::LeftControl {
                    if self.altgr_paired_lctrl_active {
                        self.altgr_paired_lctrl_active = false;
                        self.altgr_lctrl_up_grace_ms = None;
                        return DecodedKeyInputs::None;
                    }
                    if let Some(ralt_up_ms) = self.altgr_lctrl_up_grace_ms.take()
                        && event.time_ms.wrapping_sub(ralt_up_ms) <= ALTGR_PAIR_WINDOW_MS
                    {
                        return DecodedKeyInputs::None;
                    }
                } else if key == PhysicalKey::RightOption {
                    if self.altgr_paired_lctrl_active {
                        self.altgr_paired_lctrl_active = false;
                        self.altgr_lctrl_up_grace_ms = Some(event.time_ms);
                    }
                } else {
                    self.altgr_lctrl_up_grace_ms = None;
                }

                self.modifiers = self.modifiers.without(bit);
                DecodedKeyInputs::One(KeyInput {
                    kind: KeyEventKind::ModifierChanged { pressed: false },
                    key,
                    modifiers: self.modifiers,
                    is_repeat: false,
                    monotonic_ms,
                    epoch_ms,
                })
            }
        }
    }

    pub fn reconcile(
        &mut self,
        mut is_key_down: impl FnMut(PhysicalKey) -> bool,
        _layout_has_altgr: bool,
    ) {
        self.pending_lctrl_down_ms = None;
        self.altgr_lctrl_up_grace_ms = None;

        for slot in &mut self.pressed_non_modifiers {
            if let Some(key) = *slot
                && !is_key_down(key)
            {
                *slot = None;
            }
        }

        let mut next = ModifierState::EMPTY;
        let mut ralt_checked = false;
        let mut ralt_down = false;
        for mod_key in ALL_WINDOWS_MODIFIER_KEYS {
            let bit = ModifierState::from_physical_key(mod_key);
            if !self.modifiers.contains(bit) {
                continue;
            }
            let down = is_key_down(mod_key);
            if mod_key == PhysicalKey::RightOption {
                ralt_checked = true;
                ralt_down = down;
            }
            if down {
                next = next.union(bit);
            }
        }
        if self.altgr_paired_lctrl_active {
            let still_down = if ralt_checked {
                ralt_down
            } else {
                is_key_down(PhysicalKey::RightOption)
            };
            if !still_down {
                self.altgr_paired_lctrl_active = false;
            }
        }
        self.modifiers = next;
    }

    pub fn is_altgr_paired_lctrl_active(&self) -> bool {
        self.altgr_paired_lctrl_active
    }

    pub fn mark_altgr_paired_lctrl_active(&mut self) {
        self.altgr_paired_lctrl_active = true;
        self.pending_lctrl_down_ms = None;
        self.altgr_lctrl_up_grace_ms = None;
    }

    pub fn clear_pending_lctrl(&mut self) {
        self.pending_lctrl_down_ms = None;
    }

    pub fn clear_key(&mut self, key: PhysicalKey) {
        if key.is_modifier() {
            self.modifiers = self
                .modifiers
                .without(ModifierState::from_physical_key(key));
            if key == PhysicalKey::LeftControl {
                self.pending_lctrl_down_ms = None;
            }
            if key == PhysicalKey::RightOption {
                self.altgr_paired_lctrl_active = false;
                self.altgr_lctrl_up_grace_ms = None;
            }
        } else {
            self.remove_non_modifier(key);
        }
    }

    fn contains_non_modifier(&self, key: PhysicalKey) -> bool {
        self.pressed_non_modifiers.contains(&Some(key))
    }

    fn insert_non_modifier(&mut self, key: PhysicalKey) {
        if self.contains_non_modifier(key) {
            return;
        }
        if let Some(slot) = self
            .pressed_non_modifiers
            .iter_mut()
            .find(|slot| slot.is_none())
        {
            *slot = Some(key);
        }
    }

    fn remove_non_modifier(&mut self, key: PhysicalKey) {
        for slot in &mut self.pressed_non_modifiers {
            if *slot == Some(key) {
                *slot = None;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WitnessSample {
    key: PhysicalKey,
    transition: RawKeyTransition,
    at_mono_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawWitnessResult {
    pub decision: WitnessDecision,
    pub matched_ll: bool,
    pub confirmed_reenable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum RecoveryPhase {
    #[default]
    Normal,
    AwaitingProof {
        unmatched_after: u32,
        prior_unproven: u32,
    },
    BackedOff {
        consecutive_unproven: u32,
        next_retry_ms: u64,
    },
}

fn witness_backoff_ms(consecutive_unproven: u32) -> u64 {
    let shift = consecutive_unproven.saturating_sub(1).min(4);
    WITNESS_REINSTALL_COOLDOWN_MS
        .saturating_mul(1_u64 << shift)
        .min(WITNESS_REINSTALL_MAX_COOLDOWN_MS)
}

#[derive(Debug, Clone, Default)]
pub struct HookHealthTracker {
    recent_ll: VecDeque<WitnessSample>,
    recent_unmatched_raw: VecDeque<WitnessSample>,
    unmatched_raw_events: u32,
    suspected_dead: bool,
    recovery: RecoveryPhase,
}

impl HookHealthTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_suspected_dead(&self) -> bool {
        self.suspected_dead
    }

    pub fn unmatched_raw_events(&self) -> u32 {
        self.unmatched_raw_events
    }

    pub fn is_awaiting_recovery_proof(&self) -> bool {
        matches!(self.recovery, RecoveryPhase::AwaitingProof { .. })
    }

    fn prune_expired(&mut self, now_ms: u64) {
        while let Some(front) = self.recent_ll.front() {
            if now_ms.saturating_sub(front.at_mono_ms) > WITNESS_MATCH_WINDOW_MS {
                self.recent_ll.pop_front();
            } else {
                break;
            }
        }
        while let Some(front) = self.recent_unmatched_raw.front() {
            if now_ms.saturating_sub(front.at_mono_ms) > WITNESS_MATCH_WINDOW_MS {
                self.recent_unmatched_raw.pop_front();
            } else {
                break;
            }
        }
    }

    /// Records a `WH_KEYBOARD_LL` callback. Returns `true` if it matched an already-received
    /// hardware Raw Input packet and confirmed recovery after a witness reinstall.
    pub fn on_ll_hook_event(
        &mut self,
        key: PhysicalKey,
        transition: RawKeyTransition,
        is_injected: bool,
        now_ms: u64,
    ) -> bool {
        self.prune_expired(now_ms);
        self.unmatched_raw_events = 0;
        self.suspected_dead = false;
        if is_injected {
            return false;
        }

        if let Some(pos) = self
            .recent_unmatched_raw
            .iter()
            .position(|s| s.key == key && s.transition == transition)
        {
            self.recent_unmatched_raw.remove(pos);
            let confirmed = matches!(self.recovery, RecoveryPhase::AwaitingProof { .. });
            self.recovery = RecoveryPhase::Normal;
            return confirmed;
        }

        if self.recent_ll.len() >= WITNESS_EVENT_CAPACITY {
            self.recent_ll.pop_front();
        }
        self.recent_ll.push_back(WitnessSample {
            key,
            transition,
            at_mono_ms: now_ms,
        });
        false
    }

    /// Marks liveness from a synthetic/filtered LL callback (such as AltGr `0x21D`) without
    /// inserting a hardware sample into the match queue.
    pub fn note_ll_liveness(&mut self, now_ms: u64) {
        self.prune_expired(now_ms);
        self.unmatched_raw_events = 0;
        self.suspected_dead = false;
    }

    pub fn on_raw_keyboard_event(
        &mut self,
        key: PhysicalKey,
        transition: RawKeyTransition,
        now_ms: u64,
    ) -> RawWitnessResult {
        self.prune_expired(now_ms);

        if let Some(pos) = self
            .recent_ll
            .iter()
            .position(|s| s.key == key && s.transition == transition)
        {
            self.recent_ll.remove(pos);
            self.unmatched_raw_events = 0;
            self.suspected_dead = false;
            self.recent_unmatched_raw.clear();
            let confirmed_reenable = matches!(self.recovery, RecoveryPhase::AwaitingProof { .. });
            self.recovery = RecoveryPhase::Normal;
            return RawWitnessResult {
                decision: WitnessDecision::Healthy,
                matched_ll: true,
                confirmed_reenable,
            };
        }

        if self.recent_unmatched_raw.len() >= WITNESS_UNMATCHED_RAW_CAPACITY {
            self.recent_unmatched_raw.pop_front();
        }
        self.recent_unmatched_raw.push_back(WitnessSample {
            key,
            transition,
            at_mono_ms: now_ms,
        });
        self.unmatched_raw_events = self.unmatched_raw_events.saturating_add(1);

        let decision = match self.recovery {
            RecoveryPhase::AwaitingProof {
                unmatched_after,
                prior_unproven,
            } => {
                let next_unmatched = unmatched_after.saturating_add(1);
                if next_unmatched < RAW_WITNESS_AUTO_REINSTALL_THRESHOLD {
                    self.recovery = RecoveryPhase::AwaitingProof {
                        unmatched_after: next_unmatched,
                        prior_unproven,
                    };
                    WitnessDecision::Watch
                } else {
                    let consecutive = prior_unproven.saturating_add(1);
                    let backoff = witness_backoff_ms(consecutive);
                    self.recovery = RecoveryPhase::BackedOff {
                        consecutive_unproven: consecutive,
                        next_retry_ms: now_ms.saturating_add(backoff),
                    };
                    self.suspected_dead = true;
                    WitnessDecision::SuppressedByCooldown
                }
            }
            RecoveryPhase::BackedOff { next_retry_ms, .. } => {
                if self.unmatched_raw_events < RAW_WITNESS_AUTO_REINSTALL_THRESHOLD {
                    WitnessDecision::Watch
                } else {
                    self.suspected_dead = true;
                    if now_ms < next_retry_ms {
                        WitnessDecision::SuppressedByCooldown
                    } else {
                        WitnessDecision::ReinstallHook
                    }
                }
            }
            RecoveryPhase::Normal => {
                if self.unmatched_raw_events < RAW_WITNESS_AUTO_REINSTALL_THRESHOLD {
                    WitnessDecision::Watch
                } else {
                    self.suspected_dead = true;
                    WitnessDecision::ReinstallHook
                }
            }
        };

        RawWitnessResult {
            decision,
            matched_ll: false,
            confirmed_reenable: false,
        }
    }

    pub fn on_foreground_changed(&mut self) {
        if matches!(self.recovery, RecoveryPhase::AwaitingProof { .. }) {
            self.recovery = RecoveryPhase::Normal;
        }
    }

    pub fn request_immediate_reinstall(&mut self, now_ms: u64) -> WitnessDecision {
        self.suspected_dead = true;
        if let RecoveryPhase::BackedOff { next_retry_ms, .. } = self.recovery
            && now_ms < next_retry_ms
        {
            return WitnessDecision::SuppressedByCooldown;
        }
        WitnessDecision::ReinstallHook
    }

    pub fn record_reinstall(&mut self, os_proved_gone: bool, from_witness: bool) {
        let was_suspected_dead = self.suspected_dead;
        let prior_unproven = match self.recovery {
            RecoveryPhase::AwaitingProof { prior_unproven, .. } => prior_unproven,
            RecoveryPhase::BackedOff {
                consecutive_unproven,
                ..
            } => consecutive_unproven,
            RecoveryPhase::Normal => 0,
        };
        self.recent_ll.clear();
        self.recent_unmatched_raw.clear();
        self.unmatched_raw_events = 0;
        self.suspected_dead = false;

        if os_proved_gone {
            self.recovery = RecoveryPhase::Normal;
        } else if from_witness || was_suspected_dead {
            self.recovery = RecoveryPhase::AwaitingProof {
                unmatched_after: 0,
                prior_unproven,
            };
        }
    }

    pub fn record_reinstall_failed(&mut self, now_ms: u64, from_witness: bool) {
        self.suspected_dead = true;
        if from_witness {
            let consecutive = match self.recovery {
                RecoveryPhase::AwaitingProof { prior_unproven, .. } => {
                    prior_unproven.saturating_add(1)
                }
                RecoveryPhase::BackedOff {
                    consecutive_unproven,
                    ..
                } => consecutive_unproven.saturating_add(1),
                RecoveryPhase::Normal => 1,
            };
            self.recovery = RecoveryPhase::BackedOff {
                consecutive_unproven: consecutive,
                next_retry_ms: now_ms.saturating_add(witness_backoff_ms(consecutive)),
            };
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DeferredLeftControl {
    raw_event: RawLlKeyEvent,
    resolved_time: ResolvedWindowsEventTime,
    awaiting_layout_refresh: bool,
}

pub struct WindowsHotkeyProcessor {
    binding: CompiledBinding,
    state_machine: HotkeyStateMachine,
    decoder: WindowsKeyDecoder,
    health: HookHealthTracker,
    signals: Arc<TapSignals>,
    swallowed_keys: SwallowedKeys,
    rebind_swallowed_keys: SwallowedKeys,
    raw_key_states: RawKeyStateTable,
    pending_deferred_lctrl: Option<DeferredLeftControl>,
    ignored_injected_modifiers: ModifierState,
    ignored_injected_binding_events: u64,
    accept_injected: bool,
    swallow_enabled: bool,
    stopping: bool,
    local_generation: u64,
    first_event_time_source: Option<WindowsEventTimeSource>,
}

impl WindowsHotkeyProcessor {
    pub fn new(
        binding: CompiledBinding,
        config: HotkeyConfig,
        signals: Arc<TapSignals>,
        accept_injected: bool,
    ) -> Self {
        let swallow_enabled = !binding.is_modifier_only();
        Self {
            binding,
            state_machine: HotkeyStateMachine::from_compiled(binding, config),
            decoder: WindowsKeyDecoder::new(),
            health: HookHealthTracker::new(),
            signals,
            swallowed_keys: SwallowedKeys::default(),
            rebind_swallowed_keys: SwallowedKeys::default(),
            raw_key_states: RawKeyStateTable::default(),
            pending_deferred_lctrl: None,
            ignored_injected_modifiers: ModifierState::EMPTY,
            ignored_injected_binding_events: 0,
            accept_injected,
            swallow_enabled,
            stopping: false,
            local_generation: 0,
            first_event_time_source: None,
        }
    }

    pub fn swallow_enabled(&self) -> bool {
        self.swallow_enabled
    }

    pub fn is_active(&self) -> bool {
        self.state_machine.is_active()
    }

    pub fn modifiers(&self) -> ModifierState {
        self.decoder.modifiers()
    }

    pub fn first_event_time_source(&self) -> Option<WindowsEventTimeSource> {
        self.first_event_time_source
    }

    pub fn ignored_injected_binding_events(&self) -> u64 {
        self.ignored_injected_binding_events
    }

    pub fn has_pending_deferred_lctrl(&self) -> bool {
        self.pending_deferred_lctrl.is_some()
    }

    pub fn is_witness_reinstall_still_needed(&self) -> bool {
        self.health.is_suspected_dead()
    }

    pub fn begin_stop(&mut self) {
        self.stopping = true;
        self.pending_deferred_lctrl = None;
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping
    }

    pub fn try_refresh_binding(
        &mut self,
        shared: &SharedWindowsBinding,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
    ) -> Option<(HotkeyEvent, u64)> {
        let observed_gen = shared.generation.load(Ordering::Acquire);
        if observed_gen != self.local_generation
            && let Ok(guard) = shared.compiled.try_lock()
        {
            let compiled = *guard;
            let locked_gen = shared.generation.load(Ordering::Acquire);
            drop(guard);
            self.local_generation = locked_gen;
            return self.apply_binding_update(compiled, now_monotonic_ns, now_epoch_ms);
        }
        None
    }

    pub fn refresh_binding(
        &mut self,
        shared: &SharedWindowsBinding,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
    ) -> Option<(HotkeyEvent, u64)> {
        let guard = shared
            .compiled
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let locked_gen = shared.generation.load(Ordering::Acquire);
        if locked_gen == self.local_generation {
            return None;
        }
        let compiled = *guard;
        drop(guard);
        self.local_generation = locked_gen;
        self.apply_binding_update(compiled, now_monotonic_ns, now_epoch_ms)
    }

    pub fn apply_binding_update(
        &mut self,
        compiled: CompiledBinding,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
    ) -> Option<(HotkeyEvent, u64)> {
        let was_active = self.state_machine.is_active();
        self.rebind_swallowed_keys.extend_from(&self.swallowed_keys);
        self.binding = compiled;
        self.pending_deferred_lctrl = None;
        self.ignored_injected_modifiers = ModifierState::EMPTY;
        self.state_machine.apply_compiled(compiled);
        self.swallow_enabled = !self.state_machine.is_modifier_only();
        self.signals.set_shortcut_active(false);
        was_active.then_some((
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: now_epoch_ms,
            },
            now_monotonic_ns,
        ))
    }

    pub fn process_ll_event(
        &mut self,
        event: RawLlKeyEvent,
        now_tick_ms: u32,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
        layout_has_altgr: bool,
    ) -> LlProcessResult {
        self.process_ll_event_with_layout_lookup(
            event,
            now_tick_ms,
            now_monotonic_ns,
            now_epoch_ms,
            LayoutLookup::Known {
                has_altgr: layout_has_altgr,
            },
        )
    }

    pub fn process_ll_event_with_layout_lookup(
        &mut self,
        event: RawLlKeyEvent,
        now_tick_ms: u32,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
        layout_lookup: LayoutLookup,
    ) -> LlProcessResult {
        let extended = (event.flags & LLKHF_EXTENDED) != 0;
        let is_injected = (event.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED)) != 0;
        let is_synthetic_altgr =
            is_altgr_synthetic_lctrl_scan(event.vk_code, event.scan_code, extended);
        let phys_key = vk_to_physical(event.vk_code, event.scan_code, extended);
        let now_mono_ms = now_monotonic_ns / 1_000_000;

        let confirmed_reenable = if is_synthetic_altgr {
            self.health.note_ll_liveness(now_mono_ms);
            false
        } else {
            self.health
                .on_ll_hook_event(phys_key, event.transition, is_injected, now_mono_ms)
        };
        let reenable_confirmed_count = confirmed_reenable.then(|| self.signals.record_reenable());

        let filter_outcome = filter_ll_event(event.extra_info, event.flags, self.accept_injected);
        if filter_outcome != EventFilterOutcome::Accept {
            let ignored_injected_matched_binding = filter_outcome
                == EventFilterOutcome::IgnoreInjected
                && !is_synthetic_altgr
                && self.track_ignored_injected_event(phys_key, event.transition);
            return LlProcessResult {
                prior_event: None,
                decision: DispatchDecision {
                    event: None,
                    swallow: false,
                },
                monotonic_ns: now_monotonic_ns,
                time_source: WindowsEventTimeSource::CallbackTime,
                first_event_triggered: false,
                reenable_confirmed_count,
                needs_menu_mask: false,
                arm_altgr_defer_timer: false,
                cancel_altgr_defer_timer: false,
                ignored_injected_matched_binding,
                ignored: true,
            };
        }

        let resolved =
            resolve_windows_event_time(event.time_ms, now_tick_ms, now_monotonic_ns, now_epoch_ms);
        if self.first_event_time_source.is_none() {
            self.first_event_time_source = Some(resolved.source);
        }
        let first_event_triggered = !self.signals.has_received_event()
            && self.signals.record_event(HotkeyTimestampUnit::CallbackTime);

        if !is_synthetic_altgr {
            match event.transition {
                RawKeyTransition::Down => {
                    if self.raw_key_states.take_unmatched_up(phys_key) {
                        self.decoder.clear_key(phys_key);
                        self.swallowed_keys.remove(phys_key);
                        self.rebind_swallowed_keys.remove(phys_key);
                    } else {
                        self.raw_key_states.clear_up_for(phys_key);
                    }
                }
                RawKeyTransition::Up => {
                    self.raw_key_states.mark_up_matched(phys_key);
                }
            }
        }

        let (layout_has_altgr, layout_unknown) = match layout_lookup {
            LayoutLookup::Known { has_altgr } => (has_altgr, false),
            LayoutLookup::NeedsRefresh => (true, true),
        };

        if self.stopping {
            return self.process_ll_event_while_stopping(
                event,
                phys_key,
                resolved,
                layout_has_altgr,
                first_event_triggered,
                reenable_confirmed_count,
            );
        }

        let mut prior_event: Option<(HotkeyEvent, u64)> = None;
        let mut cancel_altgr_defer_timer = false;

        if let Some(pending) = self.pending_deferred_lctrl.take() {
            cancel_altgr_defer_timer = true;
            let within_window = if event.time_ms != 0 && pending.raw_event.time_ms != 0 {
                event.time_ms.wrapping_sub(pending.raw_event.time_ms) <= ALTGR_PAIR_WINDOW_MS
            } else {
                resolved
                    .monotonic_ms()
                    .saturating_sub(pending.resolved_time.monotonic_ms())
                    <= u64::from(ALTGR_PAIR_WINDOW_MS)
            };
            let is_paired_altgr = phys_key == PhysicalKey::RightOption
                && event.transition == RawKeyTransition::Down
                && layout_has_altgr
                && within_window;

            if is_paired_altgr {
                self.decoder.mark_altgr_paired_lctrl_active();
            } else {
                prior_event = self.dispatch_deferred_lctrl(pending);
                self.decoder.clear_pending_lctrl();
            }
        }

        let is_ambiguous_lctrl_down = !is_synthetic_altgr
            && phys_key == PhysicalKey::LeftControl
            && event.transition == RawKeyTransition::Down;

        if is_ambiguous_lctrl_down
            && binding_involves_left_control(&self.binding)
            && layout_has_altgr
            && !self
                .decoder
                .modifiers()
                .contains(ModifierState::LEFT_CONTROL)
            && !self.decoder.is_altgr_paired_lctrl_active()
        {
            self.pending_deferred_lctrl = Some(DeferredLeftControl {
                raw_event: event,
                resolved_time: resolved,
                awaiting_layout_refresh: layout_unknown,
            });
            return LlProcessResult {
                prior_event,
                decision: DispatchDecision {
                    event: None,
                    swallow: false,
                },
                monotonic_ns: resolved.monotonic_ns,
                time_source: resolved.source,
                first_event_triggered,
                reenable_confirmed_count,
                needs_menu_mask: false,
                arm_altgr_defer_timer: true,
                cancel_altgr_defer_timer: false,
                ignored_injected_matched_binding: false,
                ignored: false,
            };
        }

        let decoded = self.decoder.decode_inputs(
            event,
            resolved.monotonic_ms(),
            resolved.epoch_ms,
            layout_has_altgr,
        );

        let (decision, rollback_event) = match decoded {
            DecodedKeyInputs::None => (
                DispatchDecision {
                    event: None,
                    swallow: false,
                },
                None,
            ),
            DecodedKeyInputs::One(input) => (self.dispatch_decoded_input(input), None),
            DecodedKeyInputs::Two(first, second) => {
                let d1 = self.dispatch_decoded_input(first);
                let d2 = self.dispatch_decoded_input(second);
                (d2, d1.event)
            }
        };

        if let Some(rb) = rollback_event
            && prior_event.is_none()
        {
            prior_event = Some((rb, resolved.monotonic_ns));
        }

        let needs_menu_mask = self.should_send_menu_mask(decision);
        self.signals
            .set_shortcut_active(self.state_machine.is_active());

        LlProcessResult {
            prior_event,
            decision,
            monotonic_ns: resolved.monotonic_ns,
            time_source: resolved.source,
            first_event_triggered,
            reenable_confirmed_count,
            needs_menu_mask,
            arm_altgr_defer_timer: false,
            cancel_altgr_defer_timer,
            ignored_injected_matched_binding: false,
            ignored: false,
        }
    }

    fn track_ignored_injected_event(
        &mut self,
        phys_key: PhysicalKey,
        transition: RawKeyTransition,
    ) -> bool {
        let mod_bit = ModifierState::from_physical_key(phys_key);
        let was_mod_set = !mod_bit.is_empty() && self.ignored_injected_modifiers.contains(mod_bit);
        if !mod_bit.is_empty() {
            match transition {
                RawKeyTransition::Down => {
                    self.ignored_injected_modifiers =
                        self.ignored_injected_modifiers.union(mod_bit);
                }
                RawKeyTransition::Up => {
                    self.ignored_injected_modifiers =
                        self.ignored_injected_modifiers.without(mod_bit);
                }
            }
        }
        if transition != RawKeyTransition::Down {
            return false;
        }
        let matched = match self.binding {
            CompiledBinding::ModifierOnly(target) => {
                !was_mod_set && phys_key.matches_modifier(target)
            }
            CompiledBinding::Combo {
                modifiers,
                modifier_len,
                key,
                requires_fn,
            } => {
                if phys_key != key {
                    false
                } else {
                    let combined = self
                        .decoder
                        .modifiers()
                        .union(self.ignored_injected_modifiers);
                    let effective = if requires_fn {
                        combined
                    } else {
                        combined.without(ModifierState::FN)
                    };
                    let mut allowed = ModifierState::EMPTY;
                    let mut all_present = true;
                    for &req in &modifiers[..usize::from(modifier_len)] {
                        let mask = ModifierState::mask_for(req);
                        if !effective.intersects(mask) {
                            all_present = false;
                            break;
                        }
                        allowed = allowed.union(mask);
                    }
                    all_present && effective.without(allowed).is_empty()
                }
            }
        };
        if matched {
            self.ignored_injected_binding_events =
                self.ignored_injected_binding_events.saturating_add(1);
        }
        matched
    }

    fn dispatch_deferred_lctrl(
        &mut self,
        pending: DeferredLeftControl,
    ) -> Option<(HotkeyEvent, u64)> {
        let decoded = self.decoder.decode_inputs(
            pending.raw_event,
            pending.resolved_time.monotonic_ms(),
            pending.resolved_time.epoch_ms,
            false,
        );
        let emitted = match decoded {
            DecodedKeyInputs::None => None,
            DecodedKeyInputs::One(input) => self.dispatch_decoded_input(input).event,
            DecodedKeyInputs::Two(first, second) => {
                let e1 = self.dispatch_decoded_input(first).event;
                let e2 = self.dispatch_decoded_input(second).event;
                e2.or(e1)
            }
        };
        self.signals
            .set_shortcut_active(self.state_machine.is_active());
        emitted.map(|ev| (ev, pending.resolved_time.monotonic_ns))
    }

    pub fn flush_deferred_lctrl(&mut self) -> Option<(HotkeyEvent, u64)> {
        let pending = self.pending_deferred_lctrl.take()?;
        if self.stopping {
            return None;
        }
        self.dispatch_deferred_lctrl(pending)
    }

    pub fn on_layout_refreshed(&mut self, has_altgr: bool) -> Option<(HotkeyEvent, u64)> {
        if has_altgr {
            if let Some(pending) = &mut self.pending_deferred_lctrl {
                pending.awaiting_layout_refresh = false;
            }
            return None;
        }
        if self
            .pending_deferred_lctrl
            .is_some_and(|pending| pending.awaiting_layout_refresh)
        {
            return self.flush_deferred_lctrl();
        }
        None
    }

    fn should_send_menu_mask(&self, decision: DispatchDecision) -> bool {
        if !binding_uses_alt_or_win(&self.binding) {
            return false;
        }
        let activated = matches!(
            decision.event.map(|ev| ev.kind),
            Some(HotkeyEventKind::Down | HotkeyEventKind::DoubleTap)
        );
        if self.binding.is_modifier_only() {
            activated
        } else {
            activated && decision.swallow
        }
    }

    fn process_ll_event_while_stopping(
        &mut self,
        event: RawLlKeyEvent,
        phys_key: PhysicalKey,
        resolved: ResolvedWindowsEventTime,
        layout_has_altgr: bool,
        first_event_triggered: bool,
        reenable_confirmed_count: Option<u64>,
    ) -> LlProcessResult {
        self.pending_deferred_lctrl = None;
        match event.transition {
            RawKeyTransition::Down => {
                let swallow = !phys_key.is_modifier() && self.swallowed_keys.contains(phys_key);
                LlProcessResult {
                    prior_event: None,
                    decision: DispatchDecision {
                        event: None,
                        swallow,
                    },
                    monotonic_ns: resolved.monotonic_ns,
                    time_source: resolved.source,
                    first_event_triggered,
                    reenable_confirmed_count,
                    needs_menu_mask: false,
                    arm_altgr_defer_timer: false,
                    cancel_altgr_defer_timer: true,
                    ignored_injected_matched_binding: false,
                    ignored: !swallow,
                }
            }
            RawKeyTransition::Up => {
                let was_swallowed = !phys_key.is_modifier() && self.swallowed_keys.remove(phys_key);
                self.rebind_swallowed_keys.remove(phys_key);
                let decoded = self.decoder.decode_inputs(
                    event,
                    resolved.monotonic_ms(),
                    resolved.epoch_ms,
                    layout_has_altgr,
                );
                let mut released = None;
                if self.state_machine.is_active() {
                    let handle_up = |sm: &mut HotkeyStateMachine, input: KeyInput| {
                        let d = sm.handle(input);
                        d.event.filter(|ev| {
                            matches!(ev.kind, HotkeyEventKind::Up | HotkeyEventKind::Cancel)
                        })
                    };
                    released = match decoded {
                        DecodedKeyInputs::None => None,
                        DecodedKeyInputs::One(input) => handle_up(&mut self.state_machine, input),
                        DecodedKeyInputs::Two(first, second) => {
                            let e1 = handle_up(&mut self.state_machine, first);
                            let e2 = handle_up(&mut self.state_machine, second);
                            e1.or(e2)
                        }
                    };
                }
                self.signals
                    .set_shortcut_active(self.state_machine.is_active());
                LlProcessResult {
                    prior_event: None,
                    decision: DispatchDecision {
                        event: released,
                        swallow: was_swallowed,
                    },
                    monotonic_ns: resolved.monotonic_ns,
                    time_source: resolved.source,
                    first_event_triggered,
                    reenable_confirmed_count,
                    needs_menu_mask: false,
                    arm_altgr_defer_timer: false,
                    cancel_altgr_defer_timer: true,
                    ignored_injected_matched_binding: false,
                    ignored: false,
                }
            }
        }
    }

    fn dispatch_decoded_input(&mut self, input: KeyInput) -> DispatchDecision {
        match input.kind {
            KeyEventKind::KeyDown => {
                if input.is_repeat && self.rebind_swallowed_keys.contains(input.key) {
                    return DispatchDecision {
                        event: None,
                        swallow: true,
                    };
                }
                if !input.is_repeat {
                    self.rebind_swallowed_keys.remove(input.key);
                }
                let mut decision = self.state_machine.handle(input);
                decision.swallow = decision.swallow && self.swallow_enabled;
                if !input.is_repeat {
                    if decision.swallow {
                        self.swallowed_keys.insert(input.key);
                    } else {
                        self.swallowed_keys.remove(input.key);
                    }
                }
                decision
            }
            KeyEventKind::KeyUp => {
                self.swallowed_keys.remove(input.key);
                let was_rebind_swallowed = self.rebind_swallowed_keys.remove(input.key);
                let mut decision = self.state_machine.handle(input);
                decision.swallow =
                    (decision.swallow && self.swallow_enabled) || was_rebind_swallowed;
                decision
            }
            KeyEventKind::ModifierChanged { .. } => {
                let mut decision = self.state_machine.handle(input);
                decision.swallow = decision.swallow && self.swallow_enabled;
                decision
            }
        }
    }

    pub fn process_raw_keyboard_packet(
        &mut self,
        packet: RawKeyboardPacket,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
        is_key_down: impl FnMut(PhysicalKey) -> bool,
    ) -> RawKeyboardProcessResult {
        let Some(decoded) = decode_raw_keyboard_packet(packet) else {
            return RawKeyboardProcessResult::ignored();
        };
        let now_mono_ms = now_monotonic_ns / 1_000_000;
        let witness_res =
            self.health
                .on_raw_keyboard_event(decoded.key, decoded.transition, now_mono_ms);
        match decoded.transition {
            RawKeyTransition::Down => self.raw_key_states.record_down(decoded.key),
            RawKeyTransition::Up => self
                .raw_key_states
                .record_up(decoded.key, witness_res.matched_ll),
        }

        let reenable_confirmed_count = witness_res
            .confirmed_reenable
            .then(|| self.signals.record_reenable());

        let mut release_event = None;
        let mut should_reinstall_hook = witness_res.decision == WitnessDecision::ReinstallHook;

        if self.state_machine.is_active()
            && decoded.transition == RawKeyTransition::Up
            && binding_contains_key(&self.binding, decoded.key)
            && !witness_res.matched_ll
        {
            release_event =
                self.reconcile(now_monotonic_ns, now_epoch_ms, is_key_down, false, false);
            let immediate = self.health.request_immediate_reinstall(now_mono_ms);
            should_reinstall_hook = immediate == WitnessDecision::ReinstallHook;
        }

        RawKeyboardProcessResult {
            witness: witness_res.decision,
            release_event,
            should_reinstall_hook,
            reenable_confirmed_count,
            ignored: false,
        }
    }

    pub fn reconcile(
        &mut self,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
        mut is_key_down: impl FnMut(PhysicalKey) -> bool,
        layout_has_altgr: bool,
        force_release_hold: bool,
    ) -> Option<(HotkeyEvent, u64)> {
        let release = if force_release_hold {
            self.pending_deferred_lctrl = None;
            self.ignored_injected_modifiers = ModifierState::EMPTY;
            self.raw_key_states.clear();
            self.swallowed_keys.clear();
            self.rebind_swallowed_keys.clear();
            self.decoder.reconcile(|_| false, layout_has_altgr);
            self.state_machine
                .reconcile_keyboard_state(now_epoch_ms, |_| false)
        } else {
            let raw_states = &self.raw_key_states;
            let swallowed = &self.swallowed_keys;
            let mut effective_is_down = |key: PhysicalKey| -> bool {
                if swallowed.contains(key) {
                    !raw_states.is_up(key)
                } else if raw_states.is_up(key) {
                    false
                } else {
                    is_key_down(key)
                }
            };
            if self.pending_deferred_lctrl.is_some() && !effective_is_down(PhysicalKey::LeftControl)
            {
                self.pending_deferred_lctrl = None;
            }
            self.decoder
                .reconcile(&mut effective_is_down, layout_has_altgr);
            let rel = self
                .state_machine
                .reconcile_keyboard_state(now_epoch_ms, &mut effective_is_down);
            let raw_states = &self.raw_key_states;
            self.swallowed_keys.retain(|key| !raw_states.is_up(key));
            self.rebind_swallowed_keys
                .retain(|key| !raw_states.is_up(key));
            rel
        };
        self.signals
            .set_shortcut_active(self.state_machine.is_active());
        release.map(|ev| (ev, now_monotonic_ns))
    }

    pub fn handle_system_notice(
        &mut self,
        notice: SystemNotice,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
        is_key_down: impl FnMut(PhysicalKey) -> bool,
        layout_has_altgr: bool,
    ) -> NoticeOutcome {
        if notice == SystemNotice::ForegroundChanged {
            self.health.on_foreground_changed();
        }
        let plan = plan_system_notice(notice);
        let should_reconcile = plan.reconcile_keys
            && (!plan.reconcile_only_if_active
                || self.state_machine.is_active()
                || self.decoder.has_tracked_keys()
                || !self.swallowed_keys.is_empty()
                || self.pending_deferred_lctrl.is_some());

        let release_event = if should_reconcile {
            self.reconcile(
                now_monotonic_ns,
                now_epoch_ms,
                is_key_down,
                layout_has_altgr,
                plan.force_release_hold,
            )
        } else {
            None
        };

        let should_refresh_hook = plan.refresh_hook
            || (notice == SystemNotice::DesktopSwitch && self.health.is_suspected_dead());

        NoticeOutcome {
            release_event,
            should_refresh_hook,
            should_refresh_layout: plan.refresh_layout,
        }
    }

    pub fn complete_hook_refresh(
        &mut self,
        hook_was_present: bool,
        unhook_succeeded: bool,
        from_witness: bool,
        _now_monotonic_ms: u64,
    ) -> EnsureActiveOutcome {
        let os_proved_gone = !hook_was_present || !unhook_succeeded;
        self.health.record_reinstall(os_proved_gone, from_witness);
        if os_proved_gone {
            let count = self.signals.record_reenable();
            EnsureActiveOutcome::Reenabled { count }
        } else {
            EnsureActiveOutcome::AlreadyEnabled
        }
    }

    pub fn record_hook_refresh_failed(&mut self, from_witness: bool, now_monotonic_ms: u64) {
        self.health
            .record_reinstall_failed(now_monotonic_ms, from_witness);
    }
}

/// Coordinates hold-release delivery across the message loop and `stop()` so a press queued right
/// before `stop()` is never delivered and an already-delivered hold receives exactly one `Up`.
#[derive(Debug, Default)]
pub struct CallbackDeliveryGate {
    hold_active: AtomicBool,
}

impl CallbackDeliveryGate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn should_deliver(&self, kind: HotkeyEventKind, stopping: bool) -> bool {
        if stopping {
            match kind {
                HotkeyEventKind::Down | HotkeyEventKind::DoubleTap => false,
                HotkeyEventKind::Up | HotkeyEventKind::Cancel => {
                    self.hold_active.swap(false, Ordering::AcqRel)
                }
            }
        } else {
            match kind {
                HotkeyEventKind::Down | HotkeyEventKind::DoubleTap => {
                    self.hold_active.store(true, Ordering::Release);
                }
                HotkeyEventKind::Up | HotkeyEventKind::Cancel => {
                    self.hold_active.store(false, Ordering::Release);
                }
            }
            true
        }
    }

    pub fn take_stop_release(
        &self,
        signals: &TapSignals,
        now_monotonic_ns: u64,
        now_epoch_ms: u64,
    ) -> Option<(HotkeyEvent, u64)> {
        signals.set_shortcut_active(false);
        if self.hold_active.swap(false, Ordering::AcqRel) {
            Some((
                HotkeyEvent {
                    kind: HotkeyEventKind::Up,
                    at_ms: now_epoch_ms,
                },
                now_monotonic_ns,
            ))
        } else {
            None
        }
    }
}

pub fn emit_release_if_active_at(
    signals: &TapSignals,
    now_monotonic_ns: u64,
    now_epoch_ms: u64,
) -> Option<(HotkeyEvent, u64)> {
    if signals.is_shortcut_active() {
        signals.set_shortcut_active(false);
        Some((
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: now_epoch_ms,
            },
            now_monotonic_ns,
        ))
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowsHotkeyHealth {
    pub keyboard_hook_live: bool,
    pub raw_input_registered: bool,
    pub witness_is_raw_input_target: bool,
    pub wts_session_registered: bool,
    pub power_notify_registered: bool,
    pub desktop_win_event_registered: bool,
    pub foreground_win_event_registered: bool,
    pub ignored_injected_binding_events: u64,
    pub last_hook_install_error: Option<u32>,
    pub first_event_time_source: Option<WindowsEventTimeSource>,
}

const TIME_SOURCE_NONE: u8 = 0;
const TIME_SOURCE_TICK_COUNT: u8 = 1;
const TIME_SOURCE_CALLBACK_TIME: u8 = 2;
const HOOK_ERROR_PRESENT_BIT: u64 = 1_u64 << 32;

#[derive(Debug, Default)]
pub struct WindowsHealthSignals {
    keyboard_hook_live: AtomicBool,
    raw_input_registered: AtomicBool,
    witness_is_raw_input_target: AtomicBool,
    wts_session_registered: AtomicBool,
    power_notify_registered: AtomicBool,
    desktop_win_event_registered: AtomicBool,
    foreground_win_event_registered: AtomicBool,
    ignored_injected_binding_events: AtomicU64,
    last_hook_install_error: AtomicU64,
    first_event_time_source: AtomicU8,
}

impl WindowsHealthSignals {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn keyboard_hook_live(&self) -> bool {
        self.keyboard_hook_live.load(Ordering::Acquire)
    }

    pub fn set_keyboard_hook_live(&self, live: bool) {
        self.keyboard_hook_live.store(live, Ordering::Release);
    }

    pub fn set_raw_input_registered(&self, live: bool) {
        self.raw_input_registered.store(live, Ordering::Release);
    }

    pub fn set_witness_is_raw_input_target(&self, is_target: bool) {
        self.witness_is_raw_input_target
            .store(is_target, Ordering::Release);
    }

    pub fn set_wts_session_registered(&self, live: bool) {
        self.wts_session_registered.store(live, Ordering::Release);
    }

    pub fn set_power_notify_registered(&self, live: bool) {
        self.power_notify_registered.store(live, Ordering::Release);
    }

    pub fn set_desktop_win_event_registered(&self, live: bool) {
        self.desktop_win_event_registered
            .store(live, Ordering::Release);
    }

    pub fn set_foreground_win_event_registered(&self, live: bool) {
        self.foreground_win_event_registered
            .store(live, Ordering::Release);
    }

    pub fn record_ignored_injected_binding_event(&self) -> u64 {
        self.ignored_injected_binding_events
            .fetch_add(1, Ordering::AcqRel)
            + 1
    }

    pub fn record_hook_install_error(&self, code: u32) {
        self.last_hook_install_error
            .store(HOOK_ERROR_PRESENT_BIT | u64::from(code), Ordering::Release);
    }

    pub fn record_first_event_time_source(&self, source: WindowsEventTimeSource) {
        let encoded = match source {
            WindowsEventTimeSource::TickCount => TIME_SOURCE_TICK_COUNT,
            WindowsEventTimeSource::CallbackTime => TIME_SOURCE_CALLBACK_TIME,
        };
        let _ = self.first_event_time_source.compare_exchange(
            TIME_SOURCE_NONE,
            encoded,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }

    pub fn clear_live_registrations(&self) {
        self.set_keyboard_hook_live(false);
        self.set_raw_input_registered(false);
        self.set_witness_is_raw_input_target(false);
        self.set_wts_session_registered(false);
        self.set_power_notify_registered(false);
        self.set_desktop_win_event_registered(false);
        self.set_foreground_win_event_registered(false);
    }

    pub fn snapshot(&self) -> WindowsHotkeyHealth {
        let raw_err = self.last_hook_install_error.load(Ordering::Acquire);
        let last_hook_install_error = ((raw_err & HOOK_ERROR_PRESENT_BIT) != 0)
            .then_some((raw_err & u64::from(u32::MAX)) as u32);
        let first_event_time_source = match self.first_event_time_source.load(Ordering::Acquire) {
            TIME_SOURCE_TICK_COUNT => Some(WindowsEventTimeSource::TickCount),
            TIME_SOURCE_CALLBACK_TIME => Some(WindowsEventTimeSource::CallbackTime),
            _ => None,
        };
        WindowsHotkeyHealth {
            keyboard_hook_live: self.keyboard_hook_live.load(Ordering::Acquire),
            raw_input_registered: self.raw_input_registered.load(Ordering::Acquire),
            witness_is_raw_input_target: self.witness_is_raw_input_target.load(Ordering::Acquire),
            wts_session_registered: self.wts_session_registered.load(Ordering::Acquire),
            power_notify_registered: self.power_notify_registered.load(Ordering::Acquire),
            desktop_win_event_registered: self.desktop_win_event_registered.load(Ordering::Acquire),
            foreground_win_event_registered: self
                .foreground_win_event_registered
                .load(Ordering::Acquire),
            ignored_injected_binding_events: self
                .ignored_injected_binding_events
                .load(Ordering::Acquire),
            last_hook_install_error,
            first_event_time_source,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawInputRegistrationEntry {
    pub usage_page: u16,
    pub usage: u16,
    pub hwnd_target: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawInputOwnership {
    Unregistered,
    OwnedBySelf,
    OwnedByOther(usize),
}

pub fn inspect_keyboard_raw_input_ownership(
    devices: &[RawInputRegistrationEntry],
    self_hwnd: usize,
) -> RawInputOwnership {
    for dev in devices {
        if dev.usage_page == HID_USAGE_PAGE_GENERIC && dev.usage == HID_USAGE_GENERIC_KEYBOARD {
            if self_hwnd != 0 && dev.hwnd_target == self_hwnd {
                return RawInputOwnership::OwnedBySelf;
            }
            return RawInputOwnership::OwnedByOther(dev.hwnd_target);
        }
    }
    RawInputOwnership::Unregistered
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawInputClaimOutcome {
    Claimed,
    AlreadyOwnedBySelf,
    OwnedByOther,
    RegistrationFailed,
}

#[derive(Debug, Default)]
pub struct RawInputOwnerRegistry {
    owner_hwnd: Mutex<usize>,
}

impl RawInputOwnerRegistry {
    pub const fn new() -> Self {
        Self {
            owner_hwnd: Mutex::new(0),
        }
    }

    pub fn try_claim(
        &self,
        self_hwnd: usize,
        os_ownership: RawInputOwnership,
        register: impl FnOnce() -> bool,
    ) -> RawInputClaimOutcome {
        if self_hwnd == 0 {
            return RawInputClaimOutcome::RegistrationFailed;
        }
        let mut owner = self.owner_hwnd.lock().unwrap_or_else(|e| e.into_inner());
        if *owner != 0 && *owner != self_hwnd {
            return RawInputClaimOutcome::OwnedByOther;
        }
        match os_ownership {
            RawInputOwnership::OwnedByOther(_) => RawInputClaimOutcome::OwnedByOther,
            RawInputOwnership::OwnedBySelf => {
                *owner = self_hwnd;
                RawInputClaimOutcome::AlreadyOwnedBySelf
            }
            RawInputOwnership::Unregistered => {
                if register() {
                    *owner = self_hwnd;
                    RawInputClaimOutcome::Claimed
                } else {
                    RawInputClaimOutcome::RegistrationFailed
                }
            }
        }
    }

    pub fn release_if_owned(
        &self,
        self_hwnd: usize,
        os_ownership: RawInputOwnership,
        unregister: impl FnOnce(),
    ) -> bool {
        let mut owner = self.owner_hwnd.lock().unwrap_or_else(|e| e.into_inner());
        if self_hwnd != 0 && *owner == self_hwnd {
            *owner = 0;
        }
        if os_ownership == RawInputOwnership::OwnedBySelf {
            unregister();
            true
        } else {
            false
        }
    }
}

/// Runs `deliver` on every item, isolating panics per item so the rest of a batch is still
/// delivered.
pub fn deliver_event_batch<T>(items: impl IntoIterator<Item = T>, mut deliver: impl FnMut(T)) {
    for item in items {
        let _ = catch_unwind(AssertUnwindSafe(|| deliver(item)));
    }
}

/// Caches a one-time initialization only once it succeeds; errors are never cached so later calls
/// can retry.
#[derive(Debug, Default)]
pub struct RetryUntilOkOnce {
    succeeded: Mutex<bool>,
}

impl RetryUntilOkOnce {
    pub const fn new() -> Self {
        Self {
            succeeded: Mutex::new(false),
        }
    }

    pub fn get_or_try_init<E>(
        &self,
        f: impl FnOnce() -> std::result::Result<(), E>,
    ) -> std::result::Result<(), E> {
        let mut done = self.succeeded.lock().unwrap_or_else(|e| e.into_inner());
        if *done {
            return Ok(());
        }
        f()?;
        *done = true;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadStopOutcome {
    Joined,
    DetachedSelfThread,
    DetachedTimedOut,
}

/// Waits for `thread` to finish up to `deadline` while calling `wake_and_check_done`, detaching if
/// called on `thread` itself or if `deadline` elapses.
pub fn wait_and_join_thread(
    thread: JoinHandle<()>,
    deadline: Duration,
    mut wake_and_check_done: impl FnMut(Duration) -> bool,
) -> ThreadStopOutcome {
    if thread.thread().id() == thread::current().id() {
        let _ = wake_and_check_done(Duration::ZERO);
        drop(thread);
        return ThreadStopOutcome::DetachedSelfThread;
    }

    let start = Instant::now();
    loop {
        let remaining = deadline.saturating_sub(start.elapsed());
        let step = remaining.min(Duration::from_millis(10));
        if wake_and_check_done(step) {
            let _ = thread.join();
            return ThreadStopOutcome::Joined;
        }
        if start.elapsed() >= deadline {
            drop(thread);
            return ThreadStopOutcome::DetachedTimedOut;
        }
    }
}
