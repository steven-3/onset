//! Finds where somebody speaks in 16 kHz sound, however quietly.
//!
//! Every place that leaves sound out before recognition asks here: what the recognizer never
//! hears can never be written. A fixed loudness limit used to decide, and words spoken softly
//! were below it while the recognizer still read them without a mistake. So speech is whatever
//! stands out from the quietest moments around it.
//!
//! A room does that too: a fan, a chair, the air itself is never quite even. And a recognizer
//! that hears a little of it, raised to the loudness of a voice, writes "Yeah" and "Thank you".
//! So nothing is speech before a voice was heard: vocal cords, or whispering that comes and goes
//! like syllables. In doubt sound beside a voice counts, so that no soft word next to it is lost.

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
/// Doubtful sound that goes on this long can be whispered words. All of it counts, unless it
/// hardly stands out from the room.
const WHISPERED_FRAMES: usize = 40;
/// Vocal cords heard for this many frames in a row are a voice when their pitch changes by no more
/// than a fifth from one to the next. A fan or a creaking chair sounds like them for a moment.
const VOICE_FRAMES: usize = 6;
/// The same whatever the pitch does. In a room as loud as the voice it seems to jump.
const UNSTEADY_VOICE_FRAMES: usize = 9;
/// "Stop", "six" and "test" hold a vowel too short for that. In a sound of this many frames that
/// stands far above the room, and is loud, this many frames with vocal cords in them are a voice.
/// A click is shorter, and a sound longer than `SHORT_WORD_FRAMES` has time for a whole vowel.
const LOUD_FRAMES: usize = 8;
const LOUD_VOICED_FRAMES: usize = 3;
const SHORT_WORD_FRAMES: usize = 60;
/// How far above what stands out (14 dB), and how loud at least (-50 dBFS).
const LOUD_OVER: f32 = 5.0;
const LEAST_LOUD: f32 = 0.003;
/// The stop of a "t" or a "p" inside a word is silent for less than this.
const LOUD_GAP_FRAMES: usize = 5;
/// Somebody whose voice was heard this recently needs only half of that to be heard again.
const STILL_THERE_FRAMES: usize = 300;
/// The same for whispering. A creaking chair rises and falls twice in three seconds too.
const STILL_WHISPERS_FRAMES: usize = 100;
/// Sound this long before a voice can be the soft beginning of its first word.
const BEFORE_VOICE_FRAMES: usize = 100;
/// Sound this long after a voice can be the soft end of its last word. What goes on longer is the
/// room.
const AFTER_VOICE_FRAMES: usize = 70;
/// The consonants after the last vowel of a word take no longer than this.
const CONSONANTS_FRAMES: usize = 25;
/// But a soft "s" can come later, after a vowel that fades away ("veils"), and be more than 30 dB
/// under that vowel. It hisses: above `HISS_HZ` it stands this far out of the room (12 dB), and
/// this much of its power is up there. A breath and an echo are lower.
const HISS_OVER: f32 = 4.0;
const HISS_SHARE: f32 = 2.0 / 3.0;
const HISS_HZ: f64 = 3_500.0;
/// Rumble below the voice says nothing about speech and hides soft consonants.
const HIGH_PASS_HZ: f64 = 150.0;

/// Follows a stream of sound and reports the speech in it. What it finds does not depend on
/// how the sound is split into pushes.
#[derive(Debug, Clone)]
pub struct VoiceTracker {
    filter: HighPass,
    power: f64,
    /// The same above `HISS_HZ`.
    hiss_filter: HighPass,
    hiss_power: f64,
    in_frame: usize,
    /// Whole frames heard.
    frames: usize,
    /// The newest frames.
    recent: VecDeque<Frame>,
    /// Frames since the microphone began to send sound.
    awake: usize,
    floor: Floor,
    hiss_floor: Floor,
    /// The end of the newest sound that stands out from the room, in frames, and where the
    /// stretch began that it belongs to.
    sound_end: Option<usize>,
    stretch: usize,
    /// The end of the newest speech, in frames.
    end: Option<usize>,
    /// Not followed where every sound that stands out is to count, because it takes time.
    talk: Option<Talk>,
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    rms: f32,
    /// The RMS above `HISS_HZ`.
    hiss: f32,
    /// The `period` of the vocal cords that sound in it.
    voiced: Option<usize>,
}

/// The quietest 60 ms of each block, the newest block last.
#[derive(Debug, Clone, Default)]
struct Floor(VecDeque<f32>);

