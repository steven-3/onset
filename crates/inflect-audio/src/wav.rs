use crate::meter::measure_level;
use crate::resample::resample_to_16k_mono;
use inflect_core::{AudioLevel, AudioSource, CHANNELS, InflectError, Result, SAMPLE_RATE};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WavPacing {
    #[default]
    Instant,
    Realtime,
}

#[derive(Debug, Clone)]
pub struct WavAudioSource {
    path: PathBuf,
    pacing: WavPacing,
    samples: Arc<[f32]>,
    cursor: usize,
    active: bool,
    started_at: Option<Instant>,
    level: AudioLevel,
}

impl WavAudioSource {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_pacing(path, WavPacing::Instant)
    }

    pub fn realtime(path: impl Into<PathBuf>) -> Self {
        Self::with_pacing(path, WavPacing::Realtime)
    }

    pub fn with_pacing(path: impl Into<PathBuf>, pacing: WavPacing) -> Self {
        Self {
            path: path.into(),
            pacing,
            samples: Arc::from([]),
            cursor: 0,
            active: false,
            started_at: None,
            level: AudioLevel::default(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn pacing(&self) -> WavPacing {
        self.pacing
    }

    pub fn is_eof(&self) -> bool {
        !self.active || self.cursor >= self.samples.len()
    }

    pub fn total_samples(&self) -> usize {
        self.samples.len()
    }

    fn available_end(&self) -> usize {
        match self.pacing {
            WavPacing::Instant => self.samples.len(),
            WavPacing::Realtime => {
                let Some(started_at) = self.started_at else {
                    return self.cursor;
                };
                let elapsed = started_at.elapsed().as_secs_f64();
                let target = (elapsed * f64::from(SAMPLE_RATE)).floor() as usize;
                target.min(self.samples.len())
            }
        }
    }
}

pub fn read_wav_16k_mono(path: &Path) -> Result<Vec<f32>> {
    let reader = hound::WavReader::open(path).map_err(|err| map_hound_error(path, err))?;
    let spec = reader.spec();
    if spec.channels == 0 {
        return Err(InflectError::Audio(format!(
            "invalid wav {}: channel count is 0",
            path.display()
        )));
    }
    if spec.sample_rate == 0 {
        return Err(InflectError::Audio(format!(
            "invalid wav {}: sample rate is 0",
            path.display()
        )));
    }

    let interleaved = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .into_samples::<f32>()
            .map(|s| s.map_err(|err| map_hound_error(path, err)))
            .collect::<Result<Vec<f32>>>()?,
        hound::SampleFormat::Int => {
            if spec.bits_per_sample == 0 || spec.bits_per_sample > 32 {
                return Err(InflectError::Audio(format!(
                    "unsupported integer bit depth {} in {}",
                    spec.bits_per_sample,
                    path.display()
                )));
            }
            let scale = 1.0f32 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .into_samples::<i32>()
                .map(|s| {
                    s.map(|val| (val as f32 * scale).clamp(-1.0, 1.0))
                        .map_err(|err| map_hound_error(path, err))
                })
                .collect::<Result<Vec<f32>>>()?
        }
    };

    resample_to_16k_mono(&interleaved, spec.sample_rate, spec.channels)
}

pub fn write_wav_16k_mono(path: &Path, samples: &[f32]) -> Result<()> {
    let spec = hound::WavSpec {
        channels: CHANNELS,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .map_err(|err| InflectError::Io(format!("failed to create {}: {err}", path.display())))?;
    for &sample in samples {
        let clamped = if sample.is_finite() {
            sample.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let quantized = (clamped * f32::from(i16::MAX)).round() as i16;
        writer.write_sample(quantized).map_err(|err| {
            InflectError::Io(format!("failed to write {}: {err}", path.display()))
        })?;
    }
    writer
        .finalize()
        .map_err(|err| InflectError::Io(format!("failed to finalize {}: {err}", path.display())))
}

fn map_hound_error(path: &Path, err: hound::Error) -> InflectError {
    match err {
        hound::Error::IoError(io_err)
            if matches!(
                io_err.kind(),
                ErrorKind::NotFound | ErrorKind::PermissionDenied
            ) =>
        {
            InflectError::Io(format!("failed to open {}: {io_err}", path.display()))
        }
        other => InflectError::Audio(format!("invalid wav {}: {other}", path.display())),
    }
}

impl AudioSource for WavAudioSource {
    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        let loaded = read_wav_16k_mono(&self.path)?;
        self.samples = Arc::from(loaded);
        self.cursor = 0;
        self.active = true;
        self.started_at = Some(Instant::now());
        self.level = AudioLevel::default();
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        if !self.active {
            return Ok(0);
        }
        let end = self.available_end();
        if end <= self.cursor {
            return Ok(0);
        }
        let chunk = &self.samples[self.cursor..end];
        out.extend_from_slice(chunk);
        self.cursor = end;
        self.level = measure_level(chunk);
        Ok(chunk.len())
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        if !self.active {
            return Ok(Vec::new());
        }
        let end = self.available_end();
        let remainder = if end > self.cursor {
            self.samples[self.cursor..end].to_vec()
        } else {
            Vec::new()
        };
        self.cursor = end;
        self.active = false;
        self.started_at = None;
        self.level = AudioLevel::default();
        Ok(remainder)
    }

    fn level(&self) -> AudioLevel {
        self.level
    }

    fn is_exhausted(&self) -> bool {
        self.active && self.cursor >= self.samples.len()
    }

    fn requires_microphone_permission(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::SAMPLE_RATE;
    use std::f32::consts::PI;
    use std::fs;
    use std::thread;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn temp_wav_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "inflect-audio-test-{label}-{}-{nanos}.wav",
            std::process::id()
        ))
    }

    fn write_test_wav_i16(path: &Path, sample_rate: u32, channels: u16, interleaved: &[f32]) {
        let spec = hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).expect("create wav");
        for &sample in interleaved {
            let scaled = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            writer.write_sample(scaled).expect("write sample");
        }
        writer.finalize().expect("finalize wav");
    }

    #[test]
    fn corrupt_or_missing_wav_returns_error() {
        let missing = temp_wav_path("missing");
        let mut src = WavAudioSource::new(&missing);
        assert!(src.start(None).is_err());

        let corrupt = temp_wav_path("corrupt");
        fs::write(&corrupt, b"RIFF").expect("write corrupt");
        let mut corrupt_src = WavAudioSource::new(&corrupt);
        assert!(
            matches!(corrupt_src.start(None), Err(InflectError::Audio(_))),
            "truncated RIFF header must fail as audio error"
        );
        let _ = fs::remove_file(&corrupt);
    }

    #[test]
    fn instant_mode_resamples_stereo_48k_and_stop_returns_remainder_exactly_once() {
        let path = temp_wav_path("stereo48k");
        let frames = 48_000 / 2;
        let mut stereo = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = 0.6 * (2.0 * PI * 440.0 * i as f32 / 48_000.0).sin();
            stereo.push(s);
            stereo.push(s);
        }
        write_test_wav_i16(&path, 48_000, 2, &stereo);

        let mut source = WavAudioSource::new(&path);
        source.start(None).expect("start");
        assert!((source.total_samples() as isize - 8_000).abs() <= 2);

        let remainder = source.stop().expect("stop 1");
        assert!((remainder.len() as isize - 8_000).abs() <= 2);

        let second = source.stop().expect("stop 2");
        assert!(second.is_empty(), "stop must return remainder exactly once");

        let mut after = Vec::new();
        assert_eq!(source.drain(&mut after).expect("drain after stop"), 0);
        assert!(after.is_empty());

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn write_and_read_roundtrip_16k_mono_wav() {
        let path = temp_wav_path("roundtrip");
        let samples: Vec<f32> = (0..1_600)
            .map(|i| 0.5 * (2.0 * PI * 500.0 * i as f32 / SAMPLE_RATE as f32).sin())
            .collect();
        write_wav_16k_mono(&path, &samples).expect("write");
        let loaded = read_wav_16k_mono(&path).expect("read");
        assert_eq!(loaded.len(), samples.len());
        let max_err = loaded
            .iter()
            .zip(samples.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_err < 1e-3,
            "16-bit PCM roundtrip error too high: {max_err}"
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn realtime_mode_paces_delivery_without_returning_entire_file_immediately() {
        let path = temp_wav_path("realtime");
        let samples: Vec<f32> = (0..SAMPLE_RATE as usize)
            .map(|i| 0.4 * (2.0 * PI * 300.0 * i as f32 / SAMPLE_RATE as f32).sin())
            .collect();
        write_test_wav_i16(&path, SAMPLE_RATE, 1, &samples);

        let mut source = WavAudioSource::realtime(&path);
        source.start(None).expect("start realtime");

        let mut chunk1 = Vec::new();
        source.drain(&mut chunk1).expect("immediate drain");
        assert!(
            chunk1.len() < 1_600,
            "realtime drain immediately delivered {} samples (> 100ms)",
            chunk1.len()
        );

        thread::sleep(Duration::from_millis(80));
        let mut chunk2 = Vec::new();
        let n2 = source.drain(&mut chunk2).expect("paced drain");
        assert!(
            (600..4_800).contains(&n2),
            "expected ~1280 samples after 80ms sleep, got {n2}"
        );
        assert!(
            source.level().rms > 0.1,
            "level should reflect active audio"
        );

        let rem = source.stop().expect("stop realtime");
        assert!(chunk1.len() + chunk2.len() + rem.len() < samples.len());
        assert!(source.stop().expect("second stop").is_empty());

        let _ = fs::remove_file(&path);
    }
}
