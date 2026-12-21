use inflect_core::{Result, SAMPLE_RATE};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VadConfig {
    pub frame_ms: u32,
    pub min_speech_rms: f32,
    pub max_noise_floor_rms: f32,
    pub snr_ratio: f32,
    pub min_speech_ms: u32,
    pub leading_pad_ms: u32,
    pub trailing_pad_ms: u32,
    pub min_pause_ms: u32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            frame_ms: 10,
            min_speech_rms: 0.008,
            max_noise_floor_rms: 0.015,
            snr_ratio: 2.5,
            min_speech_ms: 40,
            leading_pad_ms: 200,
            trailing_pad_ms: 250,
            min_pause_ms: 450,
        }
    }
}

impl VadConfig {
    fn frame_samples(&self) -> usize {
        ((u64::from(self.frame_ms.max(1)) * u64::from(SAMPLE_RATE)) / 1_000).max(1) as usize
    }

    fn min_speech_frames(&self) -> usize {
        let frame_ms = self.frame_ms.max(1);
        self.min_speech_ms.div_ceil(frame_ms).max(1) as usize
    }

    fn min_pause_frames(&self) -> usize {
        let frame_ms = self.frame_ms.max(1);
        self.min_pause_ms.div_ceil(frame_ms).max(1) as usize
    }

    /// Samples between the position a `PauseBoundary` reports and the end of the frame that
    /// confirmed the pause.
    pub fn pause_settle_samples(&self) -> usize {
        (self.min_pause_frames() * self.frame_samples()).saturating_sub(self.trailing_pad_samples())
    }

    fn leading_pad_samples(&self) -> usize {
        ((u64::from(self.leading_pad_ms) * u64::from(SAMPLE_RATE)) / 1_000) as usize
    }