impl Floor {
    fn next_block(&mut self) {
        self.0.push_back(f32::INFINITY);
        if self.0.len() > FLOOR_BLOCKS {
            self.0.pop_front();
        }
    }

    /// Takes in the RMS of the newest `FLOOR_FRAMES`.
    fn follow(&mut self, newest: impl Iterator<Item = f32>) {
        let mean = newest.map(|rms| rms * rms).sum::<f32>() / FLOOR_FRAMES as f32;
        if let Some(floor) = self.0.back_mut() {
            *floor = floor.min(mean.sqrt());
        }
    }

    /// The RMS of the quietest moments of the last seconds.
    fn rms(&self) -> f32 {
        self.0.iter().copied().fold(f32::INFINITY, f32::min)
    }
}

/// Follows where somebody talks. A sound beside a voice counts as speech, a breath and the echo
/// of the last word too, so that no word is left out. Whoever waits for the speaker to stop would
/// wait for those as well, so where somebody *clearly* talks is followed apart.
#[derive(Debug, Clone, Default)]
struct Talk {
    /// The newest filtered sound at half the rate, for `period`.
    sound: Vec<f32>,
    /// The first of two samples that become one.
    half: Option<f32>,
    /// The newest frame with vocal cords in it and their `period`, how many there were in a row,
    /// and how many of those kept their pitch.
    voiced: Option<(usize, usize)>,
    in_a_row: usize,
    steady: usize,
    whisper: Whisper,
    loud: Loud,
    /// Where the newest voice was heard, in frames.
    voice: Option<Range<usize>>,
    /// The newest frame that was clear. One alone can be a click.
    clear: Option<usize>,
    /// The newest frame that hissed like an "s", and the end of the newest such sound. It is
    /// followed apart, because an "s" in the middle of whispered words is not their end.
    hiss: Option<usize>,
    hiss_end: Option<usize>,
    /// The end of the newest clear speech, in frames.
    end: Option<usize>,
    /// Frames since then that stand well out from the room.
    distinct: usize,
}

/// The newest sound far above the room.
#[derive(Debug, Clone, Default)]
struct Loud {
    at: Range<usize>,
    frames: usize,
    voiced: usize,
    /// The longest such sound so far, and how many loud frames it had.
    longest: Option<(Range<usize>, usize)>,
}

impl Loud {
    /// Takes in a loud frame. Whether the sound it belongs to is a short word.
    fn hear(&mut self, frame: usize, voiced: bool) -> bool {
        if self.frames == 0 || frame > self.at.end + LOUD_GAP_FRAMES {
            *self = Self {
                at: frame..frame,
                longest: self.longest.take(),
                ..Self::default()
            };
        }
        self.at.end = frame + 1;
        self.frames += 1;
        self.voiced += usize::from(voiced);
        let longest = self.longest.as_ref().map_or(0, |(_, frames)| *frames);
        if self.frames >= LOUD_FRAMES.max(longest) {
            self.longest = Some((self.at.clone(), self.frames));
        }
        (LOUD_FRAMES..=SHORT_WORD_FRAMES).contains(&self.frames)
            && self.voiced >= LOUD_VOICED_FRAMES
    }
}

impl Talk {
    fn hear(&mut self, sample: f32) {
        if self.sound.len() == 4 * REPEAT_SAMPLES {
            self.sound.drain(..3 * REPEAT_SAMPLES);
        }
        match self.half.take() {
            Some(half) => self.sound.push(half + sample),
            None => self.half = Some(sample),
        }
    }

    /// The `period` of the vocal cords that sound in the frame just heard.
    fn voiced(&self, rms: f32) -> Option<usize> {
        if rms < LEAST_SPEECH {
            return None;
        }
        let heard = &self.sound[self.sound.len().checked_sub(REPEAT_SAMPLES)?..];
        // A breath right after a word is not the voice of that word.
        let before = (energy(heard) / heard.len() as f32).sqrt() / 2.0;
        (rms * 4.0 >= before).then(|| period(heard)).flatten()
    }

