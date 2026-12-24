use inflect_core::voice::{VoiceTracker, speech_range};
use std::ops::Range;

/// Sound kept before speech that follows a pause, for its soft beginning.
const LEAD_SAMPLES: usize = 400 * 16;
/// Quiet after which a pause is left out until somebody speaks again.
const PAUSE_SAMPLES: usize = 800 * 16;
/// Sound kept around the speech of a whole recording.
const PAD_SAMPLES: usize = 300 * 16;

/// Leaves the silence before the first word and the rest of long pauses out of a recording
/// while it is made. Nothing passes before somebody spoke, and beside a voice sound stays in when
/// in doubt. What it leaves out does not depend on how the recording arrives.
#[derive(Debug, Default)]
pub struct SpeechGate {
    voice: VoiceTracker,
    heard: usize,
    passed: usize,
    open: bool,
    /// Where the first word began.
    start: Option<usize>,
}

impl SpeechGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether anybody spoke so far.
    pub fn had_speech(&self) -> bool {
        self.start.is_some()
    }

    /// The part of the recording with speech in it, and the sound kept around it. `None` when
    /// nobody spoke.
    pub fn speech(&self) -> Option<Range<usize>> {
        Some(padded(self.start?..self.voice.end()?, self.heard))
    }

    /// The longest loud sound when no voice was heard in the whole recording, and the sound kept
    /// around it. A short word can be all breath ("thanks", "stop"), so the recognizer is asked
    /// before it is lost. `None` when somebody spoke or nothing was loud.
    pub fn sound_without_a_voice(&self) -> Option<Range<usize>> {
        let sound = self.voice.loud_sound().filter(|_| !self.had_speech())?;
        Some(padded(sound, self.heard))
    }

    /// Samples since somebody last clearly talked. `None` before the first word.
    pub fn since_talk(&self) -> Option<usize> {
        self.voice.since_talk()
    }

    /// `recording` is everything recorded so far. Appends to `out` what the recognizer is to
    /// hear next.
    pub fn pass(&mut self, recording: &[f32], out: &mut Vec<f32>) {
        while self.heard < recording.len() {
            let until = (self.heard + self.voice.until_frame()).min(recording.len());
            let found = self.voice.push(&recording[self.heard..until]);
            self.heard = until;
            if let Some(speech) = found
                && !self.open
            {
                self.open = true;
                self.start.get_or_insert(speech.start);
                self.passed = self.passed.max(speech.start.saturating_sub(LEAD_SAMPLES));
            }
            if self.open {
                out.extend_from_slice(&recording[self.passed..until]);
                self.passed = until;
                self.open = self.voice.quiet().is_some_and(|q| q < PAUSE_SAMPLES);
            }
        }
    }
}

/// A whole recording without the silence around its speech, empty when nobody speaks.
pub fn trim_to_speech(recording: &[f32]) -> &[f32] {
    speech_range(recording).map_or(&[], |speech| &recording[padded(speech, recording.len())])
}

fn padded(speech: Range<usize>, recorded: usize) -> Range<usize> {
    speech.start.saturating_sub(PAD_SAMPLES)..(speech.end + PAD_SAMPLES).min(recorded)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: usize = 16;

    fn silence(ms: usize) -> Vec<f32> {
        vec![0.0; ms * MS]
    }

    /// A tone that comes and goes like syllables.
    fn talk(ms: usize, amplitude: f32) -> Vec<f32> {
        (0..ms * MS)
            .map(|i| {
                let on = i % (200 * MS) < 150 * MS;
                let turn = std::f32::consts::TAU * 300.0 * i as f32 / 16_000.0;
                if on { amplitude * turn.sin() } else { 0.0 }
            })
            .collect()
    }

    fn passed(recording: &[f32], chunk: usize) -> (Vec<f32>, SpeechGate) {
        let mut gate = SpeechGate::new();
        let mut out = Vec::new();
        for end in (0..recording.len()).step_by(chunk).skip(1) {
            gate.pass(&recording[..end], &mut out);
        }
        gate.pass(recording, &mut out);
        (out, gate)
    }

    fn loud_samples(sound: &[f32]) -> usize {
        sound.iter().filter(|s| **s != 0.0).count()
    }

    #[test]
    fn every_word_passes_however_soft_and_long_silence_does_not() {
        let recording = [
            silence(2_000),
            talk(1_000, 0.1),
            talk(600, 0.004),
            silence(5_000),
            talk(400, 0.002),
            silence(3_000),
        ]
        .concat();
        let (out, gate) = passed(&recording, 240);
        assert_eq!(loud_samples(&out), loud_samples(&recording));
        assert!(out.len() < 5_000 * MS, "{} ms", out.len() / MS);
        assert!(gate.had_speech());
        assert_eq!(
            &recording[gate.speech().unwrap()],
            trim_to_speech(&recording)
        );
        assert!(gate.since_talk().unwrap() >= 3_000 * MS);
        for chunk in [1, 160, 777, 100_000] {
            assert_eq!(passed(&recording, chunk).0, out, "in chunks of {chunk}");
        }
    }

    #[test]
    fn a_short_pause_passes_whole() {
        let recording = [talk(600, 0.1), silence(700), talk(600, 0.1)].concat();
        assert_eq!(passed(&recording, 240).0, recording);
    }

    #[test]
    fn silence_passes_nothing() {
        let (out, gate) = passed(&silence(4_000), 240);
        assert!(out.is_empty() && !gate.had_speech() && gate.since_talk().is_none());
        assert!(trim_to_speech(&silence(4_000)).is_empty());
    }

    #[test]
    fn a_whole_recording_keeps_its_soft_ending() {
        let said = [talk(1_000, 0.1), talk(600, 0.004)].concat();
        let recording = [silence(1_000), said.clone(), silence(1_000)].concat();
        let kept = trim_to_speech(&recording);
        assert_eq!(loud_samples(kept), loud_samples(&said));
        assert!(kept.len() <= said.len() + 2 * PAD_SAMPLES);
    }
}