    fn trailing_pad_samples(&self) -> usize {
        ((u64::from(self.trailing_pad_ms) * u64::from(SAMPLE_RATE)) / 1_000) as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadEvent {
    SpeechStart { sample_index: usize },
    PauseBoundary { sample_index: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VadPhase {
    Silence {
        speech_run: usize,
    },
    Speech {
        last_speech_sample: usize,
        silence_run: usize,
    },
}

#[derive(Debug, Clone)]
pub struct VoiceActivityDetector {
    config: VadConfig,
    phase: VadPhase,
    noise_floor: f32,
    processed_samples: usize,
    pending: Vec<f32>,
}

impl Default for VoiceActivityDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceActivityDetector {
    pub fn new() -> Self {
        Self::with_config(VadConfig::default())
    }

    pub fn with_config(config: VadConfig) -> Self {
        Self {
            config,
            phase: VadPhase::Silence { speech_run: 0 },
            noise_floor: 0.001,
            processed_samples: 0,
            pending: Vec::new(),
        }
    }

    pub fn config(&self) -> &VadConfig {
        &self.config
    }

    pub fn reset(&mut self) {
        self.phase = VadPhase::Silence { speech_run: 0 };
        self.noise_floor = 0.001;
        self.processed_samples = 0;
        self.pending.clear();
    }

    pub fn is_speech(&mut self, samples: &[f32]) -> Result<bool> {
        if samples.is_empty() {
            return Ok(false);
        }
        let mut saw_speech = matches!(self.phase, VadPhase::Speech { .. });
        let events = self.process_chunk(samples);
        if events
            .iter()
            .any(|ev| matches!(ev, VadEvent::SpeechStart { .. }))
        {
            saw_speech = true;
        }
        if matches!(self.phase, VadPhase::Speech { .. }) {
            saw_speech = true;
        }
        Ok(saw_speech)
    }

    pub fn process_chunk(&mut self, samples: &[f32]) -> Vec<VadEvent> {
        if samples.is_empty() {
            return Vec::new();
        }
        self.pending.extend_from_slice(samples);
        let frame_len = self.config.frame_samples();
        let min_speech_frames = self.config.min_speech_frames();
        let min_pause_frames = self.config.min_pause_frames();
        let leading_pad = self.config.leading_pad_samples();
        let trailing_pad = self.config.trailing_pad_samples();

        let mut events = Vec::new();
        let mut offset = 0;

        while offset + frame_len <= self.pending.len() {
            let frame = &self.pending[offset..offset + frame_len];
            let rms = frame_ac_rms(frame);
            let frame_end = self.processed_samples + frame_len;
            let threshold = self
                .config
                .min_speech_rms
                .max(self.noise_floor * self.config.snr_ratio);
            let is_active = rms >= threshold;

            match self.phase {
                VadPhase::Silence { speech_run } => {
                    if is_active {
                        let next_run = speech_run + 1;
                        if next_run >= min_speech_frames {
                            let speech_start = frame_end.saturating_sub(next_run * frame_len);
                            let padded_start = speech_start.saturating_sub(leading_pad);
                            self.phase = VadPhase::Speech {
                                last_speech_sample: frame_end,
                                silence_run: 0,
                            };
                            events.push(VadEvent::SpeechStart {
                                sample_index: padded_start,
                            });
                        } else {
                            self.phase = VadPhase::Silence {
                                speech_run: next_run,
                            };
                        }
                    } else {
                        self.update_noise_floor(rms);
                        self.phase = VadPhase::Silence { speech_run: 0 };
                    }
                }
                VadPhase::Speech {
                    last_speech_sample,
                    silence_run,
                } => {
                    if is_active {
                        self.phase = VadPhase::Speech {
                            last_speech_sample: frame_end,
                            silence_run: 0,
                        };
                    } else {
                        let next_silence = silence_run + 1;
                        if next_silence >= min_pause_frames {
                            let pause_pos = (last_speech_sample + trailing_pad).min(frame_end);
                            self.phase = VadPhase::Silence { speech_run: 0 };
                            events.push(VadEvent::PauseBoundary {
                                sample_index: pause_pos,
                            });
                        } else {
                            self.phase = VadPhase::Speech {
                                last_speech_sample,
                                silence_run: next_silence,
                            };
                        }
                    }
                }
            }

            self.processed_samples = frame_end;
            offset += frame_len;
        }

        if offset > 0 {
            let remaining = self.pending.len() - offset;
            self.pending.copy_within(offset.., 0);
            self.pending.truncate(remaining);
        }

        events
    }

    pub fn speech_bounds(&self, samples: &[f32]) -> Option<Range<usize>> {
        let segments = self.speech_segments(samples);
        let first = segments.first()?;
        let last = segments.last()?;
        Some(first.start..last.end)
    }

    pub fn trim_silence<'a>(&self, samples: &'a [f32]) -> &'a [f32] {
        match self.speech_bounds(samples) {
            Some(range) => &samples[range],
            None => &samples[..0],
        }
    }

    pub fn speech_segments(&self, samples: &[f32]) -> Vec<Range<usize>> {
        self.analyze_batch(samples).0
    }

    pub fn find_pause_boundaries(&self, samples: &[f32]) -> Vec<usize> {
        self.analyze_batch(samples).1
    }

    fn update_noise_floor(&mut self, rms: f32) {
        let alpha = if rms < self.noise_floor { 0.15 } else { 0.02 };
        let updated = self.noise_floor + alpha * (rms - self.noise_floor);
        self.noise_floor = updated.clamp(0.0, self.config.max_noise_floor_rms);
    }

    fn analyze_batch(&self, samples: &[f32]) -> (Vec<Range<usize>>, Vec<usize>) {
        if samples.is_empty() {
            return (Vec::new(), Vec::new());
        }

        let frame_len = self.config.frame_samples();
        let mut frame_rms = Vec::with_capacity(samples.len().div_ceil(frame_len));
        for chunk in samples.chunks(frame_len) {
            frame_rms.push(frame_ac_rms(chunk));
        }

        let mut sorted = frame_rms.clone();
        sorted.sort_by(f32::total_cmp);
        let p10_idx = sorted.len() / 10;
        let noise_floor = sorted[p10_idx].min(self.config.max_noise_floor_rms);
        let threshold = self
            .config
            .min_speech_rms
            .max(noise_floor * self.config.snr_ratio);

        let min_speech_frames = self.config.min_speech_frames();
        let min_pause_frames = self.config.min_pause_frames();
        let leading_pad = self.config.leading_pad_samples();
        let trailing_pad = self.config.trailing_pad_samples();

        let mut raw_segments: Vec<Range<usize>> = Vec::new();
        let mut pauses: Vec<usize> = Vec::new();
        let mut in_speech = false;
        let mut speech_run = 0usize;
        let mut silence_run = 0usize;
        let mut seg_start_frame = 0usize;
        let mut last_speech_frame = 0usize;

        for (idx, &rms) in frame_rms.iter().enumerate() {
            let active = rms >= threshold;
            if !in_speech {
                if active {
                    speech_run += 1;
                    if speech_run >= min_speech_frames {
                        in_speech = true;
                        seg_start_frame = idx + 1 - speech_run;
                        last_speech_frame = idx;
                        silence_run = 0;
                    }
                } else {
                    speech_run = 0;
                }
            } else if active {
                last_speech_frame = idx;
                silence_run = 0;
            } else {
                silence_run += 1;
                if silence_run >= min_pause_frames {
                    let start = (seg_start_frame * frame_len).saturating_sub(leading_pad);
                    let raw_end = ((last_speech_frame + 1) * frame_len).min(samples.len());
                    let frame_end = ((idx + 1) * frame_len).min(samples.len());
                    let end = (raw_end + trailing_pad).min(frame_end);
                    raw_segments.push(start..end);
                    pauses.push(end);
                    in_speech = false;
                    speech_run = 0;
                    silence_run = 0;
                }
            }
        }

        if in_speech {
            let start = (seg_start_frame * frame_len).saturating_sub(leading_pad);
            let raw_end = ((last_speech_frame + 1) * frame_len).min(samples.len());
            let end = (raw_end + trailing_pad).min(samples.len());
            raw_segments.push(start..end);
        }

        let merged = merge_overlapping(raw_segments);
        (merged, pauses)
    }
}

fn merge_overlapping(ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
            continue;
        }
        merged.push(range);
    }
    merged
}