    /// Somebody spoke in the last `within` frames before `frame`.
    fn spoke(&self, within: usize, frame: usize) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|voice| frame <= voice.end + within)
    }

    /// `frame` stands out from the room. `loudest` is the loudest frame of the second up to it.
    /// `least` is the RMS from which on a frame stands out. `hisses` says that it is an "s".
    fn judge(&mut self, frame: usize, heard: Frame, loudest: f32, least: f32, hisses: bool) {
        self.distinct += usize::from(heard.rms >= least * OVER_FLOOR);
        if let Some(period) = heard.voiced {
            let before = self.voiced.filter(|(before, _)| before + 1 == frame);
            let steady = before.is_some_and(|(_, was)| period.abs_diff(was) * 5 <= was);
            self.in_a_row = before.map_or(1, |_| self.in_a_row + 1);
            self.steady = if steady { self.steady + 1 } else { 1 };
            self.voiced = Some((frame, period));
            let is_voice = self.steady >= VOICE_FRAMES
                || self.in_a_row >= UNSTEADY_VOICE_FRAMES
                || self.in_a_row >= VOICE_FRAMES / 2 && self.spoke(STILL_THERE_FRAMES, frame);
            if is_voice {
                self.voice = Some(frame + 1 - self.in_a_row..frame + 1);
            }
        }
        if heard.rms >= (least * LOUD_OVER).max(LEAST_LOUD)
            && self.loud.hear(frame, heard.voiced.is_some())
        {
            self.voice = Some(self.loud.at.clone());
        }
        let after = |within| {
            self.voice
                .as_ref()
                .is_some_and(|voice| frame < voice.end + within)
        };
        let beside = after(CONSONANTS_FRAMES);
        if hisses && after(AFTER_VOICE_FRAMES) {
            if self.hiss.is_some_and(|before| before + 1 == frame) {
                self.hiss_end = Some(frame + 1);
            }
            self.hiss = Some(frame);
        }
        if !(heard.voiced.is_some() || beside && heard.rms >= loudest * CLEARLY) {
            return;
        }
        if self.clear.is_some_and(|before| before + 1 == frame) && beside {
            self.end = Some(frame + 1);
            self.distinct = 0;
        }
        self.clear = Some(frame);
    }

    /// A frame passed, with the RMS that whispering would have to reach.
    fn listen_for_whisper(&mut self, frame: usize, rms: f32, least: f32) {
        let syllables = if self.spoke(STILL_WHISPERS_FRAMES, frame) {
            WHISPERED_SYLLABLES / 2
        } else {
            WHISPERED_SYLLABLES
        };
        if let Some(start) = self.whisper.hear(frame, rms, least, syllables)
            && self
                .voice
                .as_ref()
                .is_none_or(|voice| voice.end < frame + 1)
        {
            self.voice = Some(start..frame + 1);
            self.end = Some(frame + 1);
            self.distinct = 0;
        }
    }
}

/// Whispering has no vocal cords in it, but it rises and falls with every syllable, and each of
/// them lasts. A breath rises once, a key is over at once, and a fan stays as loud as it is.
#[derive(Debug, Clone, Default)]
struct Whisper {
    /// The last three frames, evened out.
    newest: VecDeque<f32>,
    /// The loudest since it rose, or the quietest since it fell.
    turn: f32,
    rising: bool,
    loud_frames: usize,
    risen_at: usize,
    /// Where the newest syllables began.
    syllables: VecDeque<usize>,
}

/// Syllables within `WHISPERED_WITHIN` frames that are whispering.
const WHISPERED_SYLLABLES: usize = 5;
const WHISPERED_WITHIN: usize = 200;
/// A syllable is loud for this many frames.
const SYLLABLE_FRAMES: Range<usize> = 8..60;
/// How far it rises and falls, as a ratio of RMS (6 dB).
const RISES: f32 = 2.0;
/// Whispering is at least this loud (-54 dBFS), and stands this far out of the room (12 dB).
const LEAST_WHISPER: f32 = 0.002;
const WHISPER_OVER_FLOOR: f32 = 4.0;

