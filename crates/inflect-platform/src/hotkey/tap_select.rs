use inflect_core::{HotkeyTapKind, HotkeyTimestampUnit};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

#[derive(Debug, PartialEq, Eq)]
pub struct SelectedTap<T> {
    pub tap: T,
    pub kind: HotkeyTapKind,
    pub swallow_enabled: bool,
}

/// Chooses the CGEventTap option for a binding.
///
/// When Accessibility is trusted, creates an active tap first for every binding
/// kind and passes events through unchanged unless `wants_swallow` is true (key
/// combos). If active tap creation fails, falls back to listen-only. When
/// Accessibility is not trusted and listen access is granted, uses listen-only.
pub fn select_tap<T>(
    wants_swallow: bool,
    accessibility_trusted: bool,
    listen_event_access: bool,
    mut try_create: impl FnMut(HotkeyTapKind) -> Option<T>,
) -> Option<SelectedTap<T>> {
    if accessibility_trusted {
        if let Some(tap) = try_create(HotkeyTapKind::Active) {
            return Some(SelectedTap {
                tap,
                kind: HotkeyTapKind::Active,
                swallow_enabled: wants_swallow,
            });
        }
        return try_create(HotkeyTapKind::ListenOnly).map(|tap| SelectedTap {
            tap,
            kind: HotkeyTapKind::ListenOnly,
            swallow_enabled: false,
        });
    }
    if listen_event_access {
        return try_create(HotkeyTapKind::ListenOnly).map(|tap| SelectedTap {
            tap,
            kind: HotkeyTapKind::ListenOnly,
            swallow_enabled: false,
        });
    }
    None
}

const UNIT_UNSET: u8 = 0;
const UNIT_NANOSECONDS: u8 = 1;
const UNIT_MACH_TICKS: u8 = 2;
const UNIT_CALLBACK_TIME: u8 = 3;

fn encode_timestamp_unit(unit: HotkeyTimestampUnit) -> u8 {
    match unit {
        HotkeyTimestampUnit::Nanoseconds => UNIT_NANOSECONDS,
        HotkeyTimestampUnit::MachTicks => UNIT_MACH_TICKS,
        HotkeyTimestampUnit::CallbackTime => UNIT_CALLBACK_TIME,
    }
}

fn decode_timestamp_unit(code: u8) -> HotkeyTimestampUnit {
    match code {
        UNIT_NANOSECONDS => HotkeyTimestampUnit::Nanoseconds,
        UNIT_MACH_TICKS => HotkeyTimestampUnit::MachTicks,
        _ => HotkeyTimestampUnit::CallbackTime,
    }
}

/// Lock-free atomic state shared between the CGEventTap callback and the hook
/// runner on the tap's run loop. The callback only updates atomics and never
/// invokes arbitrary closures or allocates.
#[derive(Debug, Default)]
pub struct TapSignals {
    received_event: AtomicBool,
    pending_first_event: AtomicBool,
    first_timestamp_unit: AtomicU8,
    reenable_count: AtomicU64,
    reported_reenable: AtomicU64,
    pending_reconcile: AtomicBool,
    shortcut_active: AtomicBool,
}

impl TapSignals {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_received_event(&self) -> bool {
        self.received_event.load(Ordering::Relaxed)
    }

    pub fn received_event(&self) -> bool {
        self.received_event.load(Ordering::Acquire)
    }

    pub fn reenable_count(&self) -> u64 {
        self.reenable_count.load(Ordering::Acquire)
    }

