//! Finds where somebody speaks in 16 kHz sound, however quietly.
//!
//! Every place that leaves sound out before recognition asks here: what the recognizer never
//! hears can never be written. A fixed loudness limit used to decide, and words spoken softly
//! were below it while the recognizer still read them without a mistake. So speech is whatever
//! stands out from the quietest moments around it, and in doubt sound counts as speech. The
//! recognizer writes nothing for a noise more reliably than loudness can tell the two apart.

use crate::audio::SAMPLE_RATE;
use std::collections::VecDeque;
use std::ops::Range;

/// 10 ms.
pub const VOICE_FRAME_SAMPLES: usize = SAMPLE_RATE as usize / 100;

/// How far above the quietest moments a frame stands to be speech, as a ratio of RMS (4 dB).
const OVER_FLOOR: f32 = 1.6;
/// Below this RMS (-80 dBFS) nothing is speech, even over digital silence.
const LEAST_SPEECH: f32 = 0.000_1;
/// At or above this RMS (-29 dBFS) everything is speech, however steady.
const ALWAYS_SPEECH: f32 = 0.037_5;
/// The same limit while less than `SETTLING_FRAMES` were heard. Somebody who talks from the
/// first moment on leaves no quiet to compare with yet.
const ALWAYS_SPEECH_AT_FIRST: f32 = 0.008;
const SETTLING_FRAMES: usize = 100;
/// Until a frame reaches this RMS (-96 dBFS) the microphone sends nothing yet, which says nothing
/// about the room.
const DIGITAL_SILENCE: f32 = 0.000_016;
/// Speech starts with this many frames in a row, so a click is none.
const LEAST_RUN: usize = 3;
/// Within this many frames after speech a single frame continues it: the "t" that ends a word.
const CONTINUES: usize = 30;
/// The floor is the quietest 60 ms of the last 3 s.
const FLOOR_FRAMES: usize = 6;
const FLOOR_BLOCK_FRAMES: usize = 50;
const FLOOR_BLOCKS: usize = 6;
/// Frames judged again when the floor falls: a pause shows that what came before was speech.
const RECENT_FRAMES: usize = 100;
/// Sound this far under the loudest moment of the last second (30 dB) is a breath or an echo,
/// unless vocal cords sound in it.
const CLEARLY: f32 = 0.031_6;
/// Doubtful sound this long after somebody clearly talked still belongs to the last word.
/// More than 50 ms saved no word, and a decode waits for it.
const DOUBTFUL_FRAMES: usize = 5;
/// Doubtful sound that goes on this long can be whispered words. All of it counts.
const WHISPERED_FRAMES: usize = 40;
/// Rumble below the voice says nothing about speech and hides soft consonants.
const HIGH_PASS_HZ: f64 = 150.0;

/// Follows a stream of sound and reports the speech in it. What it finds does not depend on
/// how the sound is split into pushes.
#[derive(Debug, Clone)]
pub struct VoiceTracker {
    filter: HighPass,
    power: f64,
    in_frame: usize,
    /// Whole frames heard.
    frames: usize,
    /// RMS of the newest frames.
    recent: VecDeque<f32>,
    /// Frames since the microphone began to send sound.
    awake: usize,
    /// The quietest 60 ms of each block, the newest block last.
    floors: VecDeque<f32>,
    /// The end of the newest speech, in frames.
    end: Option<usize>,
    /// Not followed where only `end` is asked for, because it takes time.
    talk: Option<Talk>,
}

/// Follows where somebody clearly talks. `end` counts every sound that may be speech, a breath
/// and the echo of the last word too, so that no word is left out. Whoever waits for the
/// speaker to stop would wait for those as well.
#[derive(Debug, Clone, Default)]
struct Talk {
    /// The filtered sound of the frames that can still be judged, and the first sample in it.
    sound: Vec<f32>,
    first: usize,
    /// The newest frame that was clear. One alone can be a click.
    clear: Option<usize>,
    /// The end of the newest clear speech, in frames.
    end: Option<usize>,
}

