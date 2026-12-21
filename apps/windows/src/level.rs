use std::time::Duration;

/// Maximum number of live audio level updates allowed to reach the bar per second.
pub const LEVEL_MAX_HZ: u32 = 30;

/// Minimum spacing between two emitted live levels so no 1-second window can exceed 30 updates.
pub const LEVEL_MIN_INTERVAL: Duration =
    Duration::from_nanos(1_000_000_000_u64.div_ceil(LEVEL_MAX_HZ as u64));

/// Scale raw RMS into the normalized `[0.0, 1.0]` range used by the recording bar waveform,
/// matching the macOS envelope sensitivity (`min(1, sqrt(max(0, rms) * 3))` before `sqrt`).
pub fn normalize_rms(rms: f32) -> f32 {
    let clean = sanitize_rms(rms);
    (clean * 3.0).min(1.0)
}

fn sanitize_rms(rms: f32) -> f32 {
    if rms.is_finite() && rms > 0.0 {
        rms
    } else {
        0.0
    }
}

/// Rate-limits live microphone levels to at most [`LEVEL_MAX_HZ`] updates per second while
/// preserving peak amplitude across suppressed samples so short speech syllables remain visible.
#[derive(Debug, Clone, Default)]
pub struct LevelRateLimiter {
    last_emitted: Option<Duration>,
    pending_peak_raw: Option<f32>,
}

impl LevelRateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear rate-limit history when starting a new recording so the first sample passes immediately.
    pub fn reset(&mut self) {
        self.last_emitted = None;
        self.pending_peak_raw = None;
    }

    /// Consider a raw RMS sample at monotonic timestamp `at`.
    /// Returns `Some(raw_peak)` when allowed through, or `None` when rate-limited.
    pub fn accept_raw(&mut self, at: Duration, raw_rms: f32) -> Option<f32> {
        let sample = sanitize_rms(raw_rms);
        let allowed = match self.last_emitted {
            None => true,
            Some(prev) => at
                .checked_sub(prev)
                .is_some_and(|dt| dt >= LEVEL_MIN_INTERVAL),
        };
        if allowed {
            let emitted = self
                .pending_peak_raw
                .take()
                .map_or(sample, |peak| peak.max(sample));
            self.last_emitted = Some(at);
            Some(emitted)
        } else {
            self.pending_peak_raw = Some(
                self.pending_peak_raw
                    .map_or(sample, |peak| peak.max(sample)),
            );
            None
        }
    }

    /// Consider a raw RMS sample at monotonic timestamp `at`, returning a normalized `[0.0, 1.0]`
    /// bar level when allowed through.
    pub fn accept_normalized(&mut self, at: Duration, raw_rms: f32) -> Option<f32> {
        self.accept_raw(at, raw_rms).map(normalize_rms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. A burst faster than 30 Hz emits more than 30 updates inside a 1-second window.
    // 2. A sample 1 ns before LEVEL_MIN_INTERVAL slips through, or a sample at exactly
    //    LEVEL_MIN_INTERVAL is wrongly dropped.
    // 3. The first sample after construction or reset() is suppressed instead of passing immediately.
    // 4. A loud spike during the suppressed interval is lost when a quiet sample opens the gate.
    // 5. Non-finite (NaN, +/-inf) or negative RMS corrupts pending_peak or outputs out-of-range values.
    // 6. A backwards timestamp (at < last_emitted) panics or bypasses the rate limit.

    #[test]
    fn high_rate_burst_never_exceeds_30_updates_in_any_one_second_window() {
        let mut limiter = LevelRateLimiter::new();
        let mut emitted_at = Vec::new();
        // Feed 1 sample every 1 ms for 2 full seconds (2000 samples).
        for ms in 0..2_000u64 {
            let at = Duration::from_millis(ms);
            if limiter.accept_normalized(at, 0.2).is_some() {
                emitted_at.push(at);
            }
        }
        assert!(
            !emitted_at.is_empty(),
            "rate limiter must let samples through"
        );
        for (idx, &start) in emitted_at.iter().enumerate() {
            let end = start + Duration::from_secs(1);
            let count_in_window = emitted_at[idx..].iter().take_while(|&&t| t < end).count();
            assert!(
                count_in_window <= LEVEL_MAX_HZ as usize,
                "window starting at {start:?} emitted {count_in_window} > {LEVEL_MAX_HZ}"
            );
        }
        // Verify exact nanosecond boundary: 30 emissions spaced by LEVEL_MIN_INTERVAL fit in 1s,
        // and the 31st lands past 1s.
        let mut exact = LevelRateLimiter::new();
        let mut exact_times = Vec::new();
        for step in 0..35u64 {
            let at = LEVEL_MIN_INTERVAL * step as u32;
            if exact.accept_raw(at, 0.1).is_some() {
                exact_times.push(at);
            }
        }
        let in_first_second = exact_times
            .iter()
            .filter(|&&t| t < Duration::from_secs(1))
            .count();
        assert_eq!(in_first_second, 30);
    }

    #[test]
    fn exact_interval_boundary_blocks_one_ns_early_and_allows_on_time() {
        let mut limiter = LevelRateLimiter::new();
        assert_eq!(limiter.accept_raw(Duration::ZERO, 0.1), Some(0.1));
        let one_ns_early = LEVEL_MIN_INTERVAL - Duration::from_nanos(1);
        assert_eq!(limiter.accept_raw(one_ns_early, 0.2), None);
        assert_eq!(limiter.accept_raw(LEVEL_MIN_INTERVAL, 0.05), Some(0.2));
    }

    #[test]
    fn reset_allows_immediate_first_sample_and_clears_stale_pending_peak() {
        let mut limiter = LevelRateLimiter::new();
        assert_eq!(
            limiter.accept_raw(Duration::from_millis(100), 0.1),
            Some(0.1)
        );
        assert_eq!(limiter.accept_raw(Duration::from_millis(105), 0.9), None);

        limiter.reset();
        // Next recording starts at 110ms (only 10ms after previous recording) with quiet audio.
        // Neither the previous timestamp nor the previous pending peak should leak.
        assert_eq!(
            limiter.accept_raw(Duration::from_millis(110), 0.02),
            Some(0.02)
        );
    }

    #[test]
    fn suppresses_non_finite_and_negative_values_and_handles_backwards_timestamps() {
        assert_eq!(normalize_rms(f32::NAN), 0.0);
        assert_eq!(normalize_rms(f32::INFINITY), 0.0);
        assert_eq!(normalize_rms(f32::NEG_INFINITY), 0.0);
        assert_eq!(normalize_rms(-0.5), 0.0);
        assert_eq!(normalize_rms(0.0), 0.0);
        assert!((normalize_rms(0.2) - 0.6).abs() < 1e-6);
        assert_eq!(normalize_rms(0.5), 1.0);

        let mut limiter = LevelRateLimiter::new();
        assert_eq!(
            limiter.accept_normalized(Duration::from_millis(100), f32::NAN),
            Some(0.0)
        );
        // Backwards timestamp must not panic and must not bypass rate limit.
        assert_eq!(
            limiter.accept_normalized(Duration::from_millis(50), 0.5),
            None
        );
        // NaN during suppressed window must not erase an earlier valid peak.
        assert_eq!(
            limiter.accept_normalized(Duration::from_millis(110), f32::NAN),
            None
        );
        // Gate opens with quiet sample; preserved 0.5 peak (normalized to 1.0) emerges.
        assert_eq!(
            limiter.accept_normalized(Duration::from_millis(140), 0.0),
            Some(1.0)
        );
    }
}
