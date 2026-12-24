//! Tells the voice of whoever dictates from the voices around them.
//!
//! Something else hears who speaks when: the [`Turn`]s. This decides which sound the recognizer
//! should not hear. Somebody across the room or on a screen is far softer than the user, who is
//! near the microphone. But a user who speaks softly beside a loud telephone is the softer one,
//! and nothing in that one recording tells the two apart. So the user is the voice that dictated
//! alone before ([`remember`]), and somebody is left out only when the loudest voice is that one.
//! The sound for that is a few seconds, which its keeper holds in memory only.
//!
//! A word of the user is never to be lost for this, so every doubt keeps the sound:
//! * Until the user has dictated alone, and whenever the loudest voice is not known, all stays.
//! * One voice alone stays, however soft.
//! * Two people about as loud both sit at the microphone and take turns. Both stay.
//! * Where the user speaks too, all sound stays. The recognizer follows the louder voice by
//!   itself.
//! * Sound as loud as the user stays, whoever it is said to be.
//! * Somebody who turns away or walks through the room while they talk sounds softer and like
//!   the room, and can be taken for another person, also for one who is there too. So every
//!   stretch of a softer voice is heard two more times beside the user, without those
//!   differences. It stays when a syllable of it is the user's, and when it is too short to tell.

use crate::audio::SAMPLE_RATE;
use crate::voice::VOICE_FRAME_SAMPLES;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// The model in the catalog that hears who speaks when. It is fetched when the user turns
/// `Settings::own_voice` on.
pub const SPEAKER_MODEL: &str = "nemotron-3-diarization";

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
/// How loud a voice is that was heard by itself for less than this nobody knows, and it stays.
const LEAST_OTHER_FRAMES: usize = 30;
/// A stretch of a softer voice shorter than this says too little about who it is, and stays.
const LEAST_STRETCH_FRAMES: usize = 100;
/// A pause this long ends a stretch. One longer than `MOST_STRETCH_FRAMES` is cut.
const PAUSE_FRAMES: usize = 30;
const MOST_STRETCH_FRAMES: usize = 400;
/// Kept before and after every word of the user, for its soft beginning and end.
const PAD_FRAMES: usize = 20;
/// The echo of another voice, left out with it.
const ECHO_FRAMES: usize = 20;
/// Sound fades out and in over this long, so that no click remains.
const FADE_SAMPLES: usize = VOICE_FRAME_SAMPLES;
/// What is left of a part without the user in [`without`] (0.4 s).
const PAUSE_SAMPLES: usize = 40 * VOICE_FRAME_SAMPLES;
/// How much of the user's voice is remembered (6 s), and the most of it that one dictation
/// gives. One in which only somebody else spoke is then never all of it.
const KNOWN_FRAMES: usize = 600;
const KNOWN_FROM_ONE: usize = 300;
/// How much of the loudest voice is compared with it.
const USER_FRAMES: usize = 400;
/// How much of the user's voice is put into each of the [`ROOMS`].
const ROOM_FRAMES: usize = 400;
/// The most sound of one look (27 s), and the silence around everything in it.
const LOOK_FRAMES: usize = 2_700;
const GAP_FRAMES: usize = 40;
/// The power voices are compared at (-26 dBFS).
const COMPARED_POWER: f32 = 0.002_5;
/// A voice that says this share of the user's sound may be the user.
const MAY_BE_USER: f32 = 0.1;
/// At least this share of the loudest voice has to be the known one.
const IS_USER: f32 = 0.8;
/// A stretch in which the user may speak for this long, a syllable, stays.
const USERS_SYLLABLE: usize = SAMPLE_RATE as usize / 5;

/// What was heard in some sound.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Voices {
    /// The parts in which only people other than the user speak, in order.
    pub others: Vec<Range<usize>>,
    /// Some of what was said, when one voice said everything.
    pub alone: Option<Vec<f32>>,
}

/// Adds what somebody said who dictated alone to what is `known` of the user's voice.
pub fn remember(known: &mut Vec<f32>, alone: &[f32]) {
    known.extend(evened(alone));
    let most = KNOWN_FRAMES * VOICE_FRAME_SAMPLES;
    known.drain(..known.len().saturating_sub(most));
}

