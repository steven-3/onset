//! Tells the voice of whoever dictates from the voices around them.
//!
//! Something else hears who speaks when: the [`Turn`]s. This decides which of the voices is the
//! user's and which sound the recognizer should not hear. Nobody sets anything up and nothing
//! about a voice is kept: the user is the one nearest to the microphone, so the loudest, and
//! somebody across the room or on a screen is far softer.
//!
//! A word of the user is never to be lost for this, so every doubt keeps the sound:
//! * One voice alone is the user, however soft.
//! * Two people about as loud both sit at the microphone and take turns. Both stay.
//! * Where the user speaks too, all sound stays. The recognizer follows the louder voice by
//!   itself.
//! * Sound as loud as the user stays, whoever it is said to be.

use crate::voice::VOICE_FRAME_SAMPLES;
use std::borrow::Cow;
use std::ops::Range;

/// One voice, from when it starts to when it pauses, in samples. Turns of several voices overlap
/// when they speak at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    pub voice: u32,
    pub start: usize,
    pub end: usize,
}

/// How much softer than the user somebody is who does not sit at the microphone, as a ratio of
/// power (8 dB). At twice the distance a voice is 6 dB softer.
const FAR: f32 = 0.158;
/// Sound this close to the loudness of the user stays, whoever it is said to be (5 dB).
const NEAR: f32 = 0.316;
/// `NEAR` compares this many frames, about a syllable, with the user.
const SYLLABLE_FRAMES: usize = 15;
/// Whoever spoke less than this long is not taken for the user: a cough, a door.
const LEAST_USER_FRAMES: usize = 60;
/// A voice heard by itself for less than this cannot be judged, and stays.
const LEAST_OTHER_FRAMES: usize = 30;
/// Kept before and after every word of the user, for its soft beginning and end.
const PAD_FRAMES: usize = 20;
/// The echo of another voice, left out with it.
const ECHO_FRAMES: usize = 20;
/// Sound fades out and in over this long, so that no click remains.
const FADE_SAMPLES: usize = VOICE_FRAME_SAMPLES;

/// The parts of `sound` in which only people other than the user speak, in order.
pub fn others(sound: &[f32], turns: &[Turn]) -> Vec<Range<usize>> {
    let mut voices: Vec<u32> = turns.iter().map(|turn| turn.voice).collect();
    voices.sort_unstable();
    voices.dedup();
    let power: Vec<f32> = sound
        .as_chunks::<VOICE_FRAME_SAMPLES>()
        .0
        .iter()
        .map(|frame| power(frame))
        .collect();
    if voices.len() < 2 || power.is_empty() {
        return Vec::new();
    }

    let speaks: Vec<Vec<bool>> = voices
        .iter()
        .map(|voice| {
            let mut frames = vec![false; power.len()];
            for turn in turns.iter().filter(|turn| turn.voice == *voice) {
                let end = turn.end.div_ceil(VOICE_FRAME_SAMPLES).min(power.len());
                let start = (turn.start / VOICE_FRAME_SAMPLES).min(end);
                frames[start..end].fill(true);
            }
            frames
        })
        .collect();
    let alone: Vec<Vec<usize>> = (0..voices.len())
        .map(|v| {
            (0..power.len())
                .filter(|&i| speaks[v][i] && speaks.iter().filter(|other| other[i]).count() == 1)
                .collect()
        })
        .collect();
    let loudness = |v: usize| {
        let frames = if alone[v].len() >= LEAST_OTHER_FRAMES {
            alone[v].clone()
        } else {
            // Never by itself. No softer than this, then.
            (0..power.len()).filter(|&i| speaks[v][i]).collect()
        };
        loud_half(frames.into_iter().map(|i| power[i]).collect())
    };
    let user = (0..voices.len())
        .filter(|&v| count(&speaks[v]) >= LEAST_USER_FRAMES)
        .map(|v| (loudness(v), v))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let Some((user_power, user)) = user else {
        return Vec::new();
    };

    let mut keep = widened(&speaks[user], PAD_FRAMES);
    let mut leave = vec![false; power.len()];
    for v in (0..voices.len()).filter(|&v| v != user) {
        let far = alone[v].len() >= LEAST_OTHER_FRAMES && loudness(v) <= user_power * FAR;
        let (into, by) = if far {
            (&mut leave, ECHO_FRAMES)
        } else {
            (&mut keep, PAD_FRAMES)
        };
        for (all, one) in into.iter_mut().zip(widened(&speaks[v], by)) {
            *all |= one;
        }
    }
    let near: Vec<bool> = (0..power.len())
        .map(|i| {
            let from = i.saturating_sub(SYLLABLE_FRAMES / 2);
            let around = &power[from..(i + SYLLABLE_FRAMES / 2 + 1).min(power.len())];
            around.iter().sum::<f32>() / around.len() as f32 > user_power * NEAR
        })
        .collect();
    for (keep, near) in keep.iter_mut().zip(widened(&near, SYLLABLE_FRAMES / 2)) {
        *keep |= near;
    }

    let mut found: Vec<Range<usize>> = Vec::new();
    for i in (0..power.len()).filter(|&i| leave[i] && !keep[i]) {
        let start = i * VOICE_FRAME_SAMPLES;
        let end = start + VOICE_FRAME_SAMPLES;
        match found.last_mut() {
            Some(last) if last.end == start => last.end = end,
            _ => found.push(start..end),
        }
    }
    found
}

