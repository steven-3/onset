//! Raises soft speech before a decode. A recognizer hears no difference between an ordinary
//! voice and one 30 dB softer, but far below that it begins to lose words. Beside loud speech it
//! loses soft words sooner: Whisper the end of a sentence 20 dB softer than its beginning, Cohere
//! a single short word. Voice and room are raised together, so nothing stands out that did not
//! before. Speech as loud as most people talk passes nearly unchanged.

use crate::vad::{FRAME_SAMPLES, frame_rms};
use std::borrow::Cow;

/// Under this RMS (-40 dBFS) a recording is soft.
const SOFT: f32 = 0.01;
/// What a soft recording is raised to (-26 dBFS), an ordinary voice.
const ORDINARY: f32 = 0.05;
const MOST_GAIN: f32 = 100.0;

/// What a soft stretch beside louder speech is raised to (-30 dBFS), and the most by which.
const STRETCH: f32 = 0.03;
const MOST_STRETCH_GAIN: f32 = 32.0;
/// A stretch is what lies within 140 ms, so one soft word right after a loud one is raised too.
const REACH_FRAMES: usize = 7;
/// A stretch this much over the quietest moments holds speech.
const OVER_QUIET: f32 = 2.5;
/// A pause is raised less than the words beside it.
const MOST_PAUSE_GAIN: f32 = 3.0;
/// The gain moves over 200 ms, not in steps.
const EASE_FRAMES: usize = 5;

/// A soft recording as loud as an ordinary one.
pub fn raise_soft_recording(samples: &[f32]) -> Cow<'_, [f32]> {
    let loud = exceeded_by_a_twentieth(&mut frames(samples));
    if loud <= 0.0 || loud >= SOFT {
        return Cow::Borrowed(samples);
    }
    let gain = (ORDINARY / loud).min(MOST_GAIN);
    samples
        .iter()
        .map(|s| (s * gain).clamp(-1.0, 1.0))
        .collect()
}

/// The soft stretches of a recording nearly as loud as the rest.
pub fn raise_soft_stretches(samples: &[f32]) -> Cow<'_, [f32]> {
    let frames = frames(samples);
    let mut sorted = frames.clone();
    sorted.sort_by(f32::total_cmp);
    let Some(&quiet) = sorted.get(sorted.len() / 20) else {
        return Cow::Borrowed(samples);
    };
    let around = |values: &[f32], i: usize, reach: usize| {
        values[i.saturating_sub(reach)..(i + reach + 1).min(values.len())].to_vec()
    };

    // `None` where nobody speaks.
    let wanted: Vec<Option<f32>> = (0..frames.len())
        .map(|i| {
            let near = exceeded_by_a_twentieth(&mut around(&frames, i, REACH_FRAMES));
            (near > quiet * OVER_QUIET).then(|| (STRETCH / near).clamp(1.0, MOST_STRETCH_GAIN))
        })
        .collect();
    if wanted.iter().flatten().all(|gain| *gain == 1.0) {
        return Cow::Borrowed(samples);
    }
    let mut last = wanted.iter().flatten().next().copied().unwrap_or(1.0);
    let gains: Vec<f32> = wanted
        .into_iter()
        .map(|gain| {
            last = gain.unwrap_or(last);
            gain.unwrap_or(last.min(MOST_PAUSE_GAIN)).ln()
        })
        .collect();
    let eased: Vec<f32> = (0..gains.len())
        .map(|i| {
            let near = around(&gains, i, EASE_FRAMES);
            (near.iter().sum::<f32>() / near.len() as f32).exp()
        })
        .collect();

    let mut raised = Vec::with_capacity(samples.len());
    for (i, frame) in samples.chunks(FRAME_SAMPLES).enumerate() {
        let next = eased.get(i + 1).copied().unwrap_or(eased[i]);
        raised.extend(frame.iter().enumerate().map(|(n, sample)| {
            let gain = eased[i] + (next - eased[i]) * n as f32 / FRAME_SAMPLES as f32;
            (sample * gain).clamp(-1.0, 1.0)
        }));
    }
    Cow::Owned(raised)
}

fn frames(samples: &[f32]) -> Vec<f32> {
    samples.chunks(FRAME_SAMPLES).map(frame_rms).collect()
}

/// The loudness that one frame in twenty exceeds, so a click is not taken for speech.
fn exceeded_by_a_twentieth(frames: &mut [f32]) -> f32 {
    frames.sort_by(f32::total_cmp);
    let index = (frames.len() * 19 / 20).min(frames.len().saturating_sub(1));
    frames.get(index).copied().unwrap_or(0.0)
}

/// `samples` as the recognizer should hear them.
pub fn raise_soft_speech(samples: &[f32]) -> Cow<'_, [f32]> {
    match raise_soft_recording(samples) {
        Cow::Borrowed(samples) => raise_soft_stretches(samples),
        Cow::Owned(raised) => Cow::Owned(raise_soft_stretches(&raised).into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: usize, rms: f32) -> Vec<f32> {
        (0..ms * 16)
            .map(|i| {
                rms * 2f32.sqrt() * (std::f32::consts::TAU * 440.0 * i as f32 / 16_000.0).sin()
            })
            .collect()
    }

    #[test]
    fn a_soft_recording_is_raised_and_an_ordinary_one_is_left_alone() {
        for rms in [0.012, 0.05, 0.3] {
            let ordinary = tone(800, rms);
            assert!(matches!(raise_soft_recording(&ordinary), Cow::Borrowed(_)));
        }
        let raised = raise_soft_recording(&tone(800, 0.000_8)).into_owned();
        assert!((frame_rms(&raised) - 0.05).abs() < 0.001);
        for nothing in [vec![], vec![0.0; 4_000]] {
            assert_eq!(raise_soft_recording(&nothing).as_ref(), nothing);
        }
    }

    #[test]
    fn a_click_does_not_keep_a_soft_recording_soft() {
        let mut soft = tone(2_000, 0.001);
        soft[8_000..8_032].fill(0.8);
        assert!(frame_rms(&raise_soft_recording(&soft)[16_000..]) > 0.03);
    }

    #[test]
    fn a_soft_ending_comes_near_the_beginning_and_the_beginning_stays() {
        let said = [
            tone(1_500, 0.05),
            vec![0.0; 1_600],
            tone(1_000, 0.001_6),
            vec![0.0; 1_600],
        ]
        .concat();
        let raised = raise_soft_stretches(&said);
        assert_eq!(raised.len(), said.len());
        assert_eq!(raised[..16_000], said[..16_000]);
        let ending = frame_rms(&raised[32_000..38_000]);
        assert!((0.02..0.04).contains(&ending), "{ending}");
    }

    #[test]
    fn a_short_soft_word_right_after_loud_speech_is_raised() {
        let said = [
            tone(1_000, 0.05),
            vec![0.0; 1_600],
            tone(300, 0.002),
            vec![0.0; 6_400],
        ]
        .concat();
        let word = frame_rms(&raise_soft_speech(&said)[20_000..22_000]);
        assert!(word > 0.015, "{word}");
    }

    #[test]
    fn a_recording_without_soft_stretches_is_left_alone() {
        let said = [tone(700, 0.05), vec![0.0; 4_800], tone(700, 0.04)].concat();
        assert!(matches!(raise_soft_stretches(&said), Cow::Borrowed(_)));
        assert!(matches!(raise_soft_stretches(&[]), Cow::Borrowed(_)));
    }
}