impl Talk {
    const MOST: usize = RECENT_FRAMES * VOICE_FRAME_SAMPLES + REPEAT_SAMPLES;

    fn hear(&mut self, sample: f32) {
        if self.sound.len() == 2 * Self::MOST {
            self.sound.drain(..Self::MOST);
            self.first += Self::MOST;
        }
        self.sound.push(sample);
    }

    /// `frame` is speech. `loudest` is the loudest frame of the second up to it.
    fn judge(&mut self, frame: usize, rms: f32, loudest: f32) {
        let until = (frame + 1) * VOICE_FRAME_SAMPLES - self.first;
        let clear = rms >= loudest * CLEARLY
            || until.checked_sub(REPEAT_SAMPLES).is_some_and(|from| {
                let heard = &self.sound[from..until];
                // A breath right after a word is not the voice of that word.
                let before = (energy(heard) / heard.len() as f32).sqrt();
                rms * 4.0 >= before && repeats(heard)
            });
        if !clear {
            return;
        }
        if self.clear.is_some_and(|before| before + 1 == frame) {
            self.end = Some(frame + 1);
        }
        self.clear = Some(frame);
    }
}

impl Default for VoiceTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceTracker {
    pub fn new() -> Self {
        Self {
            filter: HighPass::new(),
            power: 0.0,
            in_frame: 0,
            frames: 0,
            recent: VecDeque::with_capacity(RECENT_FRAMES),
            awake: 0,
            floors: VecDeque::with_capacity(FLOOR_BLOCKS + 1),
            end: None,
            talk: Some(Talk::default()),
        }
    }

    /// Samples in the whole frames heard so far.
    pub fn heard(&self) -> usize {
        self.frames * VOICE_FRAME_SAMPLES
    }

    /// Samples until the frame under way is whole.
    pub fn until_frame(&self) -> usize {
        VOICE_FRAME_SAMPLES - self.in_frame
    }

    /// Where speech last ended, in samples.
    pub fn end(&self) -> Option<usize> {
        self.end.map(|frame| frame * VOICE_FRAME_SAMPLES)
    }

    /// Samples since speech last ended.
    pub fn quiet(&self) -> Option<usize> {
        self.end().map(|end| self.heard() - end)
    }

    /// Samples since somebody last clearly talked. A breath or an echo is no reason to wait.
    pub fn since_talk(&self) -> Option<usize> {
        let end = self.talk.as_ref().and_then(|talk| talk.end).or(self.end)?;
        Some((self.frames - end) * VOICE_FRAME_SAMPLES)
    }

    /// Where the words end, in samples: `end` without the breath or the echo after the last
    /// word. When in doubt for long, all of it counts.
    pub fn words_end(&self) -> Option<usize> {
        let end = self.end?;
        let clear = self.talk.as_ref().and_then(|talk| talk.end).unwrap_or(end);
        let doubtful = end - clear;
        let frames = if (DOUBTFUL_FRAMES..WHISPERED_FRAMES).contains(&doubtful) {
            clear + DOUBTFUL_FRAMES
        } else {
            end
        };
        Some(frames * VOICE_FRAME_SAMPLES)
    }

    /// The speech these samples revealed, from the first of it to the last. It can lie up to
    /// a second back.
    pub fn push(&mut self, samples: &[f32]) -> Option<Range<usize>> {
        let mut found: Option<Range<usize>> = None;
        for &sample in samples {
            let sample = if sample.is_finite() { sample } else { 0.0 };
            let passed = self.filter.pass(f64::from(sample));
            self.power += passed * passed;
            if let Some(talk) = &mut self.talk {
                talk.hear(passed as f32);
            }
            self.in_frame += 1;
            if self.in_frame < VOICE_FRAME_SAMPLES {
                continue;
            }
            let rms = (self.power / VOICE_FRAME_SAMPLES as f64).sqrt() as f32;
            self.power = 0.0;
            self.in_frame = 0;
            if let Some(new) = self.frame(rms) {
                let start = found.map_or(new.start, |f| f.start);
                found = Some(start..new.end);
            }
        }
        found.map(|f| f.start * VOICE_FRAME_SAMPLES..f.end * VOICE_FRAME_SAMPLES)
    }