/// Who speaks in `sound`. `known` is what was [remembered](remember) of the user, and `settled`
/// are the parts of `sound` in which an earlier call found others. `listen` tells who speaks when
/// in a sound, or `None` when it fails, and then nothing is known.
pub fn voices(
    sound: &[f32],
    known: &[f32],
    settled: &[Range<usize>],
    mut listen: impl FnMut(&[f32]) -> Option<Vec<Turn>>,
) -> Option<Voices> {
    let turns = listen(sound)?;
    let mut voices: Vec<u32> = turns.iter().map(|turn| turn.voice).collect();
    voices.sort_unstable();
    voices.dedup();
    let frames = sound.as_chunks::<VOICE_FRAME_SAMPLES>().0;
    let power: Vec<f32> = frames.iter().map(|frame| power(frame)).collect();
    if voices.is_empty() || power.is_empty() {
        return Some(Voices::default());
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
    if voices.len() == 1 {
        let enough = alone[0].len() >= LEAST_USER_FRAMES;
        let some = alone[0].iter().take(KNOWN_FROM_ONE);
        return Some(Voices {
            others: Vec::new(),
            alone: enough.then(|| some.flat_map(|&i| frames[i]).collect()),
        });
    }
    if known.len() < KNOWN_FRAMES * VOICE_FRAME_SAMPLES {
        return Some(Voices::default());
    }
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
        return Some(Voices::default());
    };

    let is_far: Vec<bool> = (0..voices.len())
        .map(|v| {
            v != user && alone[v].len() >= LEAST_OTHER_FRAMES && loudness(v) <= user_power * FAR
        })
        .collect();
    let speaks_one = |far: bool| -> Vec<bool> {
        let one = |i: usize| (0..voices.len()).any(|v| is_far[v] == far && speaks[v][i]);
        (0..power.len()).map(one).collect()
    };
    let (far, stays) = (speaks_one(true), speaks_one(false));
    let said = alone[user].iter().take(USER_FRAMES);
    let user: Vec<f32> = said.flat_map(|&i| frames[i]).collect();
    let stretches = stretches(&far, &stays);
    let others = by_others(stretches, settled, frames, known, &user, &mut listen)?;

    let mut leave = vec![false; power.len()];
    for stretch in others {
        leave[stretch].fill(true);
    }
    // What is far and may be the user's is a word of the user like any other.
    let keep: Vec<bool> = (0..power.len())
        .map(|i| stays[i] || (far[i] && !leave[i]))
        .collect();
    let leave = widened(&leave, ECHO_FRAMES);
    let mut keep = widened(&keep, PAD_FRAMES);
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
    Some(Voices {
        others: found,
        alone: None,
    })
}

/// Where somebody of `far` speaks and nobody who `stays`, cut at pauses and into parts short
/// enough that a word in them counts. What is too short to tell who it is, is not among them.
fn stretches(far: &[bool], stays: &[bool]) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = Vec::new();
    for i in (0..far.len()).filter(|&i| far[i] && !stays[i]) {
        match all.last_mut() {
            Some(last) if i - last.end < PAUSE_FRAMES && !stays[last.end..i].contains(&true) => {
                last.end = i + 1;
            }
            _ => all.push(i..i + 1),
        }
    }
    all.into_iter()
        .filter(|stretch| stretch.len() >= LEAST_STRETCH_FRAMES)
        .flat_map(|stretch| {
            let parts = stretch.len().div_ceil(MOST_STRETCH_FRAMES);
            let at = move |part: usize| stretch.start + stretch.len() * part / parts;
            (0..parts).map(move |part| at(part)..at(part + 1))
        })
        .collect()
}