impl Whisper {
    /// Returns where the whispering began once `syllables` of them ended with this frame.
    fn hear(&mut self, frame: usize, rms: f32, least: f32, syllables: usize) -> Option<usize> {
        if self.newest.len() == 3 {
            self.newest.pop_front();
        }
        self.newest.push_back(rms);
        let mean = self.newest.iter().map(|rms| rms * rms).sum::<f32>() / 3.0;
        let rms = mean.sqrt();
        if !self.rising {
            self.turn = self.turn.min(rms);
            if rms >= least && rms >= self.turn * RISES {
                self.rising = true;
                self.turn = rms;
                self.loud_frames = 1;
                self.risen_at = frame;
            }
            return None;
        }
        self.turn = self.turn.max(rms);
        self.loud_frames += usize::from(rms >= least);
        if rms * RISES > self.turn {
            return None;
        }
        self.rising = false;
        self.turn = rms;
        if !SYLLABLE_FRAMES.contains(&self.loud_frames) {
            return None;
        }
        self.syllables.push_back(self.risen_at);
        while self
            .syllables
            .front()
            .is_some_and(|&at| at + WHISPERED_WITHIN < frame)
        {
            self.syllables.pop_front();
        }
        (self.syllables.len() >= syllables).then(|| self.syllables[0])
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
            filter: HighPass::new(HIGH_PASS_HZ),
            power: 0.0,
            hiss_filter: HighPass::new(HISS_HZ),
            hiss_power: 0.0,
            in_frame: 0,
            frames: 0,
            recent: VecDeque::with_capacity(RECENT_FRAMES),
            awake: 0,
            floor: Floor::default(),
            hiss_floor: Floor::default(),
            sound_end: None,
            stretch: 0,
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
        let talk = self.talk.as_ref();
        let end = talk
            .and_then(|talk| talk.end.max(talk.hiss_end))
            .or(self.end)?;
        Some((self.frames - end) * VOICE_FRAME_SAMPLES)
    }

    /// Where the words end, in samples: `end` without the breath or the echo after the last
    /// word. When in doubt for long, all of it counts.
    pub fn words_end(&self) -> Option<usize> {
        let end = self.end?;
        let Some((talk, clear)) = self.talk.as_ref().and_then(|talk| Some((talk, talk.end?)))
        else {
            return self.end();
        };
        let doubtful = end.saturating_sub(clear);
        let whispered = doubtful >= WHISPERED_FRAMES && talk.distinct * 4 >= doubtful * 3;
        let clear = talk.hiss_end.map_or(clear, |hiss| clear.max(hiss));
        let frames = if whispered {
            end
        } else {
            end.min(clear + DOUBTFUL_FRAMES)
        };
        Some(frames * VOICE_FRAME_SAMPLES)
    }

    /// The longest sound far above the room, in samples, whether a voice was heard in it or not.
    /// "Thanks" can be all breath, and so can a chair.
    pub fn loud_sound(&self) -> Option<Range<usize>> {
        let (at, _) = self.talk.as_ref()?.loud.longest.as_ref()?;
        Some(at.start * VOICE_FRAME_SAMPLES..at.end * VOICE_FRAME_SAMPLES)
    }

    /// The speech these samples revealed, from the first of it to the last. It can lie up to
    /// a second back.
    pub fn push(&mut self, samples: &[f32]) -> Option<Range<usize>> {
        let mut found: Option<Range<usize>> = None;
        for &sample in samples {
            let sample = if sample.is_finite() { sample } else { 0.0 };
            let passed = self.filter.pass(f64::from(sample));
            self.power += passed * passed;
            let high = self.hiss_filter.pass(passed);
            self.hiss_power += high * high;
            if let Some(talk) = &mut self.talk {
                talk.hear(passed as f32);
            }
            self.in_frame += 1;
            if self.in_frame < VOICE_FRAME_SAMPLES {
                continue;
            }
            let rms = |power: &mut f64| {
                (std::mem::take(power) / VOICE_FRAME_SAMPLES as f64).sqrt() as f32
            };
            let (rms, hiss) = (rms(&mut self.power), rms(&mut self.hiss_power));
            self.in_frame = 0;
            if let Some(new) = self.frame(rms, hiss) {
                let start = found.map_or(new.start, |f| f.start);
                found = Some(start..new.end);
            }
        }
        found.map(|f| f.start * VOICE_FRAME_SAMPLES..f.end * VOICE_FRAME_SAMPLES)
    }

