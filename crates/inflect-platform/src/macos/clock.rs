use inflect_core::HotkeyTimestampUnit;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum plausible delivery delay between the OS stamping a keyboard `CGEvent`
/// and the event tap callback observing it.
pub const EVENT_TIMESTAMP_PLAUSIBILITY_NS: u64 = 5_000_000_000;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachTimebase {
    pub numer: u32,
    pub denom: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedEventTime {
    pub unit: HotkeyTimestampUnit,
    pub uptime_ns: u64,
    pub epoch_ms: u64,
}

pub fn mach_timebase() -> MachTimebase {
    static TIMEBASE: OnceLock<MachTimebase> = OnceLock::new();
    *TIMEBASE.get_or_init(|| {
        unsafe extern "C" {
            fn mach_timebase_info(info: *mut MachTimebase) -> libc::c_int;
        }
        let mut info = MachTimebase { numer: 1, denom: 1 };
        // SAFETY: `info` is a valid repr(C) `mach_timebase_info_data_t` out-parameter.
        let rc = unsafe { mach_timebase_info(&mut info) };
        if rc == 0 && info.numer > 0 && info.denom > 0 {
            info
        } else {
            MachTimebase { numer: 1, denom: 1 }
        }
    })
}

pub fn monotonic_now_ns() -> u64 {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock_id: libc::clockid_t) -> u64;
    }
    // SAFETY: `CLOCK_UPTIME_RAW` is a read-only monotonic clock matching `mach_absolute_time`.
    unsafe { clock_gettime_nsec_np(libc::CLOCK_UPTIME_RAW) }
}

pub fn monotonic_now_ms() -> u64 {
    monotonic_now_ns() / 1_000_000
}