/// The `stretches` in which somebody else speaks and not the user. None of them when `loudest`,
/// the sound of the loudest voice, is not the `known` one, for then nobody can say who is.
///
/// First all of it is heard together, as loud as the rest. Then every stretch that is somebody
/// else's there is heard by itself, beside the user as they sound near and in [`ROOMS`], unless
/// it was `settled` before. The speaker model takes a user who leans back for the person across
/// the room, or for a third one, while it can hear that person or while it hears the user from
/// near only.
fn by_others(
    stretches: Vec<Range<usize>>,
    settled: &[Range<usize>],
    frames: &[[f32; VOICE_FRAME_SAMPLES]],
    known: &[f32],
    loudest: &[f32],
    listen: &mut impl FnMut(&[f32]) -> Option<Vec<Turn>>,
) -> Option<Vec<Range<usize>>> {
    if stretches.is_empty() {
        return Some(stretches);
    }
    let sound = |stretch: &Range<usize>| evened(frames[stretch.clone()].as_flattened());
    let (known, loudest) = (evened(known), evened(loudest));
    let gapped = |sound: &[f32]| sound.len() / VOICE_FRAME_SAMPLES + GAP_FRAMES;
    let most = LOOK_FRAMES - GAP_FRAMES - gapped(&known) - gapped(&loudest);
    let mut others = Vec::new();
    let mut left = &stretches[..];
    while !left.is_empty() {
        let mut taken = 0;
        let fits = |stretch: &&Range<usize>| {
            taken += stretch.len() + GAP_FRAMES;
            taken <= most
        };
        let some;
        (some, left) = left.split_at(left.iter().take_while(fits).count().max(1));
        let sounds: Vec<Vec<f32>> = some.iter().map(sound).collect();
        let sounds: Vec<&[f32]> = sounds.iter().map(Vec::as_slice).collect();
        let look = Look::take(&[&[&known[..], &loudest], &sounds[..]].concat(), listen)?;
        if look.share_of(1, &look.voices_of(0..1)) < IS_USER {
            return Some(Vec::new());
        }
        let user = look.voices_of(0..2);
        let without = some
            .iter()
            .zip(2..)
            .filter(|(_, i)| look.without(*i, &user));
        others.extend(without.map(|(stretch, _)| stretch.clone()));
    }

    let is_new = |i: &usize| {
        let at = i * VOICE_FRAME_SAMPLES;
        !settled.iter().any(|part| part.contains(&at))
    };
    let mut user = None;
    let mut sure = Vec::new();
    for stretch in others {
        let new = stretch.clone().filter(is_new).count() * VOICE_FRAME_SAMPLES;
        if new < USERS_SYLLABLE
            || user
                .get_or_insert_with(|| User::new(&known))
                .is_not(&sound(&stretch), listen)?
        {
            sure.push(stretch);
        }
    }
    Some(sure)
}

/// How the user sounds, near the microphone and not.
struct User {
    near: Vec<f32>,
    in_rooms: [Vec<f32>; ROOMS.len()],
}

impl User {
    fn new(known: &[f32]) -> Self {
        let near = &known[known.len() - ROOM_FRAMES * VOICE_FRAME_SAMPLES..];
        Self {
            near: evened(near),
            in_rooms: ROOMS.map(|room| evened(&room.sound(near))),
        }
    }

    /// Whether somebody else speaks in `sound`.
    fn is_not(
        &self,
        sound: &[f32],
        listen: &mut impl FnMut(&[f32]) -> Option<Vec<Turn>>,
    ) -> Option<bool> {
        let [ordinary, echoing, away] = self.in_rooms.each_ref().map(Vec::as_slice);
        for user in [&[&self.near[..], ordinary][..], &[ordinary, echoing, away]] {
            let look = Look::take(&[&[sound], user].concat(), listen)?;
            if !look.without(0, &look.voices_of(1..1 + user.len())) {
                return Some(false);
            }
        }
        Some(true)
    }
}

/// Several sounds heard one after the other, to tell which are by the same person.
struct Look {
    /// How long each voice speaks in each of the sounds, in samples.
    said: Vec<HashMap<u32, usize>>,
}

impl Look {
    fn take(
        sounds: &[&[f32]],
        listen: &mut impl FnMut(&[f32]) -> Option<Vec<Turn>>,
    ) -> Option<Self> {
        const GAP: usize = GAP_FRAMES * VOICE_FRAME_SAMPLES;
        let mut all = vec![0.0; GAP];
        let mut places = Vec::new();
        for sound in sounds {
            // Half of the silence on either side belongs to it, for turns that are not exact.
            places.push(all.len() - GAP / 2..all.len() + sound.len() + GAP / 2);
            all.extend_from_slice(sound);
            all.resize(all.len() + GAP, 0.0);
        }
        let turns = listen(&all)?;
        let said = places.into_iter().map(|place| {
            let mut said = HashMap::new();
            for turn in &turns {
                let from = turn.start.max(place.start);
                let long = turn.end.min(place.end).saturating_sub(from);
                if long > 0 {
                    *said.entry(turn.voice).or_default() += long;
                }
            }
            said
        });
        let said = said.collect();
        Some(Self { said })
    }