    fn frame(&mut self, rms: f32, hiss: f32) -> Option<Range<usize>> {
        if self.recent.len() == RECENT_FRAMES {
            self.recent.pop_front();
        }
        let voiced = self.talk.as_ref().and_then(|talk| talk.voiced(rms));
        self.recent.push_back(Frame { rms, hiss, voiced });
        self.follow_floor();
        self.frames += 1;

        let least = self.least_speech();
        let (floor, hiss_floor) = (self.floor.rms(), self.hiss_floor.rms());
        let first = self.frames - self.recent.len();
        let from = self.sound_end.unwrap_or(0).max(first);
        let mut run = 0;
        for frame in from..self.frames {
            if self.recent[frame - first].rms < least {
                run = 0;
                continue;
            }
            run += 1;
            let continues = self.sound_end.is_some_and(|end| frame - end <= CONTINUES);
            if run >= LEAST_RUN || continues {
                let new = (frame + 1 - run).max(self.sound_end.unwrap_or(0));
                if !continues {
                    self.stretch = new;
                }
                self.sound_end = Some(frame + 1);
                let Some(talk) = &mut self.talk else {
                    continue;
                };
                for frame in new..=frame {
                    let at = frame - first;
                    let heard = self.recent[at];
                    let second = self.recent.iter().take(at + 1);
                    let loudest = second.clone().map(|f| f.rms).fold(0.0, f32::max);
                    let loudest_hiss = second.map(|f| f.hiss).fold(0.0, f32::max);
                    let over = heard.rms * heard.rms - floor * floor;
                    let hisses = heard.hiss >= hiss_floor * HISS_OVER
                        && heard.hiss >= loudest_hiss * CLEARLY
                        && heard.hiss * heard.hiss >= over * HISS_SHARE;
                    talk.judge(frame, heard, loudest, least, hisses);
                }
            }
        }
        let whisper = (self.floor.rms() * WHISPER_OVER_FLOOR).clamp(LEAST_WHISPER, ALWAYS_SPEECH);
        if let Some(talk) = &mut self.talk {
            talk.listen_for_whisper(self.frames - 1, rms, whisper);
        }
        self.new_speech()
    }

    /// The sound beside a voice that was not counted yet.
    fn new_speech(&mut self) -> Option<Range<usize>> {
        let sound_end = self.sound_end?;
        let (start, end) = match &self.talk {
            Some(talk) => {
                let voice = talk.voice.as_ref()?;
                let until = voice.end + AFTER_VOICE_FRAMES;
                let start = if self.stretch > voice.end {
                    self.stretch
                } else {
                    let soft = voice.start.saturating_sub(BEFORE_VOICE_FRAMES);
                    voice.start.min(self.stretch.max(soft))
                };
                (start, sound_end.min(until))
            }
            None => (self.stretch, sound_end),
        };
        let start = start.max(self.end.unwrap_or(0));
        if start >= end {
            return None;
        }
        self.end = Some(end);
        Some(start..end)
    }

    fn follow_floor(&mut self) {
        if self.frames.is_multiple_of(FLOOR_BLOCK_FRAMES) {
            self.floor.next_block();
            self.hiss_floor.next_block();
        }
        if self.awake > 0 || self.recent.back().is_some_and(|f| f.rms > DIGITAL_SILENCE) {
            self.awake += 1;
        }
        if self.awake < FLOOR_FRAMES {
            return;
        }
        let newest = self.recent.iter().rev().take(FLOOR_FRAMES);
        self.floor.follow(newest.clone().map(|f| f.rms));
        self.hiss_floor.follow(newest.map(|f| f.hiss));
    }

    /// The RMS from which on a frame stands out.
    fn least_speech(&self) -> f32 {
        let most = if self.frames <= SETTLING_FRAMES {
            ALWAYS_SPEECH_AT_FIRST
        } else {
            ALWAYS_SPEECH
        };
        (self.floor.rms() * OVER_FLOOR).clamp(LEAST_SPEECH, most)
    }
}

/// The part of a whole recording from the first speech to the last. `None` when nobody speaks.
pub fn speech_range(samples: &[f32]) -> Option<Range<usize>> {
    VoiceTracker::new().push(samples)
}

/// Like [`speech_range`] for sound that holds a voice already, such as a piece of a dictation:
/// from the first sound that stands out from the room to the last.
pub fn sound_range(samples: &[f32]) -> Option<Range<usize>> {
    let mut voice = VoiceTracker {
        talk: None,
        ..VoiceTracker::new()
    };
    voice.push(samples)
}