    fn frame(&mut self, rms: f32) -> Option<Range<usize>> {
        if self.recent.len() == RECENT_FRAMES {
            self.recent.pop_front();
        }
        self.recent.push_back(rms);
        self.follow_floor();
        self.frames += 1;

        let least = self.least_speech();
        let first = self.frames - self.recent.len();
        let from = self.end.unwrap_or(0).max(first);
        let mut run = 0;
        let mut found: Option<Range<usize>> = None;
        for frame in from..self.frames {
            if self.recent[frame - first] < least {
                run = 0;
                continue;
            }
            run += 1;
            let continues = self.end.is_some_and(|end| frame - end <= CONTINUES);
            if run >= LEAST_RUN || continues {
                let start = found.map_or(frame + 1 - run, |f| f.start);
                found = Some(start..frame + 1);
                self.end = Some(frame + 1);
                if let Some(talk) = &mut self.talk {
                    let at = frame - first;
                    let second = self.recent.iter().take(at + 1);
                    talk.judge(frame, self.recent[at], second.copied().fold(0.0, f32::max));
                }
            }
        }
        found
    }

    fn follow_floor(&mut self) {
        if self.frames.is_multiple_of(FLOOR_BLOCK_FRAMES) {
            self.floors.push_back(f32::INFINITY);
            if self.floors.len() > FLOOR_BLOCKS {
                self.floors.pop_front();
            }
        }
        if self.awake > 0 || self.recent.back().is_some_and(|rms| *rms > DIGITAL_SILENCE) {
            self.awake += 1;
        }
        if self.awake < FLOOR_FRAMES {
            return;
        }
        let newest = self.recent.iter().rev().take(FLOOR_FRAMES);
        let mean = newest.map(|rms| rms * rms).sum::<f32>() / FLOOR_FRAMES as f32;
        if let Some(floor) = self.floors.back_mut() {
            *floor = floor.min(mean.sqrt());
        }
    }

    /// The RMS from which on a frame is speech.
    fn least_speech(&self) -> f32 {
        let floor = self.floors.iter().copied().fold(f32::INFINITY, f32::min);
        let most = if self.frames <= SETTLING_FRAMES {
            ALWAYS_SPEECH_AT_FIRST
        } else {
            ALWAYS_SPEECH
        };
        (floor * OVER_FLOOR).clamp(LEAST_SPEECH, most)
    }
}

/// The part of a whole recording from the first speech to the last. `None` when nobody speaks.
pub fn speech_range(samples: &[f32]) -> Option<Range<usize>> {
    let mut voice = VoiceTracker {
        talk: None,
        ..VoiceTracker::new()
    };
    let found = voice.push(samples)?;
    Some(found.start..found.end)
}