fn frame_ac_rms(frame: &[f32]) -> f32 {
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for &sample in frame {
        if sample.is_finite() {
            sum += f64::from(sample);
            count += 1;
        }
    }
    if count == 0 {
        return 0.0;
    }
    let mean = sum / count as f64;
    let mut var_sum = 0.0f64;
    for &sample in frame {
        if sample.is_finite() {
            let diff = f64::from(sample) - mean;
            var_sum += diff * diff;
        }
    }
    (var_sum / count as f64).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::SAMPLE_RATE;
    use std::f32::consts::PI;

    fn ms_to_samples(ms: usize) -> usize {
        ms * SAMPLE_RATE as usize / 1_000
    }

    fn tone(ms: usize, freq_hz: f32, amp: f32) -> Vec<f32> {
        let len = ms_to_samples(ms);
        (0..len)
            .map(|i| amp * (2.0 * PI * freq_hz * i as f32 / SAMPLE_RATE as f32).sin())
            .collect()
    }

    fn silence(ms: usize) -> Vec<f32> {
        vec![0.0; ms_to_samples(ms)]
    }

    #[test]
    fn pure_silence_and_dc_offset_are_not_speech() {
        let mut vad = VoiceActivityDetector::new();
        let silent = silence(1_000);
        assert!(!vad.is_speech(&silent).expect("is_speech"));
        assert!(vad.trim_silence(&silent).is_empty());
        assert!(vad.find_pause_boundaries(&silent).is_empty());

        let dc_only = vec![0.08f32; ms_to_samples(1_000)];
        vad.reset();
        assert!(!vad.is_speech(&dc_only).expect("dc offset is not speech"));
        assert!(vad.trim_silence(&dc_only).is_empty());
    }

    #[test]
    fn all_speech_clip_without_silence_is_preserved() {
        let mut vad = VoiceActivityDetector::new();
        let speech = tone(1_000, 300.0, 0.25);
        assert!(vad.is_speech(&speech).expect("is_speech"));
        let trimmed = vad.trim_silence(&speech);
        assert_eq!(trimmed.len(), speech.len());
    }

    #[test]
    fn silence_trimming_preserves_quiet_first_syllable_and_soft_tail() {
        let lead_silence = silence(1_000);
        let quiet_onset = tone(100, 1_800.0, 0.005);
        let loud_body = tone(400, 260.0, 0.20);
        let quiet_tail = tone(100, 2_200.0, 0.005);
        let trail_silence = silence(1_000);

        let onset_start = lead_silence.len();
        let tail_end = onset_start + quiet_onset.len() + loud_body.len() + quiet_tail.len();

        let mut clip = Vec::new();
        clip.extend_from_slice(&lead_silence);
        clip.extend_from_slice(&quiet_onset);
        clip.extend_from_slice(&loud_body);
        clip.extend_from_slice(&quiet_tail);
        clip.extend_from_slice(&trail_silence);

        let vad = VoiceActivityDetector::new();
        let bounds = vad.speech_bounds(&clip).expect("should detect speech");

        assert!(
            bounds.start <= onset_start,
            "trimming ate quiet first syllable: bounds.start={} > onset_start={}",
            bounds.start,
            onset_start
        );
        assert!(
            bounds.end >= tail_end,
            "trimming ate quiet trailing consonant: bounds.end={} < tail_end={}",
            bounds.end,
            tail_end
        );
        assert!(
            bounds.start >= ms_to_samples(600),
            "did not trim leading silence: bounds.start={}",
            bounds.start
        );
        assert!(
            clip.len() - bounds.end >= ms_to_samples(600),
            "did not trim trailing silence: remaining={}",
            clip.len() - bounds.end
        );
    }

    #[test]
    fn brief_transient_click_is_ignored() {
        let mut clip = silence(500);
        clip.extend(tone(2, 1_000.0, 0.5));
        clip.extend(silence(500));

        let mut vad = VoiceActivityDetector::new();
        assert!(
            !vad.is_speech(&clip).expect("is_speech"),
            "2ms click should not trigger speech"
        );
        assert!(vad.speech_bounds(&clip).is_none());
    }

    #[test]
    fn marks_pause_boundary_between_phrases_but_not_on_short_intra_word_gap() {
        let mut clip = Vec::new();
        clip.extend(silence(200));
        clip.extend(tone(300, 220.0, 0.18));
        clip.extend(silence(80));
        clip.extend(tone(300, 260.0, 0.18));
        let phrase1_end = clip.len();
        clip.extend(silence(700));
        let phrase2_start = clip.len();
        clip.extend(tone(400, 300.0, 0.18));
        clip.extend(silence(700));

        let vad = VoiceActivityDetector::new();
        let pauses = vad.find_pause_boundaries(&clip);
        assert_eq!(
            pauses.len(),
            2,
            "expected pause after phrase 1 and phrase 2, got {pauses:?}"
        );
        assert!(
            pauses[0] >= phrase1_end && pauses[0] <= phrase2_start,
            "first pause {} should lie in gap {}..{}",
            pauses[0],
            phrase1_end,
            phrase2_start
        );

        let segments = vad.speech_segments(&clip);
        assert_eq!(
            segments.len(),
            2,
            "expected 2 speech segments, got {segments:?}"
        );

        let mut streaming = VoiceActivityDetector::new();
        let mut events = Vec::new();
        for chunk in clip.chunks(160) {
            events.extend(streaming.process_chunk(chunk));
        }
        let streaming_pauses: Vec<usize> = events
            .iter()
            .filter_map(|ev| match *ev {
                VadEvent::PauseBoundary { sample_index } => Some(sample_index),
                VadEvent::SpeechStart { .. } => None,
            })
            .collect();
        assert_eq!(
            streaming_pauses.len(),
            2,
            "streaming should emit 2 pause boundaries, got {events:?}"
        );
    }
}