/// `sound`, which starts at sample `start` of the recording, with silence in `parts` of the
/// recording. Its length stays, so times in it stay true.
pub fn silenced<'a>(sound: &'a [f32], start: usize, parts: &[Range<usize>]) -> Cow<'a, [f32]> {
    let end = start + sound.len();
    let mut out = Cow::Borrowed(sound);
    for part in parts {
        let (from, to) = (part.start.max(start), part.end.min(end));
        if from >= to {
            continue;
        }
        for (i, sample) in out.to_mut()[from - start..to - start]
            .iter_mut()
            .enumerate()
        {
            let inside = (from + i - part.start).min(part.end - (from + i) - 1);
            *sample *= 1.0 - (inside as f32 / FADE_SAMPLES as f32).min(1.0);
        }
    }
    out
}

fn power(frame: &[f32]) -> f32 {
    frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32
}

/// The mean of the louder half: how loud somebody is while they talk, whatever they pause.
fn loud_half(mut frames: Vec<f32>) -> f32 {
    frames.sort_by(f32::total_cmp);
    let half = &frames[frames.len() / 2..];
    half.iter().sum::<f32>() / half.len().max(1) as f32
}

fn count(frames: &[bool]) -> usize {
    frames.iter().filter(|frame| **frame).count()
}