    /// Marks that the tap observed an event and records the timestamp unit used
    /// on the first event. Returns `true` only on the first event so the caller
    /// knows to wake the hook source once.
    pub fn record_event(&self, unit: HotkeyTimestampUnit) -> bool {
        if !self.received_event.swap(true, Ordering::AcqRel) {
            self.first_timestamp_unit
                .store(encode_timestamp_unit(unit), Ordering::Release);
            self.pending_first_event.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }

    pub fn take_pending_first_event(&self) -> Option<HotkeyTimestampUnit> {
        if self.pending_first_event.swap(false, Ordering::AcqRel) {
            let code = self.first_timestamp_unit.load(Ordering::Acquire);
            if code == UNIT_UNSET {
                Some(HotkeyTimestampUnit::CallbackTime)
            } else {
                Some(decode_timestamp_unit(code))
            }
        } else {
            None
        }
    }

    pub fn set_shortcut_active(&self, active: bool) {
        self.shortcut_active.store(active, Ordering::Release);
    }

    pub fn is_shortcut_active(&self) -> bool {
        self.shortcut_active.load(Ordering::Acquire)
    }

    pub fn record_reenable(&self) -> u64 {
        self.reenable_count.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn take_pending_reenable(&self) -> Option<u64> {
        let current = self.reenable_count.load(Ordering::Acquire);
        let prev = self.reported_reenable.fetch_max(current, Ordering::AcqRel);
        (current > prev).then_some(current)
    }

    pub fn request_reconcile(&self) {
        self.pending_reconcile.store(true, Ordering::Release);
    }

    pub fn take_pending_reconcile(&self) -> bool {
        self.pending_reconcile.swap(false, Ordering::AcqRel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. Modifier-only shortcut chooses listen-only first when Accessibility is trusted, risking a silent tap.
    // 2. Modifier-only shortcut enables swallowing on an active tap instead of passing every event through.
    // 3. Key combo does not swallow when an active tap is created, or keeps swallow_enabled on listen-only fallback.
    // 4. Accessibility trusted active tap failure fails to fall back to listen-only.
    // 5. Untrusted Accessibility with listen access tries an active tap instead of going straight to listen-only.
    // 6. No permissions granted still attempts tap creation.
    // 7. TapSignals fires first-event hook more than once, loses the chosen timestamp unit, loses re-enable counts, drops reconcile requests, or loses active-hold state.

    #[test]
    fn modifier_only_with_accessibility_prefers_passthrough_active_tap() {
        let mut calls = Vec::new();
        let selected = select_tap(false, true, false, |kind| {
            calls.push(kind);
            Some(kind.as_str())
        });
        assert_eq!(
            selected,
            Some(SelectedTap {
                tap: "active",
                kind: HotkeyTapKind::Active,
                swallow_enabled: false,
            })
        );
        assert_eq!(calls, vec![HotkeyTapKind::Active]);
    }

    #[test]
    fn key_combo_with_accessibility_prefers_swallowing_active_tap() {
        let mut calls = Vec::new();
        let selected = select_tap(true, true, true, |kind| {
            calls.push(kind);
            Some(kind.as_str())
        });
        assert_eq!(
            selected,
            Some(SelectedTap {
                tap: "active",
                kind: HotkeyTapKind::Active,
                swallow_enabled: true,
            })
        );
        assert_eq!(calls, vec![HotkeyTapKind::Active]);
    }

    #[test]
    fn accessibility_trusted_falls_back_to_listen_only_when_active_creation_fails() {
        for wants_swallow in [false, true] {
            let mut calls = Vec::new();
            let selected = select_tap(wants_swallow, true, false, |kind| {
                calls.push(kind);
                match kind {
                    HotkeyTapKind::Active => None,
                    HotkeyTapKind::ListenOnly => Some("listen_only"),
                }
            });
            assert_eq!(
                selected,
                Some(SelectedTap {
                    tap: "listen_only",
                    kind: HotkeyTapKind::ListenOnly,
                    swallow_enabled: false,
                })
            );
            assert_eq!(
                calls,
                vec![HotkeyTapKind::Active, HotkeyTapKind::ListenOnly]
            );
        }
    }

    #[test]
    fn untrusted_accessibility_with_listen_access_uses_listen_only_directly() {
        for wants_swallow in [false, true] {
            let mut calls = Vec::new();
            let selected = select_tap(wants_swallow, false, true, |kind| {
                calls.push(kind);
                Some(kind.as_str())
            });
            assert_eq!(
                selected,
                Some(SelectedTap {
                    tap: "listen_only",
                    kind: HotkeyTapKind::ListenOnly,
                    swallow_enabled: false,
                })
            );
            assert_eq!(calls, vec![HotkeyTapKind::ListenOnly]);
        }
    }

    #[test]
    fn neither_permission_attempts_no_tap_creation() {
        let mut calls = Vec::new();
        let selected: Option<SelectedTap<&str>> = select_tap(false, false, false, |kind| {
            calls.push(kind);
            Some("unexpected")
        });
        assert_eq!(selected, None);
        assert!(calls.is_empty());
    }

    #[test]
    fn tap_signals_deduplicate_first_event_coalesce_reenables_and_track_reconcile() {
        let signals = TapSignals::new();
        assert!(!signals.has_received_event());
        assert_eq!(signals.take_pending_first_event(), None);
        assert!(!signals.is_shortcut_active());

        assert!(signals.record_event(HotkeyTimestampUnit::MachTicks));
        assert!(!signals.record_event(HotkeyTimestampUnit::Nanoseconds));
        assert!(signals.has_received_event());
        assert!(signals.received_event());
        assert_eq!(
            signals.take_pending_first_event(),
            Some(HotkeyTimestampUnit::MachTicks)
        );
        assert_eq!(signals.take_pending_first_event(), None);

        signals.set_shortcut_active(true);
        assert!(signals.is_shortcut_active());
        signals.set_shortcut_active(false);
        assert!(!signals.is_shortcut_active());

        assert_eq!(signals.take_pending_reenable(), None);
        assert_eq!(signals.record_reenable(), 1);
        assert_eq!(signals.record_reenable(), 2);
        assert_eq!(signals.reenable_count(), 2);
        assert_eq!(signals.take_pending_reenable(), Some(2));
        assert_eq!(signals.take_pending_reenable(), None);
        assert_eq!(signals.record_reenable(), 3);
        assert_eq!(signals.take_pending_reenable(), Some(3));

        assert!(!signals.take_pending_reconcile());
        signals.request_reconcile();
        assert!(signals.take_pending_reconcile());
        assert!(!signals.take_pending_reconcile());
    }
}