/// Whether a voice sounds anywhere in the recording: 60 ms in which the sound repeats itself as
/// often as vocal cords open. For recognizers that write "Thank you." for a noise. Typing, breath,
/// wind and a car do not repeat like that. Whispering does not either, so sound that is loud and
/// stands out from the room counts too.
pub fn holds_voice(samples: &[f32]) -> bool {
    const LEAST_FRAMES: usize = 6;
    const LOUD: f32 = 0.008;
    const LOUD_OVER_FLOOR: f32 = 2.5;
    const LOUD_RUN: usize = 4;

    let mut filter = HighPass::new();
    let sound: Vec<f32> = samples
        .iter()
        .map(|&s| filter.pass(f64::from(if s.is_finite() { s } else { 0.0 })) as f32)
        .collect();
    let mut quietest: Vec<f32> = sound.chunks(VOICE_FRAME_SAMPLES).map(energy).collect();
    quietest.sort_by(f32::total_cmp);
    let floor = quietest.get(quietest.len() / 10).copied().unwrap_or(0.0);
    let loud = (LOUD * LOUD * VOICE_FRAME_SAMPLES as f32)
        .max(floor * LOUD_OVER_FLOOR * LOUD_OVER_FLOOR)
        .min(ALWAYS_SPEECH * ALWAYS_SPEECH * VOICE_FRAME_SAMPLES as f32);

    let (mut repeating, mut loud_run) = (0, 0);
    for start in (0..sound.len()).step_by(VOICE_FRAME_SAMPLES) {
        let frame = &sound[start..(start + VOICE_FRAME_SAMPLES).min(sound.len())];
        loud_run = if energy(frame) >= loud {
            loud_run + 1
        } else {
            0
        };
        if loud_run >= LOUD_RUN {
            return true;
        }
        if sound
            .get(start..start + REPEAT_SAMPLES)
            .is_some_and(repeats)
        {
            repeating += 1;
            if repeating >= LEAST_FRAMES {
                return true;
            }
        }
    }
    false
}

/// How often vocal cords open, 70 to 400 Hz, as samples between two times.
const PERIODS: Range<usize> = SAMPLE_RATE as usize / 400..SAMPLE_RATE as usize / 70;
const REPEAT_WINDOW: usize = 4 * VOICE_FRAME_SAMPLES;
/// What `repeats` listens to.
const REPEAT_SAMPLES: usize = REPEAT_WINDOW + PERIODS.end;

fn energy(part: &[f32]) -> f32 {
    part.iter().map(|s| s * s).sum()
}

/// Whether these `REPEAT_SAMPLES` repeat themselves as often as vocal cords open.
fn repeats(here: &[f32]) -> bool {
    const ALIKE: f32 = 0.6;
    let window = &here[..REPEAT_WINDOW];
    let own = energy(window);
    if own < LEAST_SPEECH * LEAST_SPEECH * REPEAT_WINDOW as f32 {
        return false;
    }
    let alike = |period: usize| {
        let later = &here[period..period + REPEAT_WINDOW];
        let product: f32 = window.iter().zip(later).map(|(a, b)| a * b).sum();
        product / (own * energy(later)).sqrt().max(f32::MIN_POSITIVE)
    };
    let best = PERIODS
        .map(|period| (alike(period), period))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    // At either end the sound is only slow, not repeating.
    best.is_some_and(|(alike, period)| {
        alike > ALIKE && period > PERIODS.start && period + 1 < PERIODS.end
    })
}

