use crate::meter::LevelMeter;
use crate::resample::StreamingResampler;
use crate::ring::{AudioRingBuffer, OverflowPolicy};
use inflect_core::{AudioLevel, AudioSource, InflectError, Result, SAMPLE_RATE, WarmPolicy};
use std::sync::{Arc, Mutex};

const DEFAULT_CAPTURE_CAPACITY_SAMPLES: usize = SAMPLE_RATE as usize * 30;

#[derive(Debug)]
struct PushedState {
    recording: bool,
    preroll: AudioRingBuffer,
    capture: AudioRingBuffer,
    resampler: Option<StreamingResampler>,
    scratch: Vec<f32>,
}

#[derive(Debug)]
struct PushedShared {
    level: LevelMeter,
    state: Mutex<PushedState>,
}

#[derive(Debug, Clone)]
pub struct PushedAudioHandle {
    shared: Arc<PushedShared>,
}

impl PushedAudioHandle {
    pub fn push_pcm(&self, samples: &[f32], sample_rate: u32, channels: u16) -> Result<()> {
        if sample_rate == 0 {
            return Err(InflectError::Audio(
                "sample rate must be greater than 0".to_owned(),
            ));
        }
        if channels == 0 {
            return Err(InflectError::Audio(
                "channel count must be at least 1".to_owned(),
            ));
        }
        if !samples.len().is_multiple_of(usize::from(channels)) {
            return Err(InflectError::Audio(format!(
                "interleaved sample count {} is not divisible by {} channel(s)",
                samples.len(),
                channels
            )));
        }
        if samples.is_empty() {
            return Ok(());
        }

        let mut state = self
            .shared
            .state
            .lock()
            .map_err(|_| InflectError::Audio("pushed audio state lock poisoned".to_owned()))?;

        if !state.recording && state.preroll.capacity() == 0 {
            return Ok(());
        }

        let needs_new_resampler = match &state.resampler {
            Some(r) => r.input_rate() != sample_rate || r.channels() != channels,
            None => true,
        };
        if needs_new_resampler {
            state.resampler = Some(StreamingResampler::new(sample_rate, channels)?);
        }

        let mut scratch = std::mem::take(&mut state.scratch);
        scratch.clear();
        let process_result = match state.resampler.as_mut() {
            Some(resampler) => resampler.process(samples, &mut scratch),
            None => Ok(0),
        };
        let result = match process_result {
            Ok(_) => {
                if !scratch.is_empty() {
                    self.shared.level.measure(&scratch);
                    if state.recording {
                        state.capture.push(&scratch)?;
                    } else {
                        state.preroll.push(&scratch)?;
                    }
                }
                Ok(())
            }
            Err(err) => Err(err),
        };
        state.scratch = scratch;
        result
    }
}

#[derive(Debug)]
pub struct PushedAudioSource {
    shared: Arc<PushedShared>,
}

impl Default for PushedAudioSource {
    fn default() -> Self {
        Self::new()
    }
}

impl PushedAudioSource {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_CAPTURE_CAPACITY_SAMPLES, 0)
    }

    pub fn with_warm_policy(policy: WarmPolicy) -> Self {
        Self::with_capacity(DEFAULT_CAPTURE_CAPACITY_SAMPLES, policy.preroll_ms)
    }

    pub fn with_capacity(capture_capacity_samples: usize, preroll_ms: u32) -> Self {
        let preroll_samples = ((u64::from(preroll_ms) * u64::from(SAMPLE_RATE)) / 1_000) as usize;
        let state = PushedState {
            recording: false,
            preroll: AudioRingBuffer::with_policy(preroll_samples, OverflowPolicy::DropOldest),
            capture: AudioRingBuffer::with_policy(
                capture_capacity_samples,
                OverflowPolicy::DropNewest,
            ),
            resampler: None,
            scratch: Vec::new(),
        };
        Self {
            shared: Arc::new(PushedShared {
                level: LevelMeter::new(),
                state: Mutex::new(state),
            }),
        }
    }

    pub fn handle(&self) -> PushedAudioHandle {
        PushedAudioHandle {
            shared: Arc::clone(&self.shared),
        }
    }

    pub fn push_pcm(&mut self, samples: &[f32], sample_rate: u32, channels: u16) -> Result<()> {
        self.handle().push_pcm(samples, sample_rate, channels)
    }

    pub fn dropped_samples(&self) -> u64 {
        self.shared
            .state
            .lock()
            .map(|state| state.capture.dropped())
            .unwrap_or(0)
    }
}

impl AudioSource for PushedAudioSource {
    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        let mut state = self
            .shared
            .state
            .lock()
            .map_err(|_| InflectError::Audio("pushed audio state lock poisoned".to_owned()))?;
        state.capture.clear();
        state.recording = true;
        if !state.preroll.is_empty() {
            let mut preroll_samples = Vec::with_capacity(state.preroll.len());
            state.preroll.drain(&mut preroll_samples)?;
            state.capture.push(&preroll_samples)?;
        }
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        let mut state = self
            .shared
            .state
            .lock()
            .map_err(|_| InflectError::Audio("pushed audio state lock poisoned".to_owned()))?;
        if !state.recording {
            return Ok(0);
        }
        state.capture.drain(out)
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        let mut state = self
            .shared
            .state
            .lock()
            .map_err(|_| InflectError::Audio("pushed audio state lock poisoned".to_owned()))?;
        if !state.recording {
            return Ok(Vec::new());
        }
        state.recording = false;

        let mut tail = Vec::new();
        if let Some(resampler) = state.resampler.as_mut() {
            resampler.flush(&mut tail);
        }
        if !tail.is_empty() {
            state.capture.push(&tail)?;
        }

        let mut remainder = Vec::with_capacity(state.capture.len());
        state.capture.drain(&mut remainder)?;
        self.shared.level.reset();
        Ok(remainder)
    }

    fn level(&self) -> AudioLevel {
        self.shared.level.current()
    }
}