/// Whether `text` is what a recognizer writes for a noise. It hears a word in nearly every sound
/// that is raised to the loudness of a voice, and it is one of these.
pub fn is_guess_for_a_noise(text: &str) -> bool {
    let words = || {
        text.split_whitespace()
            .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|word| !word.is_empty())
    };
    let guess = |word: &str| {
        [
            "ah", "bye", "hm", "hmm", "mhm", "mm", "mm-hmm", "oh", "ok", "okay", "so", "thank",
            "the", "uh", "um", "yeah", "you",
        ]
        .iter()
        .any(|guess| word.eq_ignore_ascii_case(guess))
    };
    words().all(guess)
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

    let mut filter = HighPass::new(HIGH_PASS_HZ);
    let sound: Vec<f32> = samples
        .iter()
        .map(|&s| filter.pass(f64::from(if s.is_finite() { s } else { 0.0 })) as f32)
        .collect();
    let halved: Vec<f32> = sound.as_chunks().0.iter().map(|[a, b]| a + b).collect();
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
        if halved
            .get(start / 2..start / 2 + REPEAT_SAMPLES)
            .is_some_and(|here| period(here).is_some())
        {
            repeating += 1;
            if repeating >= LEAST_FRAMES {
                return true;
            }
        }
    }
    false
}

/// How often vocal cords open, 70 to 400 Hz, as samples between two times. At half the rate this
/// is as easy to tell, and takes a quarter of the time.
const PERIODS: Range<usize> = SAMPLE_RATE as usize / 2 / 400..SAMPLE_RATE as usize / 2 / 70;
const REPEAT_WINDOW: usize = 4 * VOICE_FRAME_SAMPLES / 2;
/// What `period` listens to, each sample the sum of two.
const REPEAT_SAMPLES: usize = REPEAT_WINDOW + PERIODS.end;

fn energy(part: &[f32]) -> f32 {
    dot(part, part)
}