pub fn epoch_now_ms() -> u64 {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn plausible_age_ns(candidate_ns: u64, now_uptime_ns: u64) -> Option<u64> {
    let age_ns = now_uptime_ns.checked_sub(candidate_ns)?;
    (age_ns <= EVENT_TIMESTAMP_PLAUSIBILITY_NS).then_some(age_ns)
}

fn ticks_to_ns(ticks: u64, timebase: MachTimebase) -> Option<u64> {
    if timebase.numer == 0 || timebase.denom == 0 {
        return None;
    }
    let scaled = (u128::from(ticks) * u128::from(timebase.numer)) / u128::from(timebase.denom);
    u64::try_from(scaled).ok()
}

/// Resolves a raw `CGEventGetTimestamp` value against the uptime and wall
/// clocks without assuming whether macOS delivered nanoseconds or mach ticks.
///
/// Interprets `raw_timestamp` both as nanoseconds and as mach ticks scaled by
/// `timebase`. On a 1/1 timebase the two are identical and a plausible age in
/// `[0, EVENT_TIMESTAMP_PLAUSIBILITY_NS]` selects `Nanoseconds`. On a non-1/1
/// timebase (such as 125/3 on Apple silicon), exactly one interpretation must
/// yield a plausible age; otherwise (zero, future, stale, or ambiguous during
/// the first few seconds after boot) falls back to `CallbackTime`.
pub fn resolve_event_time_at(
    raw_timestamp: u64,
    timebase: MachTimebase,
    now_uptime_ns: u64,
    now_epoch_ms: u64,
) -> ResolvedEventTime {
    let callback_time = ResolvedEventTime {
        unit: HotkeyTimestampUnit::CallbackTime,
        uptime_ns: now_uptime_ns,
        epoch_ms: now_epoch_ms,
    };

    if raw_timestamp == 0 || timebase.numer == 0 || timebase.denom == 0 {
        return callback_time;
    }

    let ns_age = plausible_age_ns(raw_timestamp, now_uptime_ns);

    if timebase.numer == timebase.denom {
        return match ns_age {
            Some(age_ns) => ResolvedEventTime {
                unit: HotkeyTimestampUnit::Nanoseconds,
                uptime_ns: raw_timestamp,
                epoch_ms: now_epoch_ms.saturating_sub(age_ns / 1_000_000),
            },
            None => callback_time,
        };
    }

    let ticks_ns = ticks_to_ns(raw_timestamp, timebase);
    let ticks_age = ticks_ns.and_then(|ns| plausible_age_ns(ns, now_uptime_ns));

    match (ns_age, ticks_age) {
        (Some(age_ns), None) => ResolvedEventTime {
            unit: HotkeyTimestampUnit::Nanoseconds,
            uptime_ns: raw_timestamp,
            epoch_ms: now_epoch_ms.saturating_sub(age_ns / 1_000_000),
        },
        (None, Some(age_ns)) => ResolvedEventTime {
            unit: HotkeyTimestampUnit::MachTicks,
            uptime_ns: ticks_ns.unwrap_or(now_uptime_ns),
            epoch_ms: now_epoch_ms.saturating_sub(age_ns / 1_000_000),
        },
        (Some(_), Some(_)) | (None, None) => callback_time,
    }
}

pub fn resolve_cg_event_time(raw_timestamp: u64) -> ResolvedEventTime {
    let timebase = mach_timebase();
    let now_uptime_ns = monotonic_now_ns();
    let now_epoch_ms = epoch_now_ms();
    resolve_event_time_at(raw_timestamp, timebase, now_uptime_ns, now_epoch_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. On a 1/1 timebase, identical nanosecond and tick readings are misclassified as ambiguous instead of Nanoseconds.
    // 2. On an Apple silicon 125/3 timebase, mach-tick timestamps are treated as nanoseconds, compressing intervals 41.67x.
    // 3. On a 125/3 timebase, nanosecond timestamps are misclassified as ticks or rejected.
    // 4. Synthetic zero timestamps subtract full machine uptime instead of falling back to callback time.
    // 5. Timestamps in the future (either as nanoseconds or as ticks) are accepted instead of falling back to callback time.
    // 6. On a machine up for less than the plausibility window, both nanosecond and tick readings look plausible and pick the wrong unit instead of callback time.
    // 7. A 3-second hold expressed in 125/3 ticks compresses into a 72 ms tap instead of preserving 3,000 ms on the unified clock.

    const ONE_TO_ONE: MachTimebase = MachTimebase { numer: 1, denom: 1 };
    const APPLE_SILICON: MachTimebase = MachTimebase {
        numer: 125,
        denom: 3,
    };

    #[test]
    fn resolves_nanoseconds_on_one_to_one_timebase() {
        let now_uptime_ns = 120_000_000_000_u64;
        let now_epoch_ms = 1_766_142_485_000_u64;
        let raw = now_uptime_ns - 25_000_000;

        let resolved = resolve_event_time_at(raw, ONE_TO_ONE, now_uptime_ns, now_epoch_ms);
        assert_eq!(resolved.unit, HotkeyTimestampUnit::Nanoseconds);
        assert_eq!(resolved.uptime_ns, raw);
        assert_eq!(resolved.epoch_ms, now_epoch_ms - 25);
    }

    #[test]
    fn resolves_mach_ticks_on_apple_silicon_timebase_and_preserves_hold_duration() {
        let now_uptime_ns = 120_000_000_000_u64;
        let now_epoch_ms = 1_766_142_485_000_u64;
        let event_ns = now_uptime_ns - 15_000_000;
        let raw_ticks = (event_ns * 3) / 125;

        let down = resolve_event_time_at(raw_ticks, APPLE_SILICON, now_uptime_ns, now_epoch_ms);
        assert_eq!(down.unit, HotkeyTimestampUnit::MachTicks);
        assert_eq!(down.uptime_ns, event_ns);
        assert_eq!(down.epoch_ms, now_epoch_ms - 15);

        // 3 seconds later, a release in ticks must measure as 3,000 ms (not 72 ms).
        let up_now_uptime_ns = now_uptime_ns + 3_000_000_000;
        let up_now_epoch_ms = now_epoch_ms + 3_000;
        let up_event_ns = up_now_uptime_ns - 15_000_000;
        let up_raw_ticks = (up_event_ns * 3) / 125;

        let up = resolve_event_time_at(
            up_raw_ticks,
            APPLE_SILICON,
            up_now_uptime_ns,
            up_now_epoch_ms,
        );
        assert_eq!(up.unit, HotkeyTimestampUnit::MachTicks);
        assert_eq!(up.epoch_ms - down.epoch_ms, 3_000);
    }

    #[test]
    fn resolves_nanoseconds_on_apple_silicon_timebase() {
        let now_uptime_ns = 120_000_000_000_u64;
        let now_epoch_ms = 1_766_142_485_000_u64;
        let raw_ns = now_uptime_ns - 20_000_000;

        let resolved = resolve_event_time_at(raw_ns, APPLE_SILICON, now_uptime_ns, now_epoch_ms);
        assert_eq!(resolved.unit, HotkeyTimestampUnit::Nanoseconds);
        assert_eq!(resolved.uptime_ns, raw_ns);
        assert_eq!(resolved.epoch_ms, now_epoch_ms - 20);
    }

    #[test]
    fn falls_back_to_callback_time_for_zero_future_and_short_uptime_ambiguity() {
        let now_uptime_ns = 120_000_000_000_u64;
        let now_epoch_ms = 1_766_142_485_000_u64;

        // Zero timestamp (synthetic events).
        let zero = resolve_event_time_at(0, APPLE_SILICON, now_uptime_ns, now_epoch_ms);
        assert_eq!(zero.unit, HotkeyTimestampUnit::CallbackTime);
        assert_eq!(zero.uptime_ns, now_uptime_ns);
        assert_eq!(zero.epoch_ms, now_epoch_ms);

        // Future timestamp as nanoseconds (on 1/1 and 125/3) and as ticks (on 125/3).
        let future_ns_1_1 = resolve_event_time_at(
            now_uptime_ns + 50_000_000,
            ONE_TO_ONE,
            now_uptime_ns,
            now_epoch_ms,
        );
        assert_eq!(future_ns_1_1.unit, HotkeyTimestampUnit::CallbackTime);
        assert_eq!(future_ns_1_1.epoch_ms, now_epoch_ms);

        let future_ns_m4 = resolve_event_time_at(
            now_uptime_ns + 50_000_000,
            APPLE_SILICON,
            now_uptime_ns,
            now_epoch_ms,
        );
        assert_eq!(future_ns_m4.unit, HotkeyTimestampUnit::CallbackTime);
        assert_eq!(future_ns_m4.epoch_ms, now_epoch_ms);

        let future_ticks_m4 = resolve_event_time_at(
            ((now_uptime_ns + 50_000_000) * 3) / 125,
            APPLE_SILICON,
            now_uptime_ns,
            now_epoch_ms,
        );
        assert_eq!(future_ticks_m4.unit, HotkeyTimestampUnit::CallbackTime);
        assert_eq!(future_ticks_m4.epoch_ms, now_epoch_ms);

        // Machine up for less than the plausibility window (2 s < 5 s):
        // a tick value for 1.985 s (~47.64 ms as raw ns) is plausible under BOTH readings.
        let short_uptime_ns = 2_000_000_000_u64;
        let short_ticks = ((short_uptime_ns - 15_000_000) * 3) / 125;
        let ambiguous =
            resolve_event_time_at(short_ticks, APPLE_SILICON, short_uptime_ns, now_epoch_ms);
        assert_eq!(ambiguous.unit, HotkeyTimestampUnit::CallbackTime);
        assert_eq!(ambiguous.uptime_ns, short_uptime_ns);
        assert_eq!(ambiguous.epoch_ms, now_epoch_ms);
    }
}