    /// Who may be the one that speaks in all of `sounds`. Nobody when one of them was not heard.
    fn voices_of(&self, sounds: Range<usize>) -> HashSet<u32> {
        let mut voices = HashSet::new();
        for said in &self.said[sounds] {
            if said.is_empty() {
                return HashSet::new();
            }
            let enough = said.values().sum::<usize>() as f32 * MAY_BE_USER;
            let may_be = said.iter().filter(|(_, long)| **long as f32 >= enough);
            voices.extend(may_be.map(|(voice, _)| *voice));
        }
        voices
    }

    /// How long any of `voices` speaks in `sound`.
    fn long(&self, sound: usize, voices: &HashSet<u32>) -> usize {
        let said = voices.iter().filter_map(|v| self.said[sound].get(v));
        said.sum()
    }

    /// The share of `sound` that `voices` say. None of it when nobody was heard.
    fn share_of(&self, sound: usize, voices: &HashSet<u32>) -> f32 {
        let all: usize = self.said[sound].values().sum();
        self.long(sound, voices) as f32 / all.max(1) as f32
    }

    /// Whether somebody speaks in `sound` and `user` does not. The user must have been heard.
    fn without(&self, sound: usize, user: &HashSet<u32>) -> bool {
        !user.is_empty() && !self.said[sound].is_empty() && self.long(sound, user) < USERS_SYLLABLE
    }
}

/// `sound` at `COMPARED_POWER`.
fn evened(sound: &[f32]) -> Vec<f32> {
    let frames = sound.as_chunks::<VOICE_FRAME_SAMPLES>().0;
    let loud = loud_half(frames.iter().map(|frame| power(frame)).collect());
    let gain = (COMPARED_POWER / loud.max(1e-12)).sqrt();
    sound.iter().map(|s| (s * gain).clamp(-1.0, 1.0)).collect()
}

/// What somebody sounds like who is not near the microphone: dull, with an echo.
struct Room {
    /// Until the echo has died away, in seconds.
    lasts: f32,
    /// How much stronger the echo is than what comes straight, as a ratio of amplitude.
    echo: f32,
    /// Tones above this get softer, in Hz.
    dull: f32,
}

/// An ordinary room, one that echoes, and somebody who talks away from the microphone.
const ROOMS: [Room; 3] = [
    Room {
        lasts: 0.5,
        echo: 1.2,
        dull: 3_500.0,
    },
    Room {
        lasts: 0.6,
        echo: 2.0,
        dull: 6_000.0,
    },
    Room {
        lasts: 0.4,
        echo: 0.6,
        dull: 2_000.0,
    },
];