/// In eight sums side by side, which the processor adds up at once.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0f32; 8];
    let ((a, a_rest), (b, b_rest)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    let rest: f32 = a_rest.iter().zip(b_rest).map(|(a, b)| a * b).sum();
    for (a, b) in a.iter().zip(b) {
        for i in 0..8 {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().sum::<f32>() + rest
}

/// The time after which these `REPEAT_SAMPLES` repeat themselves, in samples, when that is as
/// often as vocal cords open.
fn period(here: &[f32]) -> Option<usize> {
    const ALIKE: f32 = 0.6;
    let window = &here[..REPEAT_WINDOW];
    let own = energy(window);
    if own < 4.0 * LEAST_SPEECH * LEAST_SPEECH * REPEAT_WINDOW as f32 {
        return None;
    }
    let mut energy_later = energy(&here[PERIODS.start..PERIODS.start + REPEAT_WINDOW]);
    let mut alike = |period: usize| {
        let later = &here[period..period + REPEAT_WINDOW];
        let product = dot(window, later);
        let alike = product / (own * energy_later).sqrt().max(f32::MIN_POSITIVE);
        if let Some(next) = here.get(period + REPEAT_WINDOW) {
            energy_later = (energy_later + next * next - later[0] * later[0]).max(0.0);
        }
        alike
    };
    let (alike, period) = PERIODS
        .map(|period| (alike(period), period))
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    // At either end the sound is only slow, not repeating.
    (alike > ALIKE && period > PERIODS.start && period + 1 < PERIODS.end).then_some(period)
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
    fn new(hz: f64) -> Self {
        let w = std::f64::consts::TAU * hz / f64::from(SAMPLE_RATE);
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
    fn a_loud_voice_is_speech_even_without_a_quiet_moment_beside_it() {
        let steady: Vec<f32> = (0..1_000 * MS)
            .map(|i| 0.1 * (std::f32::consts::TAU * 220.0 * i as f32 / 16_000.0).sin())
            .collect();
        assert_eq!(speech_range(&steady), Some(0..1_000 * MS));
        assert_eq!(speech_range(&room(1_000, db(-20.0))), None);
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

    /// A room whose sound comes from `hz` and below, never quite even.
    fn low_room(ms: usize, rms: f32, hz: f32) -> Vec<f32> {
        let keep = (-std::f32::consts::TAU * hz / 16_000.0).exp();
        let mut low = 0.0;
        let sound: Vec<f32> = room(ms, 1.0)
            .into_iter()
            .map(|s| {
                low = low * keep + s * (1.0 - keep);
                low
            })
            .collect();
        let own = (energy(&sound) / sound.len() as f32).sqrt();
        sound.iter().map(|s| s * rms / own).collect()
    }

    /// The end of "veils" in a quiet room: a vowel that fades away over 600 ms, 260 ms in which
    /// hardly anything sounds, then `after`. Returns the tracker 300 ms later, and where `after`
    /// ended.
    fn after_a_fading_vowel(after: Vec<f32>) -> (VoiceTracker, usize) {
        let fades = |i: usize| db(-32.0 * i as f32 / (600 * MS) as f32);
        let vowel = (0..600 * MS).map(|i| {
            let tone = |hz: f32| (std::f32::consts::TAU * hz * i as f32 / 16_000.0).sin();
            db(-26.0) * fades(i) * (tone(190.0) + 0.6 * tone(570.0))
        });
        let before = [silence(300), talk(880, db(-26.0)), vowel.collect()].concat();
        let said = [before, silence(260), after].concat();
        let end = said.len() / MS;
        let mut voice = VoiceTracker::new();
        let sound = [said, silence(300)].concat();
        voice.push(&over(&low_room(end + 300, db(-68.0), 300.0), &sound));
        (voice, end)
    }

    #[test]
    fn a_soft_s_after_a_vowel_that_fades_away_belongs_to_the_word() {
        // Two differences leave the top of the sound.
        let mut hiss = room(50, 1.0);
        for _ in 0..2 {
            for i in (1..hiss.len()).rev() {
                hiss[i] -= hiss[i - 1];
            }
        }
        let own = (energy(&hiss) / hiss.len() as f32).sqrt();
        let hiss = hiss.iter().map(|s| s * db(-46.0) / own).collect();
        let (voice, end) = after_a_fading_vowel(hiss);
        let words_end = voice.words_end().unwrap();
        assert!(near(words_end, end) && words_end >= end * MS, "{words_end}");
        assert!(voice.since_talk().unwrap() <= 310 * MS, "{voice:?}");
    }

    #[test]
    fn a_breath_after_a_vowel_that_fades_away_is_no_word() {
        let (voice, end) = after_a_fading_vowel(low_room(300, db(-56.0), 1_500.0));
        assert!(voice.end().unwrap() >= end * MS, "in doubt sound counts");
        let words_end = voice.words_end().unwrap();
        assert!(words_end <= (end - 300) * MS, "{}", words_end / MS);
    }

    /// `sound` heard as it comes. Whether anybody spoke, and for how much of it, in percent,
    /// somebody seemed to talk.
    fn heard(sound: &[f32]) -> (bool, usize) {
        let mut voice = VoiceTracker::new();
        let mut talking = 0;
        for part in sound.chunks(240) {
            voice.push(part);
            talking += usize::from(voice.since_talk().is_some_and(|quiet| quiet < 100 * MS));
        }
        (voice.end().is_some(), talking * 24_000 / sound.len())
    }

    #[test]
    fn a_room_in_which_nobody_speaks_holds_no_speech() {
        const LONG: usize = 9_000;
        let swell = |every_ms: usize| {
            move |i: usize| {
                let turn = std::f32::consts::PI * i as f32 / (every_ms * MS) as f32;
                turn.sin().powi(2)
            }
        };
        let shaped = |sound: Vec<f32>, how: &dyn Fn(usize) -> f32| -> Vec<f32> {
            sound.iter().enumerate().map(|(i, s)| s * how(i)).collect()
        };
        let tone = |hz: f32, i: usize| (std::f32::consts::TAU * hz * i as f32 / 16_000.0).sin();
        for level in [-68.0, -52.0, -36.0] {
            let rms = db(level);
            let mut keys = vec![0.0; LONG * MS];
            for key in 0..52 {
                let at = (100 + key * 163 + (key * key * 37) % 90) * MS;
                let fades = |i: usize| (-(i as f32) / (8 * MS) as f32).exp();
                let press = shaped(low_room(45, 3.0 * rms, 1_500.0), &fades);
                for (s, press) in keys[at..].iter_mut().zip(press) {
                    *s += press;
                }
            }
            let hum = (0..LONG * MS).map(|i| rms * (tone(50.0, i) + 0.6 * tone(150.0, i)));
            let noises = [
                ("air", low_room(LONG, rms, 200.0)),
                ("hiss", room(LONG, rms)),
                (
                    "fan",
                    over(
                        &low_room(LONG, rms, 300.0),
                        &(0..LONG * MS)
                            .map(|i| 0.4 * rms * tone(118.0, i))
                            .collect::<Vec<_>>(),
                    ),
                ),
                ("hum", hum.collect()),
                (
                    "breath",
                    shaped(low_room(LONG, rms, 1_200.0), &swell(1_600)),
                ),
                ("cars", shaped(low_room(LONG, rms, 500.0), &swell(7_000))),
                ("keys", keys),
            ];
            for (name, noise) in noises {
                let sound = over(&low_room(LONG, db(-80.0), 400.0), &noise);
                assert_eq!(heard(&sound), (false, 0), "{name} at {level} dBFS");
            }
        }
    }

    #[test]
    fn the_room_after_the_last_word_is_not_speech() {
        let said = [silence(500), talk(2_200, db(-30.0)), silence(12_000)].concat();
        let sound = over(&low_room(14_700, db(-52.0), 300.0), &said);
        let found = speech_range(&sound).expect("speech");
        assert!(found.end <= 3_500 * MS, "speech until {}", found.end / MS);
        let (_, talking) = heard(&sound);
        assert!(talking <= 100 * 2_600 / 14_700, "{talking} percent");
        let mut voice = VoiceTracker::new();
        voice.push(&sound);
        assert!(
            near(voice.words_end().unwrap(), 2_700),
            "{:?}",
            voice.words_end()
        );
    }

    #[test]
    fn a_whisper_that_comes_in_syllables_is_speech_from_its_first_word_on() {
        let whisper: Vec<f32> = room(2_200, db(-42.0))
            .iter()
            .enumerate()
            .map(|(i, s)| if i % (220 * MS) < 150 * MS { *s } else { 0.0 })
            .collect();
        let said = [silence(800), whisper, silence(900)].concat();
        let found = speech_range(&over(&room(3_900, db(-68.0)), &said)).expect("speech");
        assert!(
            near(found.start, 800) && near(found.end, 2_940),
            "{found:?}"
        );
    }

    /// One syllable with a vowel of `voiced_ms` between two breathy consonants: "six".
    fn short_word(voiced_ms: usize, hz: f32, rms: f32) -> Vec<f32> {
        let vowel = (0..voiced_ms * MS).map(|i| {
            let tone =
                |times: f32| (std::f32::consts::TAU * hz * times * i as f32 / 16_000.0).sin();
            rms * 2f32.sqrt() * (0.6 * tone(1.0) + 0.6 * tone(2.0) + 0.5 * tone(5.0))
        });
        let hiss = |ms| room(ms, rms * 0.5);
        [hiss(90), vowel.collect(), silence(30), hiss(80)].concat()
    }

    #[test]
    fn a_word_with_a_short_vowel_is_speech_also_after_a_long_pause() {
        for hz in [85.0, 120.0, 210.0] {
            for level in [-20.0, -32.0] {
                let word = short_word(85, hz, db(level));
                let one = [silence(500), word.clone(), silence(400)].concat();
                let ms = one.len() / MS;
                let found = speech_range(&over(&room(ms, db(-68.0)), &one));
                let found = found.unwrap_or_else(|| panic!("{hz} Hz at {level} dBFS"));
                assert!(near(found.start, 500), "{hz} Hz at {level} dBFS: {found:?}");
                let after = [talk(880, db(-26.0)), silence(4_000), word, silence(400)].concat();
                let ms = after.len() / MS;
                let mut voice = VoiceTracker::new();
                voice.push(&over(&room(ms, db(-68.0)), &after));
                assert!(voice.end().unwrap() > 4_900 * MS, "{hz} Hz at {level} dBFS");
            }
        }
    }

    #[test]
    fn a_word_that_is_all_breath_is_a_loud_sound_and_a_click_is_none() {
        let said = [silence(500), room(180, db(-30.0)), silence(400)].concat();
        let mut voice = VoiceTracker::new();
        voice.push(&over(&room(1_080, db(-68.0)), &said));
        assert_eq!(voice.end(), None);
        let sound = voice.loud_sound().expect("a loud sound");
        assert!(near(sound.start, 500) && near(sound.end, 680), "{sound:?}");
        for said in [
            vec![],
            [silence(500), room(30, db(-20.0)), silence(400)].concat(),
        ] {
            let mut voice = VoiceTracker::new();
            voice.push(&over(&room(said.len() / MS, db(-68.0)), &said));
            assert_eq!(voice.loud_sound(), None);
        }
    }

    #[test]
    fn a_guess_for_a_noise_is_told_from_a_word() {
        for guess in ["Yeah.", "Thank you.", "", "Okay", "Mm-hmm.", "Yeah, yeah."] {
            assert!(is_guess_for_a_noise(guess), "{guess}");
        }
        for word in ["Thanks.", "Stop.", "Six.", "No.", "Thank him.", "Ja."] {
            assert!(!is_guess_for_a_noise(word), "{word}");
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