/// `frames` with `by` more on either side of every run.
fn widened(frames: &[bool], by: usize) -> Vec<bool> {
    let mut wide = vec![false; frames.len()];
    let mut mark = |indices: &mut dyn Iterator<Item = usize>| {
        let mut left = 0;
        for i in indices {
            left = if frames[i] { by + 1 } else { left };
            wide[i] |= left > 0;
            left = left.saturating_sub(1);
        }
    };
    mark(&mut (0..frames.len()));
    mark(&mut (0..frames.len()).rev());
    wide
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    const MS: usize = crate::audio::SAMPLE_RATE as usize / 1_000;

    fn db(level: f32) -> f32 {
        10f32.powf(level / 20.0)
    }

    /// Syllables that sound at `hz`, `level` dBFS while they last.
    fn talk(ms: usize, hz: f32, level: f32) -> Vec<f32> {
        (0..ms * MS)
            .map(|i| {
                let t = i as f32 / crate::audio::SAMPLE_RATE as f32;
                let tone = |times: f32| (std::f32::consts::TAU * hz * times * t).sin();
                let on = i % (220 * MS) < 180 * MS;
                let sound = 0.8 * tone(1.0) + 0.6 * tone(3.0);
                f32::from(u8::from(on)) * db(level) * 2f32.sqrt() * sound
            })
            .collect()
    }

    fn silence(ms: usize) -> Vec<f32> {
        vec![0.0; ms * MS]
    }

    fn turn(voice: u32, start: usize, end: usize) -> Turn {
        Turn {
            voice,
            start: start * MS,
            end: end * MS,
        }
    }

    /// The user from 0 to 2 s and from 4.5 to 6.5 s, and `other` between 2.5 and 4 s.
    fn between(other: Vec<f32>) -> (Vec<f32>, [Turn; 3]) {
        let sound = [
            talk(2_000, 120.0, -26.0),
            silence(500),
            other,
            silence(500),
            talk(2_000, 120.0, -26.0),
        ]
        .concat();
        let turns = [
            turn(1, 0, 2_000),
            turn(2, 2_500, 4_000),
            turn(1, 4_500, 6_500),
        ];
        (sound, turns)
    }

    fn near(sample: usize, ms: usize) -> bool {
        sample.abs_diff(ms * MS) <= 30 * MS
    }

    #[test]
    fn a_voice_across_the_room_is_left_out_with_its_echo() {
        let (sound, turns) = between(talk(1_500, 210.0, -40.0));
        let found = others(&sound, &turns);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            near(found[0].start, 2_300) && near(found[0].end, 4_200),
            "{found:?}"
        );
    }

    #[test]
    fn it_does_not_matter_who_speaks_first() {
        let sound = [
            talk(1_500, 210.0, -40.0),
            silence(500),
            talk(2_000, 120.0, -26.0),
        ]
        .concat();
        let found = others(&sound, &[turn(1, 0, 1_500), turn(2, 2_000, 4_000)]);
        assert_eq!(found.len(), 1);
        assert!(
            found[0].start == 0 && near(found[0].end, 1_700),
            "{found:?}"
        );
    }

    #[test]
    fn two_people_at_the_microphone_both_stay() {
        for level in [-20.0, -26.0, -32.0] {
            let (sound, turns) = between(talk(1_500, 210.0, level));
            assert_eq!(others(&sound, &turns), [], "{level} dBFS");
        }
    }

    #[test]
    fn one_voice_stays_however_soft_it_becomes() {
        let (sound, mut turns) = between(talk(1_500, 120.0, -55.0));
        turns[1].voice = 1;
        assert_eq!(others(&sound, &turns), []);
        assert_eq!(others(&sound, &[]), []);
        assert_eq!(others(&[], &turns), []);
    }

    #[test]
    fn a_moment_of_another_voice_stays() {
        let (sound, mut turns) = between(talk(1_500, 210.0, -40.0));
        turns[1].end = turns[1].start + 250 * MS;
        assert_eq!(others(&sound, &turns), []);
    }

    #[test]
    fn everything_stays_where_the_user_speaks_too() {
        let (sound, turns) = between(talk(1_500, 210.0, -40.0));
        let said = [turns[0], turns[1], turn(1, 3_000, 3_300), turns[2]];
        let found = others(&sound, &said);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            near(found[0].end, 2_800) && near(found[1].start, 3_500),
            "{found:?}"
        );
    }

    #[test]
    fn a_word_as_loud_as_the_user_stays_whoever_is_said_to_speak() {
        let sound = [
            talk(2_000, 120.0, -26.0),
            silence(500),
            talk(2_400, 210.0, -42.0),
            talk(200, 120.0, -27.0),
            talk(2_400, 210.0, -42.0),
        ]
        .concat();
        let found = others(&sound, &[turn(1, 0, 2_000), turn(2, 2_500, 7_500)]);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            found[0].end <= 4_900 * MS && found[1].start >= 5_080 * MS,
            "{found:?}"
        );
    }

    #[test]
    fn silence_takes_the_place_of_others_and_nothing_else_changes() {
        let sound = vec![0.5; 1_000 * MS];
        let start = 5_000 * MS;
        let part = start + 200 * MS..start + 600 * MS;
        let quiet = silenced(&sound, start, std::slice::from_ref(&part));
        assert_eq!(quiet.len(), sound.len());
        assert_eq!(quiet[..200 * MS], sound[..200 * MS]);
        assert_eq!(quiet[600 * MS..], sound[600 * MS..]);
        assert!(quiet[210 * MS..590 * MS].iter().all(|s| *s == 0.0));
        let step = |w: &[f32]| (w[1] - w[0]).abs();
        assert!(quiet.windows(2).map(step).fold(0.0, f32::max) < 0.01);
        for elsewhere in [vec![], vec![0..start], vec![start + 1_000 * MS..start * 2]] {
            assert!(matches!(
                silenced(&sound, start, &elsewhere),
                Cow::Borrowed(_)
            ));
        }
        // What lies half outside is silenced up to the edge.
        let quiet = silenced(&sound, start, &[start - 100 * MS..start + 50 * MS]);
        assert!(quiet[0] == 0.0 && quiet[50 * MS] == 0.5);
    }
}