/// A second-order Butterworth high-pass filter.
#[derive(Debug, Clone)]
struct HighPass {
    b0: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl HighPass {
    fn new() -> Self {
        let w = std::f64::consts::TAU * HIGH_PASS_HZ / f64::from(SAMPLE_RATE);
        let alpha = w.sin() * std::f64::consts::FRAC_1_SQRT_2;
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 + w.cos()) / 2.0 / a0,
            a1: -2.0 * w.cos() / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn pass(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = -2.0 * self.b0 * x - self.a1 * y + self.z2;
        self.z2 = self.b0 * x - self.a2 * y;
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: usize = SAMPLE_RATE as usize / 1_000;

    fn db(level: f32) -> f32 {
        10f32.powf(level / 20.0)
    }

    /// Steady noise at `rms`, the same every time.
    fn room(ms: usize, rms: f32) -> Vec<f32> {
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        (0..ms * MS)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let even = (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5;
                even * 12f32.sqrt() * rms
            })
            .collect()
    }

    /// Syllables of 160 ms with 60 ms between them, at `rms` while they last.
    fn talk(ms: usize, rms: f32) -> Vec<f32> {
        (0..ms * MS)
            .map(|i| {
                let t = i as f32 / SAMPLE_RATE as f32;
                let in_syllable = i % (220 * MS) < 160 * MS;
                let tone = |hz: f32| (std::f32::consts::TAU * hz * t).sin();
                if in_syllable {
                    rms * 2f32.sqrt() * (0.8 * tone(220.0) + 0.6 * tone(660.0))
                } else {
                    0.0
                }
            })
            .collect()
    }

    fn over(noise: &[f32], sound: &[f32]) -> Vec<f32> {
        noise.iter().zip(sound).map(|(a, b)| a + b).collect()
    }

    fn silence(ms: usize) -> Vec<f32> {
        vec![0.0; ms * MS]
    }

    fn near(sample: usize, ms: usize) -> bool {
        sample.abs_diff(ms * MS) <= 70 * MS
    }

    #[test]
    fn a_steady_room_is_not_speech_however_loud() {
        for level in [-90.0, -75.0, -65.0, -55.0, -45.0] {
            assert_eq!(speech_range(&room(6_000, db(level))), None, "{level} dBFS");
        }
        assert_eq!(speech_range(&silence(2_000)), None);
        assert_eq!(speech_range(&[]), None);
        assert_eq!(speech_range(&vec![0.08; 1_000 * MS]).map(|r| r.end), None);
    }

    #[test]
    fn a_soft_voice_is_speech_from_its_first_word_to_its_last() {
        for level in [-20.0, -35.0, -45.0, -55.0] {
            let said = [silence(600), talk(1_980, db(level)), silence(700)].concat();
            let sound = over(&room(3_280, db(-68.0)), &said);
            let found = speech_range(&sound).expect("speech");
            assert!(near(found.start, 600), "{level} dBFS starts at {found:?}");
            assert!(near(found.end, 2_520), "{level} dBFS ends at {found:?}");
        }
    }

    #[test]
    fn the_end_of_a_sentence_counts_when_the_voice_drops_far_below_its_beginning() {
        for drop in [10.0, 20.0, 30.0] {
            let said = [
                silence(300),
                talk(2_200, db(-26.0)),
                talk(880, db(-26.0 - drop)),
                silence(500),
            ]
            .concat();
            let found = speech_range(&over(&room(3_880, db(-68.0)), &said)).expect("speech");
            assert!(near(found.end, 3_320), "{drop} dB lower ends at {found:?}");
        }
    }

    /// Loud speech, then `after`, in a quiet room. Returns the tracker and where the speech ended.
    fn after_loud_speech(after: Vec<f32>) -> (VoiceTracker, usize) {
        let said = [silence(300), talk(1_480, db(-26.0)), after].concat();
        let mut voice = VoiceTracker::new();
        voice.push(&over(&room(said.len() / MS, db(-75.0)), &said));
        (voice, 1_780)
    }

    #[test]
    fn a_breath_after_the_last_word_is_kept_but_nobody_waits_for_it() {
        let (voice, said) = after_loud_speech(room(350, db(-62.0)));
        assert!(
            near(voice.end().unwrap(), said + 350),
            "in doubt sound counts"
        );
        assert!(near(voice.since_talk().unwrap(), 350), "{voice:?}");
        let words_end = voice.words_end().unwrap();
        assert!(near(words_end, said + 50), "{}", words_end / MS);
    }

    #[test]
    fn a_long_whisper_after_loud_speech_counts_whole() {
        let (voice, said) = after_loud_speech(room(700, db(-62.0)));
        assert!(near(voice.words_end().unwrap(), said + 700));
    }

    #[test]
    fn a_short_soft_word_right_after_loud_speech_counts_to_its_end() {
        let word = [
            silence(60),
            talk(160, db(-57.0)),
            silence(60),
            talk(160, db(-57.0)),
        ]
        .concat();
        let (voice, said) = after_loud_speech([word, silence(200)].concat());
        assert!(
            near(voice.words_end().unwrap(), said + 440),
            "{:?}",
            voice.words_end()
        );
        assert!(
            near(voice.since_talk().unwrap(), 200),
            "{:?}",
            voice.since_talk()
        );
    }

    #[test]
    fn a_soft_word_after_a_long_pause_counts() {
        let said = [talk(880, db(-26.0)), silence(6_000), talk(440, db(-52.0))].concat();
        let mut voice = VoiceTracker::new();
        voice.push(&over(&room(7_320, db(-68.0)), &said));
        assert!(near(voice.end().unwrap(), 7_260), "{:?}", voice.end());
    }

    #[test]
    fn somebody_who_talks_from_the_first_moment_on_is_heard_from_there() {
        for level in [-25.0, -50.0] {
            let said = [talk(1_100, db(level)), silence(400)].concat();
            let found = speech_range(&over(&room(1_500, db(-70.0)), &said)).expect("speech");
            assert_eq!(found.start, 0, "{level} dBFS");
        }
    }

    #[test]
    fn a_microphone_that_starts_with_nothing_at_all_does_not_make_the_room_speech() {
        let sound = [silence(300), room(4_000, db(-60.0))].concat();
        // The moment the room comes on can look like a word. The room after it does not.
        let end = speech_range(&sound).map_or(0, |found| found.end);
        assert!(end <= 1_400 * MS, "speech until {end}");
    }

    #[test]
    fn a_click_is_not_speech() {
        let mut sound = room(1_000, db(-68.0));
        for (i, s) in sound[500 * MS..502 * MS].iter_mut().enumerate() {
            *s += if i % 8 < 4 { 0.5 } else { -0.5 };
        }
        assert_eq!(speech_range(&sound), None);
    }

    #[test]
    fn loud_sound_is_speech_even_without_a_quiet_moment_beside_it() {
        assert_eq!(
            speech_range(&room(1_000, db(-20.0))),
            Some(0..1_000 * MS),
            "in doubt sound counts"
        );
    }

    #[test]
    fn what_is_found_does_not_depend_on_how_the_sound_arrives() {
        let said = [silence(300), talk(1_100, db(-50.0)), silence(900)].concat();
        let sound = over(&room(2_300, db(-68.0)), &said);
        let whole = speech_range(&sound).expect("speech");
        for push in [1, 159, 240, 4_096] {
            let mut voice = VoiceTracker::new();
            let mut start = None;
            for part in sound.chunks(push) {
                if let Some(found) = voice.push(part) {
                    start.get_or_insert(found.start);
                }
            }
            assert_eq!((start, voice.end()), (Some(whole.start), Some(whole.end)));
            assert_eq!(voice.quiet(), Some(voice.heard() - whole.end));
            let mut at_once = VoiceTracker::new();
            at_once.push(&sound);
            assert_eq!(voice.words_end(), at_once.words_end());
            assert_eq!(voice.since_talk(), at_once.since_talk());
        }
    }

    #[test]
    fn a_soft_voice_is_told_from_the_noises_of_a_desk() {
        for level in [-26.0, -45.0, -58.0] {
            let said = [silence(400), talk(660, db(level)), silence(400)].concat();
            assert!(
                holds_voice(&over(&room(1_460, db(-68.0)), &said)),
                "{level} dBFS"
            );
        }
        let mut typing = room(2_000, db(-68.0));
        for key in 0..12 {
            let at = (100 + key * 150) * MS;
            for (s, click) in typing[at..].iter_mut().zip(room(20, db(-30.0))) {
                *s += click;
            }
        }
        let breath = over(&room(2_000, db(-68.0)), &room(2_000, db(-46.0)));
        for noise in [typing, breath, room(2_000, db(-60.0)), silence(500), vec![]] {
            assert!(!holds_voice(&noise));
        }
    }

    #[test]
    fn a_loud_whisper_holds_a_voice_and_a_loud_room_does_not() {
        let mut whisper = room(1_500, db(-68.0));
        for (s, breath) in whisper[500 * MS..].iter_mut().zip(room(400, db(-36.0))) {
            *s += breath;
        }
        assert!(holds_voice(&whisper));
        assert!(!holds_voice(&room(2_000, db(-36.0))));
    }
}
