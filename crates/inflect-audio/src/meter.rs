use inflect_core::AudioLevel;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct LevelMeter {
    packed: AtomicU64,
}

impl LevelMeter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn measure(&self, samples: &[f32]) -> AudioLevel {
        let level = measure_level(samples);
        self.update(level);
        level
    }

    pub fn update(&self, level: AudioLevel) {
        let rms = sanitize_magnitude(level.rms);
        let peak = sanitize_magnitude(level.peak);
        self.packed.store(pack_level(rms, peak), Ordering::Relaxed);
    }

    pub fn current(&self) -> AudioLevel {
        unpack_level(self.packed.load(Ordering::Relaxed))
    }

    pub fn reset(&self) {
        self.packed.store(0, Ordering::Relaxed);
    }
}

pub fn measure_level(samples: &[f32]) -> AudioLevel {
    let mut sum_sq = 0.0f64;
    let mut peak = 0.0f32;
    let mut count = 0usize;

    for &sample in samples {
        if !sample.is_finite() {
            continue;
        }
        let abs = sample.abs();
        if abs > peak {
            peak = abs;
        }
        let val = f64::from(sample);
        sum_sq += val * val;
        count += 1;
    }

    if count == 0 {
        return AudioLevel::default();
    }

    AudioLevel {
        rms: (sum_sq / count as f64).sqrt() as f32,
        peak,
    }
}

fn sanitize_magnitude(val: f32) -> f32 {
    if val.is_finite() && val > 0.0 {
        val
    } else {
        0.0
    }
}

fn pack_level(rms: f32, peak: f32) -> u64 {
    u64::from(rms.to_bits()) | (u64::from(peak.to_bits()) << 32)
}

fn unpack_level(bits: u64) -> AudioLevel {
    AudioLevel {
        rms: f32::from_bits(bits as u32),
        peak: f32::from_bits((bits >> 32) as u32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    #[test]
    fn empty_and_silent_slices_measure_zero() {
        let meter = LevelMeter::new();
        assert_eq!(meter.measure(&[]), AudioLevel::default());
        assert_eq!(meter.measure(&[0.0; 128]), AudioLevel::default());
    }

    #[test]
    fn constant_signal_has_equal_rms_and_peak() {
        let meter = LevelMeter::new();
        let level = meter.measure(&[-0.5; 64]);
        assert!((level.rms - 0.5).abs() < 1e-6, "rms={}", level.rms);
        assert!((level.peak - 0.5).abs() < 1e-6, "peak={}", level.peak);
        assert_eq!(meter.current(), level);
    }

    #[test]
    fn sine_wave_rms_matches_amplitude_over_sqrt2() {
        let meter = LevelMeter::new();
        let amp = 0.8f32;
        let samples: Vec<f32> = (0..1_600)
            .map(|i| amp * (2.0 * PI * 100.0 * i as f32 / 16_000.0).sin())
            .collect();
        let level = meter.measure(&samples);
        let expected_rms = amp / 2.0f32.sqrt();
        assert!(
            (level.rms - expected_rms).abs() < 1e-3,
            "rms={} expected={}",
            level.rms,
            expected_rms
        );
        assert!(
            (level.peak - amp).abs() < 1e-3,
            "peak={} expected={}",
            level.peak,
            amp
        );
    }

    #[test]
    fn non_finite_samples_do_not_poison_meter() {
        let meter = LevelMeter::new();
        let level = meter.measure(&[f32::NAN, f32::INFINITY, -0.25, f32::NEG_INFINITY, 0.25]);
        assert!(level.rms.is_finite(), "rms must be finite: {}", level.rms);
        assert!(
            level.peak.is_finite(),
            "peak must be finite: {}",
            level.peak
        );
        assert!((level.peak - 0.25).abs() < 1e-6);
    }

    #[test]
    fn atomic_snapshot_never_tears_rms_and_peak_across_threads() {
        let meter = Arc::new(LevelMeter::new());
        let done = Arc::new(AtomicBool::new(false));
        let writer_meter = Arc::clone(&meter);
        let writer_done = Arc::clone(&done);

        let writer = thread::spawn(move || {
            for i in 0..50_000u32 {
                let (rms, peak) = if i % 2 == 0 { (0.1, 0.1) } else { (0.9, 0.9) };
                writer_meter.update(AudioLevel { rms, peak });
            }
            writer_done.store(true, Ordering::Release);
        });

        while !done.load(Ordering::Acquire) {
            let level = meter.current();
            assert!(
                (level.rms - level.peak).abs() < 1e-6,
                "torn atomic read: rms={} peak={}",
                level.rms,
                level.peak
            );
        }
        writer.join().expect("writer");
        let final_level = meter.current();
        assert!(final_level.peak > 0.0, "meter must reflect updates");
        assert!((final_level.rms - final_level.peak).abs() < 1e-6);
        meter.reset();
        assert_eq!(meter.current(), AudioLevel::default());
    }
}