impl Room {
    /// `sound` as it comes from across this room.
    fn sound(&self, sound: &[f32]) -> Vec<f32> {
        /// An echo about every 2.5 ms, at uneven times.
        const EVERY: usize = 40;
        const FIRST: usize = 64;
        let rate = SAMPLE_RATE as f32;
        let mut random = 0x02f6_e2b1_u32;
        let mut echoes: Vec<(usize, f32)> = (FIRST..(self.lasts * rate) as usize)
            .step_by(EVERY)
            .map(|at| {
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = at + (random >> 16) as usize % EVERY;
                let sign = if random >> 31 == 0 { 1.0 } else { -1.0 };
                (at, sign * 10f32.powf(-3.0 * at as f32 / rate / self.lasts))
            })
            .collect();
        let strength: f32 = echoes.iter().map(|(_, gain)| gain * gain).sum();
        for (_, gain) in &mut echoes {
            *gain *= self.echo / strength.sqrt();
        }
        let pass = 1.0 - (-std::f32::consts::TAU * self.dull / rate).exp();
        let (mut once, mut twice) = (0.0, 0.0);
        let dull: Vec<f32> = sound
            .iter()
            .map(|s| {
                once += pass * (s - once);
                twice += pass * (once - twice);
                twice
            })
            .collect();
        let mut out = dull.clone();
        for (at, gain) in echoes {
            for (out, dull) in out.iter_mut().skip(at).zip(&dull) {
                *out += gain * dull;
            }
        }
        out
    }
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

/// Like [`silenced`], with at most a short pause left of each part. Times in it are not true, but
/// next to a long silence the recognizer skips soft words of the user.
pub fn without<'a>(sound: &'a [f32], start: usize, parts: &[Range<usize>]) -> Cow<'a, [f32]> {
    let end = start + sound.len();
    let quiet = silenced(sound, start, parts);
    let mut kept = Vec::new();
    let mut from = 0;
    for part in parts {
        let (first, last) = (part.start.max(start), part.end.min(end));
        if last > first + PAUSE_SAMPLES {
            kept.extend_from_slice(&quiet[from..first + PAUSE_SAMPLES / 2 - start]);
            from = last - PAUSE_SAMPLES / 2 - start;
        }
    }
    if from == 0 {
        return quiet;
    }
    kept.extend_from_slice(&quiet[from..]);
    kept.into()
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

    const USER: f32 = 120.0;
    const OTHER: f32 = 210.0;

    /// Tells people apart by their pitch alone, as the speaker model does in a sound where
    /// everybody is as loud.
    fn ear(sound: &[f32]) -> Vec<Turn> {
        const PART: usize = 50 * MS;
        let strength = |part: &[f32], hz: f32| {
            let wave = |i: usize| std::f32::consts::TAU * hz * i as f32 / SAMPLE_RATE as f32;
            let (sin, cos) = part
                .iter()
                .enumerate()
                .fold((0.0, 0.0), |(sin, cos), (i, s)| {
                    (sin + s * wave(i).sin(), cos + s * wave(i).cos())
                });
            sin * sin + cos * cos
        };
        let mut turns: Vec<Turn> = Vec::new();
        for (i, part) in sound.chunks(PART).enumerate() {
            if power(part) < COMPARED_POWER / 20.0 {
                continue;
            }
            let voice = u32::from(strength(part, OTHER) > strength(part, USER));
            let (start, end) = (i * PART, i * PART + part.len());
            match turns.last_mut() {
                Some(last) if last.voice == voice && start - last.end <= 2 * PART => last.end = end,
                _ => turns.push(Turn { voice, start, end }),
            }
        }
        turns
    }

    /// What is known after dictations by the people with these voices.
    fn known(voices: &[f32]) -> Vec<f32> {
        let mut known = Vec::new();
        for hz in voices {
            remember(&mut known, &talk(3_000, *hz, -31.0));
        }
        known
    }

    /// What is left out when `turns` are heard in `sound`, and in later looks what the `ear`
    /// hears.
    fn others_beside(known: &[f32], sound: &[f32], turns: &[Turn]) -> Vec<Range<usize>> {
        let mut looks = 0;
        let found = voices(sound, known, &[], |heard| {
            looks += 1;
            assert!(heard.len() <= 27_000 * MS, "the most one look can hear");
            Some(if looks == 1 {
                turns.to_vec()
            } else {
                ear(heard)
            })
        });
        found.expect("nothing failed").others
    }

    fn others(sound: &[f32], turns: &[Turn]) -> Vec<Range<usize>> {
        others_beside(&known(&[USER, USER]), sound, turns)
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

    /// A telephone on speaker, a video, a colleague who leans in: the user is the softer one.
    #[test]
    fn a_user_beside_a_louder_voice_loses_nothing() {
        for louder in [8.0, 10.0, 15.0] {
            let user = |ms| talk(ms, USER, -30.0);
            let other = talk(2_500, OTHER, -30.0 + louder);
            let gap = silence(500);
            let between = [&user(2_000)[..], &gap, &other, &gap, &user(2_000)].concat();
            let before = [&other[..], &gap, &user(2_000)].concat();
            let after = [&user(2_000)[..], &gap, &other].concat();
            let mut turns = vec![
                (
                    between,
                    vec![
                        turn(1, 0, 2_000),
                        turn(2, 2_500, 5_000),
                        turn(1, 5_500, 7_500),
                    ],
                ),
                (before, vec![turn(2, 0, 2_500), turn(1, 3_000, 5_000)]),
                (after, vec![turn(1, 0, 2_000), turn(2, 2_500, 5_000)]),
            ];
            for (sound, turns) in &mut turns {
                // Also when somebody else once dictated, or before the user ever did.
                for known in [
                    &[USER, USER][..],
                    &[OTHER, USER],
                    &[USER, OTHER],
                    &[USER],
                    &[],
                ] {
                    let found = others_beside(&self::known(known), sound, turns);
                    assert_eq!(found, [], "{louder} dB louder, known {known:?}, {turns:?}");
                }
            }
        }
    }

    #[test]
    fn nobody_is_left_out_before_the_user_is_known() {
        let (sound, turns) = between(talk(1_500, OTHER, -40.0));
        for unsure in [
            &[][..],
            &[USER],
            &[OTHER, OTHER],
            &[USER, OTHER],
            &[OTHER, USER],
        ] {
            let found = others_beside(&known(unsure), &sound, &turns);
            assert_eq!(found, [], "{unsure:?}");
        }
        // Two dictations later the one of somebody else is forgotten.
        let found = others_beside(&known(&[OTHER, USER, USER]), &sound, &turns);
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn who_dictates_alone_is_remembered() {
        let sound = [silence(300), talk(4_000, USER, -30.0)].concat();
        let heard = |turns: &[Turn]| voices(&sound, &[], &[], |_| Some(turns.to_vec())).unwrap();
        let alone = heard(&[turn(1, 300, 4_300)]).alone.expect("one voice");
        assert_eq!(alone, sound[300 * MS..3_300 * MS]);
        assert_eq!(heard(&[turn(1, 300, 800)]).alone, None, "a word");
        assert_eq!(
            heard(&[turn(1, 300, 2_000), turn(2, 2_000, 4_300)]).alone,
            None
        );
        assert_eq!(heard(&[]), Voices::default());

        let known = known(&[USER, OTHER, USER]);
        assert_eq!(known.len(), KNOWN_FRAMES * VOICE_FRAME_SAMPLES);
        let voices: Vec<u32> = ear(&known).iter().map(|turn| turn.voice).collect();
        assert_eq!(voices, [1, 0], "the newest two");
    }

    /// The speaker model takes a user who leans back for the person across the room.
    #[test]
    fn a_softer_sentence_of_the_user_stays_beside_somebody_far() {
        let sound = [
            talk(9_000, OTHER, -40.0),
            silence(500),
            talk(2_000, USER, -26.0),
            silence(500),
            talk(2_000, USER, -39.0),
        ]
        .concat();
        let turns = [
            turn(2, 0, 9_000),
            turn(1, 9_500, 11_500),
            turn(2, 12_000, 14_000),
        ];
        let found = others(&sound, &turns);
        assert!(!found.is_empty());
        assert!(found.iter().all(|part| part.end < 9_500 * MS), "{found:?}");
    }

    #[test]
    fn a_soft_word_of_the_user_stays_in_the_talk_of_somebody_far() {
        let sound = [
            talk(2_000, USER, -26.0),
            silence(500),
            talk(5_000, OTHER, -40.0),
            talk(600, USER, -40.0),
            talk(5_000, OTHER, -40.0),
        ]
        .concat();
        let found = others(&sound, &[turn(1, 0, 2_000), turn(2, 2_500, 13_100)]);
        assert!(!found.is_empty());
        let word = 7_500 * MS..8_100 * MS;
        assert!(
            found
                .iter()
                .all(|part| part.end <= word.start || part.start >= word.end),
            "{found:?}"
        );
    }

    #[test]
    fn a_television_is_left_out_however_long_it_talks() {
        let sound = [talk(2_000, USER, -26.0), talk(25_000, OTHER, -40.0)].concat();
        let found = others(&sound, &[turn(1, 0, 2_000), turn(2, 2_100, 27_000)]);
        let left_out: usize = found.iter().map(Range::len).sum();
        assert!(left_out > 24_000 * MS, "{found:?}");
    }

    #[test]
    fn a_soft_voice_that_may_be_the_user_stays() {
        let (sound, turns) = between(talk(1_500, OTHER, -40.0));
        let known = known(&[USER, USER]);
        let after = |change: &dyn Fn(usize, Vec<Turn>) -> Option<Vec<Turn>>| {
            let mut look = 0;
            let found = voices(&sound, &known, &[], |heard| {
                look += 1;
                let turns = if look == 1 {
                    turns.to_vec()
                } else {
                    ear(heard)
                };
                change(look, turns)
            });
            assert!(look <= 4, "three looks more");
            found.map(|found| found.others.len())
        };
        let everybody_is_one = |mut turns: Vec<Turn>| {
            turns.iter_mut().for_each(|turn| turn.voice = 7);
            turns
        };
        assert_eq!(after(&|_, turns| Some(turns)), Some(1));
        for doubtful in 2..=4 {
            let found = after(&|look, turns| {
                Some(if look == doubtful {
                    everybody_is_one(turns)
                } else {
                    turns
                })
            });
            assert_eq!(found, Some(0), "one person in look {doubtful}");
            let found = after(&|look, mut turns| {
                turns.retain(|turn| look != doubtful || turn.voice == 0);
                Some(turns)
            });
            assert_eq!(found, Some(0), "nobody in look {doubtful}");
            let found = after(&|look, mut turns| {
                turns.retain(|turn| look != doubtful || turn.voice != 0);
                Some(turns)
            });
            assert_eq!(found, Some(0), "no user in look {doubtful}");
        }
        for fails in 1..=4 {
            assert_eq!(after(&|look, turns| (look != fails).then_some(turns)), None);
        }
    }

    #[test]
    fn a_stretch_is_compared_by_itself_only_once() {
        let (sound, turns) = between(talk(1_500, OTHER, -40.0));
        let known = known(&[USER, USER]);
        let after = |settled: &[Range<usize>]| {
            let mut looks = 0;
            let found = voices(&sound, &known, settled, |heard| {
                looks += 1;
                Some(if looks == 1 {
                    turns.to_vec()
                } else {
                    ear(heard)
                })
            });
            (looks, found.unwrap().others)
        };
        let (looks, others) = after(&[]);
        assert_eq!((looks, others.len()), (4, 1));
        assert_eq!(after(&others), (2, others.clone()));
        // It went on for a syllable since.
        let shorter = others[0].start..3_700 * MS;
        assert_eq!(after(std::slice::from_ref(&shorter)), (4, others));
    }

    #[test]
    fn voices_are_compared_equally_loud() {
        let (sound, turns) = between(talk(1_500, OTHER, -44.0));
        let mut look = 0;
        voices(&sound, &known(&[USER, USER]), &[], |heard| {
            look += 1;
            if look == 1 {
                return Some(turns.to_vec());
            }
            let turns = ear(heard);
            for turn in &turns {
                let frames = heard[turn.start..turn.end]
                    .as_chunks::<VOICE_FRAME_SAMPLES>()
                    .0;
                let loud = loud_half(frames.iter().map(|frame| power(frame)).collect());
                assert!((loud / COMPARED_POWER).log10().abs() < 0.1, "{loud}");
            }
            Some(turns)
        });
        assert_eq!(look, 4);
    }

    #[test]
    fn a_moment_of_another_voice_stays() {
        for ms in [250, 900] {
            let (sound, mut turns) = between(talk(1_500, OTHER, -40.0));
            turns[1].end = turns[1].start + ms * MS;
            assert_eq!(others(&sound, &turns), []);
        }
    }

    #[test]
    fn everything_stays_where_the_user_speaks_too() {
        let sound = [
            talk(2_000, USER, -26.0),
            silence(500),
            talk(4_000, OTHER, -40.0),
        ]
        .concat();
        let said = [
            turn(1, 0, 2_000),
            turn(2, 2_500, 6_500),
            turn(1, 4_000, 4_300),
        ];
        let found = others(&sound, &said);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(
            near(found[0].end, 3_800) && near(found[1].start, 4_500),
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

    #[test]
    fn a_long_silence_in_place_of_others_becomes_a_pause() {
        let sound: Vec<f32> = (0..3_000 * MS)
            .map(|i| 0.5 + (i % 7) as f32 / 100.0)
            .collect();
        let start = 5_000 * MS;
        let part = |from: usize, to: usize| start + from * MS..start + to * MS;
        // A short part and one reaching over the end are silenced like before.
        let parts = [part(200, 500), part(1_000, 2_000), part(2_800, 9_000)];
        let short = without(&sound, start, &parts);
        let quiet = silenced(&sound, start, &parts);
        assert_eq!(short.len(), 2_400 * MS);
        assert_eq!(short[..1_200 * MS], quiet[..1_200 * MS]);
        assert_eq!(short[1_200 * MS..], quiet[1_800 * MS..]);

        // At both ends, and nothing else in it.
        let parts = [part(0, 1_000), part(1_500, 3_000)];
        let short = without(&sound, start, &parts);
        assert_eq!(short.len(), 1_300 * MS);
        assert_eq!(short[400 * MS..900 * MS], sound[1_000 * MS..1_500 * MS]);
        assert_eq!(without(&sound, start, &[part(0, 3_000)]).len(), 400 * MS);
        assert!(matches!(without(&sound, start, &[]), Cow::Borrowed(_)));
    }
}
