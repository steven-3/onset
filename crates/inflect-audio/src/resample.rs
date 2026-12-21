use inflect_core::{InflectError, Result, SAMPLE_RATE};
use std::f64::consts::PI;

const POLYPHASE_PHASES: usize = 128;
const ZERO_CROSSINGS: f64 = 10.0;
const KAISER_BETA: f64 = 6.0;
const MIN_HALF_TAPS: usize = 8;
const MAX_HALF_TAPS: usize = 96;

#[derive(Debug, Clone)]
struct PolyphaseKernel {
    half_taps: usize,
    taps: usize,
    step: f64,
    table: Vec<f32>,
}

impl PolyphaseKernel {
    fn new(input_rate: u32, output_rate: u32) -> Self {
        let in_rate = f64::from(input_rate);
        let out_rate = f64::from(output_rate);
        let step = in_rate / out_rate;
        let cutoff = if in_rate > out_rate {
            0.45 * (out_rate / in_rate)
        } else {
            0.45
        };

        let half_taps =
            ((ZERO_CROSSINGS / (2.0 * cutoff)).ceil() as usize).clamp(MIN_HALF_TAPS, MAX_HALF_TAPS);
        let taps = 2 * half_taps;
        let mut table = vec![0.0f32; (POLYPHASE_PHASES + 1) * taps];
        let inv_i0_beta = 1.0 / bessel_i0(KAISER_BETA);

        for phase in 0..=POLYPHASE_PHASES {
            let frac = phase as f64 / POLYPHASE_PHASES as f64;
            let row = &mut table[phase * taps..(phase + 1) * taps];
            let mut sum = 0.0f64;

            for (k, slot) in row.iter_mut().enumerate() {
                let d = (k as f64 - (half_taps - 1) as f64) - frac;
                let u = d / half_taps as f64;
                let weight = if u.abs() < 1.0 {
                    let window = bessel_i0(KAISER_BETA * (1.0 - u * u).sqrt()) * inv_i0_beta;
                    sinc(2.0 * cutoff * d) * window
                } else {
                    0.0
                };
                *slot = weight as f32;
                sum += weight;
            }

            if sum.abs() > 1e-12 {
                let inv_sum = (1.0 / sum) as f32;
                for slot in row.iter_mut() {
                    *slot *= inv_sum;
                }
            }
        }

        Self {
            half_taps,
            taps,
            step,
            table,
        }
    }

    #[inline]
    fn interpolate(&self, window: &[f32], frac: f64) -> f32 {
        let scaled = frac * POLYPHASE_PHASES as f64;
        let phase = (scaled as usize).min(POLYPHASE_PHASES - 1);
        let alpha = (scaled - phase as f64) as f32;
        let row_a = &self.table[phase * self.taps..(phase + 1) * self.taps];

        if alpha < 1e-6 {
            return dot_product(window, row_a);
        }

        let row_b = &self.table[(phase + 1) * self.taps..(phase + 2) * self.taps];
        let a = dot_product(window, row_a);
        let b = dot_product(window, row_b);
        a + alpha * (b - a)
    }
}

#[inline]
fn dot_product(a: &[f32], b: &[f32]) -> f32 {
    let mut sum = 0.0f32;
    for (&x, &w) in a.iter().zip(b.iter()) {
        sum += x * w;
    }
    sum
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let px = PI * x;
        px.sin() / px
    }
}

fn bessel_i0(x: f64) -> f64 {
    let half_x = 0.5 * x;
    let mut sum = 1.0f64;
    let mut term = 1.0f64;
    for k in 1..=24 {
        let factor = half_x / f64::from(k);
        term *= factor * factor;
        sum += term;
        if term < 1e-16 * sum {
            break;
        }
    }
    sum
}

#[derive(Debug, Clone)]
pub struct StreamingResampler {
    input_rate: u32,
    channels: u16,
    kernel: Option<PolyphaseKernel>,
    history: Vec<f32>,
    next_pos: f64,
    scratch_mono: Vec<f32>,
    has_input: bool,
}

impl StreamingResampler {
    pub fn new(input_rate: u32, channels: u16) -> Result<Self> {
        validate_format(input_rate, channels)?;
        let kernel = if input_rate == SAMPLE_RATE {
            None
        } else {
            Some(PolyphaseKernel::new(input_rate, SAMPLE_RATE))
        };
        let lead_zeros = kernel.as_ref().map_or(0, |k| k.half_taps - 1);
        let history = vec![0.0f32; lead_zeros];

        Ok(Self {
            input_rate,
            channels,
            kernel,
            history,
            next_pos: lead_zeros as f64,
            scratch_mono: Vec::new(),
            has_input: false,
        })
    }

    pub fn input_rate(&self) -> u32 {
        self.input_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn process(&mut self, interleaved: &[f32], out: &mut Vec<f32>) -> Result<usize> {
        if interleaved.is_empty() {
            return Ok(0);
        }
        if self.channels == 1 {
            return Ok(self.process_mono(interleaved, out));
        }

        let mut mono = std::mem::take(&mut self.scratch_mono);
        mono.clear();
        let fold_result = fold_to_mono(interleaved, self.channels, &mut mono);
        let produced = match fold_result {
            Ok(_) => Ok(self.process_mono(&mono, out)),
            Err(err) => Err(err),
        };
        self.scratch_mono = mono;
        produced
    }

    pub fn process_mono(&mut self, mono: &[f32], out: &mut Vec<f32>) -> usize {
        if mono.is_empty() {
            return 0;
        }
        self.has_input = true;

        let Some(kernel) = &self.kernel else {
            out.extend_from_slice(mono);
            return mono.len();
        };

        self.history.extend_from_slice(mono);
        let est_out = ((mono.len() as f64) / kernel.step).ceil() as usize + 2;
        out.reserve(est_out);

        let produced = self.run_kernel_until(self.history.len(), out);
        self.compact_history();
        produced
    }

    pub fn flush(&mut self, out: &mut Vec<f32>) -> usize {
        if !self.has_input {
            return 0;
        }
        let Some(kernel) = &self.kernel else {
            self.reset();
            return 0;
        };

        let valid_end = self.history.len();
        let pad = kernel.half_taps + 1;
        self.history.resize(valid_end + pad, 0.0);

        let before = out.len();
        let half_taps = kernel.half_taps;
        let taps = kernel.taps;
        let step = kernel.step;
        let mut pos = self.next_pos;

        while (pos as usize) < valid_end {
            let center = pos.floor() as usize;
            let start = center - (half_taps - 1);
            if start + taps > self.history.len() {
                break;
            }
            let frac = pos - center as f64;
            let sample = kernel.interpolate(&self.history[start..start + taps], frac);
            out.push(sample);
            pos += step;
        }

        self.reset();
        out.len() - before
    }

    pub fn reset(&mut self) {
        let lead_zeros = self.kernel.as_ref().map_or(0, |k| k.half_taps - 1);
        self.history.clear();
        self.history.resize(lead_zeros, 0.0);
        self.next_pos = lead_zeros as f64;
        self.has_input = false;
    }

    fn run_kernel_until(&mut self, available_len: usize, out: &mut Vec<f32>) -> usize {
        let Some(kernel) = &self.kernel else {
            return 0;
        };
        let half_taps = kernel.half_taps;
        let taps = kernel.taps;
        let step = kernel.step;
        let before = out.len();
        let mut pos = self.next_pos;

        loop {
            let center = pos.floor() as usize;
            let start = center - (half_taps - 1);
            if start + taps > available_len {
                break;
            }
            let frac = pos - center as f64;
            let sample = kernel.interpolate(&self.history[start..start + taps], frac);
            out.push(sample);
            pos += step;
        }

        self.next_pos = pos;
        out.len() - before
    }

    fn compact_history(&mut self) {
        let Some(kernel) = &self.kernel else {
            return;
        };
        let keep_from = (self.next_pos.floor() as usize).saturating_sub(kernel.half_taps - 1);
        if keep_from > 0 {
            let remaining = self.history.len() - keep_from;
            self.history.copy_within(keep_from.., 0);
            self.history.truncate(remaining);
            self.next_pos -= keep_from as f64;
        }
    }
}

pub fn fold_to_mono(interleaved: &[f32], channels: u16, out: &mut Vec<f32>) -> Result<usize> {
    let ch = usize::from(channels);
    if ch == 0 {
        return Err(InflectError::Audio(
            "channel count must be at least 1".to_owned(),
        ));
    }
    if !interleaved.len().is_multiple_of(ch) {
        return Err(InflectError::Audio(format!(
            "interleaved sample count {} is not divisible by {} channel(s)",
            interleaved.len(),
            ch
        )));
    }
    if interleaved.is_empty() {
        return Ok(0);
    }

    let frames = interleaved.len() / ch;
    out.reserve(frames);

    match ch {
        1 => out.extend_from_slice(interleaved),
        2 => {
            for &[left, right] in interleaved.as_chunks::<2>().0 {
                out.push(0.5 * (left + right));
            }
        }
        _ => {
            let inv = 1.0 / ch as f32;
            for frame in interleaved.chunks_exact(ch) {
                let sum: f32 = frame.iter().copied().sum();
                out.push(sum * inv);
            }
        }
    }

    Ok(frames)
}

pub fn resample_to_16k_mono(samples: &[f32], input_rate: u32, channels: u16) -> Result<Vec<f32>> {
    validate_format(input_rate, channels)?;
    let ch = usize::from(channels);
    if !samples.len().is_multiple_of(ch) {
        return Err(InflectError::Audio(format!(
            "interleaved sample count {} is not divisible by {} channel(s)",
            samples.len(),
            ch
        )));
    }
    if samples.is_empty() {
        return Ok(Vec::new());
    }

    let frames = samples.len() / ch;
    let est_len =
        ((frames as f64) * f64::from(SAMPLE_RATE) / f64::from(input_rate)).ceil() as usize + 4;
    let mut out = Vec::with_capacity(est_len);

    if input_rate == SAMPLE_RATE {
        fold_to_mono(samples, channels, &mut out)?;
        return Ok(out);
    }

    let mut resampler = StreamingResampler::new(input_rate, channels)?;
    resampler.process(samples, &mut out)?;
    resampler.flush(&mut out);
    Ok(out)
}

fn validate_format(input_rate: u32, channels: u16) -> Result<()> {
    if input_rate == 0 {
        return Err(InflectError::Audio(
            "sample rate must be greater than 0".to_owned(),
        ));
    }
    if channels == 0 {
        return Err(InflectError::Audio(
            "channel count must be at least 1".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::SAMPLE_RATE;
    use std::f64::consts::PI;

    fn sine_wave(rate: u32, freq_hz: f64, duration_secs: f64, amp: f32) -> Vec<f32> {
        let len = (f64::from(rate) * duration_secs).round() as usize;
        (0..len)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                amp * (2.0 * PI * freq_hz * t).sin() as f32
            })
            .collect()
    }

    fn dft_magnitude_at(samples: &[f32], rate: u32, freq_hz: f64) -> f64 {
        let mut re = 0.0f64;
        let mut im = 0.0f64;
        let n = samples.len() as f64;
        for (i, &x) in samples.iter().enumerate() {
            let w = 0.5 * (1.0 - (2.0 * PI * i as f64 / (n - 1.0)).cos());
            let angle = 2.0 * PI * freq_hz * i as f64 / f64::from(rate);
            re += f64::from(x) * w * angle.cos();
            im -= f64::from(x) * w * angle.sin();
        }
        4.0 * (re * re + im * im).sqrt() / n
    }

    fn dominant_frequency(samples: &[f32], rate: u32, min_hz: usize, max_hz: usize) -> (f64, f64) {
        let mut best_freq = 0.0;
        let mut best_mag = -1.0;
        for hz in (min_hz..=max_hz).step_by(5) {
            let mag = dft_magnitude_at(samples, rate, hz as f64);
            if mag > best_mag {
                best_mag = mag;
                best_freq = hz as f64;
            }
        }
        (best_freq, best_mag)
    }

    #[test]
    fn rejects_invalid_rate_channels_or_misaligned_interleaved_input() {
        assert!(matches!(
            resample_to_16k_mono(&[0.0; 16], 0, 1),
            Err(InflectError::Audio(_))
        ));
        assert!(matches!(
            resample_to_16k_mono(&[0.0; 16], 48_000, 0),
            Err(InflectError::Audio(_))
        ));
        assert!(matches!(
            resample_to_16k_mono(&[0.0; 5], 48_000, 2),
            Err(InflectError::Audio(_))
        ));
        assert!(matches!(
            StreamingResampler::new(0, 1),
            Err(InflectError::Audio(_))
        ));
        assert!(matches!(
            StreamingResampler::new(48_000, 0),
            Err(InflectError::Audio(_))
        ));
    }

    #[test]
    fn downsampling_48k_and_44k1_keeps_sine_at_its_frequency_and_amplitude() {
        for &(input_rate, freq_hz) in &[
            (48_000u32, 440.0f64),
            (48_000, 2_000.0),
            (44_100, 440.0),
            (44_100, 3_000.0),
            (8_000, 440.0),
        ] {
            let input = sine_wave(input_rate, freq_hz, 0.5, 0.8);
            let output = resample_to_16k_mono(&input, input_rate, 1).expect("resample");
            assert!(
                (output.len() as isize - 8_000).abs() <= 2,
                "unexpected length {} for rate {input_rate}",
                output.len()
            );

            let steady = &output[256..output.len() - 256];
            let (peak_hz, peak_mag) = dominant_frequency(steady, SAMPLE_RATE, 100, 7_500);
            assert!(
                (peak_hz - freq_hz).abs() <= 10.0,
                "rate={input_rate} freq={freq_hz}: got peak at {peak_hz} Hz"
            );
            assert!(
                (peak_mag - 0.8).abs() < 0.05,
                "rate={input_rate} freq={freq_hz}: amplitude drifted to {peak_mag}"
            );
        }
    }

    #[test]
    fn stereo_folds_to_mono_by_averaging_channels() {
        let mono = sine_wave(48_000, 1_000.0, 0.25, 0.8);
        let mut left_only = Vec::with_capacity(mono.len() * 2);
        let mut opposite_phase = Vec::with_capacity(mono.len() * 2);
        for &s in &mono {
            left_only.push(s);
            left_only.push(0.0);
            opposite_phase.push(s);
            opposite_phase.push(-s);
        }

        let half = resample_to_16k_mono(&left_only, 48_000, 2).expect("left only");
        let steady_half = &half[256..half.len() - 256];
        let (peak_hz, peak_mag) = dominant_frequency(steady_half, SAMPLE_RATE, 200, 4_000);
        assert!((peak_hz - 1_000.0).abs() <= 10.0, "peak_hz={peak_hz}");
        assert!(
            (peak_mag - 0.4).abs() < 0.04,
            "left-only stereo fold should halve amplitude to ~0.4, got {peak_mag}"
        );

        let cancelled = resample_to_16k_mono(&opposite_phase, 48_000, 2).expect("opposite phase");
        let max_abs = cancelled
            .iter()
            .copied()
            .map(f32::abs)
            .fold(0.0f32, f32::max);
        assert!(
            max_abs < 1e-5,
            "opposite-phase stereo should cancel to silence, got max_abs={max_abs}"
        );
    }

    #[test]
    fn anti_aliasing_attenuates_above_nyquist_tone() {
        let high = sine_wave(48_000, 12_000.0, 0.5, 1.0);
        let output = resample_to_16k_mono(&high, 48_000, 1).expect("resample 12k");
        let steady = &output[256..output.len() - 256];
        let alias_mag = dft_magnitude_at(steady, SAMPLE_RATE, 4_000.0);
        let alias_db = 20.0 * alias_mag.max(1e-12).log10();
        assert!(
            alias_db < -45.0,
            "12 kHz tone aliased to 4 kHz at {alias_db:.1} dB (mag={alias_mag})"
        );
    }

    #[test]
    fn unity_dc_gain_holds_for_arbitrary_ratio() {
        let dc = vec![1.0f32; 44_100 / 2];
        let output = resample_to_16k_mono(&dc, 44_100, 1).expect("resample dc");
        for (i, &s) in output[64..output.len() - 64].iter().enumerate() {
            assert!(
                (s - 1.0).abs() < 1e-3,
                "DC gain drifted at sample {i}: got {s}"
            );
        }
    }

    #[test]
    fn streaming_chunked_resampling_matches_one_shot_without_boundary_clicks() {
        let input = sine_wave(44_100, 880.0, 0.5, 0.7);
        let mut stereo = Vec::with_capacity(input.len() * 2);
        for &s in &input {
            stereo.push(s);
            stereo.push(s);
        }

        let one_shot = resample_to_16k_mono(&stereo, 44_100, 2).expect("one shot");

        let mut resampler = StreamingResampler::new(44_100, 2).expect("streaming");
        let mut streamed = Vec::new();
        for chunk in stereo.chunks(137 * 2) {
            resampler.process(chunk, &mut streamed).expect("chunk");
        }
        resampler.flush(&mut streamed);

        assert_eq!(streamed.len(), one_shot.len());
        let max_diff = streamed
            .iter()
            .zip(one_shot.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_diff < 1e-5,
            "streaming output diverged from one-shot by {max_diff}"
        );
    }
}
