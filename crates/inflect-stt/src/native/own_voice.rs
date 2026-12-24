//! Hears who speaks when in a dictation, so that the recognizer gets only the user's words.
//! `inflect_core::own_voice` decides who the user is and which sound to leave out.

use super::*;
use inflect_core::own_voice::{Turn, others, silenced};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::OnceLock;
use std::time::Duration;
use transcribe_cpp::{
    DiarizeExtension, DiarizeOptions, DiarizeSession, Nemotron3DiarDiarizeOptions,
    Nemotron3DiarPreset,
};

/// The most sound one look hears. The model takes up to 27.2 s in a single pass.
const WINDOW_MS: u32 = 27_000;
/// After this much sound without a look one is due, whether or not anybody pauses. With a
/// television on, nobody does.
const OVERDUE_MS: u32 = 20_000;
/// The least sound that can hold two people.
const LEAST_MS: u32 = 1_500;

/// The speaker model, once it is loaded.
pub(super) type Voices = Arc<OnceLock<VoiceModel>>;

/// The speaker model, loaded beside the speech model.
pub(super) struct VoiceModel {
    model: Model,
}

impl VoiceModel {
    pub(super) fn load(path: &Path, config: &NativeConfig) -> Result<Self> {
        let model = load_model_raw(path, config)?;
        let voices = Self { model };
        // The first pass compiles the shaders. No dictation is to wait for that.
        let _ = voices
            .speakers()?
            .others(&[0.0; WARM_UP_SILENCE_SAMPLES * 4]);
        Ok(voices)
    }

    /// Starts to listen to one dictation.
    fn listen(&self) -> Result<Listener> {
        let mut speakers = self.speakers()?;
        let (sound_tx, sound_rx) = mpsc::channel::<Look>();
        let (found_tx, found_rx) = mpsc::channel();
        thread::Builder::new()
            .name("inflect-stt-own-voice".to_owned())
            .spawn(move || {
                for look in sound_rx {
                    let others = speakers.others(&look.sound);
                    if found_tx.send((look.start, look.end(), others)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|err| InflectError::Stt(format!("failed to spawn speaker thread: {err}")))?;
        Ok(Listener {
            looks: sound_tx,
            found: found_rx,
            open: 0,
        })
    }

    fn speakers(&self) -> Result<Speakers> {
        let session = self
            .model
            .diarize_session()
            .map_err(|err| InflectError::Stt(format!("speaker session init failed: {err}")))?;
        let mut options = DiarizeOptions::default();
        let preset = Nemotron3DiarDiarizeOptions {
            preset: Some(Nemotron3DiarPreset::VeryHighLatency),
        };
        options.family = Some(DiarizeExtension::Nemotron3Diar(preset));
        Ok(Speakers { session, options })
    }
}

/// Listens to one dictation with the speaker model, on a thread of its own, so that nobody has
/// to wait for it who cannot.
struct Listener {
    looks: Sender<Look>,
    found: Receiver<Found>,
    /// Looks not answered yet.
    open: usize,
}

/// Follows one dictation.
pub(super) struct OwnVoice {
    voices: Voices,
    /// From the first look after the speaker model is loaded.
    listener: Option<Listener>,
    heard: Heard,
}

impl OwnVoice {
    pub(super) fn new(voices: Voices) -> Self {
        Self {
            voices,
            listener: None,
            heard: Heard::default(),
        }
    }

    pub(super) fn hear(&mut self, samples: &[f32]) {
        self.heard.hear(samples);
        if self.heard.overdue() {
            self.look(self.heard.end());
        }
    }

    /// Begins to listen to who speaks up to sample `end` of the dictation.
    pub(super) fn look(&mut self, end: usize) {
        if self.listener.is_none() {
            self.listener = self.voices.get().and_then(|voices| voices.listen().ok());
        }
        if let Some(listener) = &mut self.listener
            && let Some(look) = self.heard.look(end)
            && listener.looks.send(look).is_ok()
        {
            listener.open += 1;
        }
    }

    /// Waits for the looks under way, until `enough` says not to. Returns whether they changed
    /// what is known about `part` of the dictation.
    pub(super) fn learn(&mut self, part: &Range<usize>, enough: impl Fn() -> bool) -> bool {
        let Some(listener) = &mut self.listener else {
            return false;
        };
        let before: Vec<_> = clipped(&self.heard.others, part).collect();
        while listener.open > 0 {
            match listener.found.recv_timeout(Duration::from_millis(2)) {
                Ok((start, end, others)) => {
                    listener.open -= 1;
                    self.heard.learn(start, end, others);
                }
                Err(RecvTimeoutError::Timeout) if !enough() => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => listener.open = 0,
            }
        }
        !clipped(&self.heard.others, part).eq(before)
    }

    /// `samples`, which start at sample `start` of the dictation, without the others.
    pub(super) fn only_user<'a>(&self, samples: &'a [f32], start: usize) -> Cow<'a, [f32]> {
        silenced(samples, start, &self.heard.others)
    }
}

/// The start and end of the sound a look heard, and where in it only others speak. `None` when
/// the model failed.
type Found = (usize, usize, Option<Vec<Range<usize>>>);

/// Sound to listen to, from sample `start` of the dictation on.
struct Look {
    start: usize,
    sound: Vec<f32>,
}

impl Look {
    fn end(&self) -> usize {
        self.start + self.sound.len()
    }
}

struct Speakers {
    session: DiarizeSession,
    options: DiarizeOptions,
}

impl Speakers {
    fn others(&mut self, sound: &[f32]) -> Option<Vec<Range<usize>>> {
        others(sound, |sound| {
            // As the recognizer hears it. Unraised, somebody 40 dB softer than the user was no
            // voice to the speaker model, while the recognizer wrote every word.
            let segments = self
                .session
                .run(&raise_soft_speech(sound), &self.options)
                .ok()?;
            let turns = segments.iter().map(|segment| Turn {
                voice: segment.speaker_id.unsigned_abs(),
                start: ms_to_samples(clamp_ms(segment.t0_ms)),
                end: ms_to_samples(clamp_ms(segment.t1_ms)),
            });
            Some(turns.collect())
        })
    }
}

/// The newest sound of a dictation and what is known about it.
#[derive(Default)]
struct Heard {
    /// At least the last `WINDOW_MS`, once there is that much.
    sound: Vec<f32>,
    /// Where `sound` starts in the dictation.
    first: usize,
    /// Up to where the last look heard.
    looked: usize,
    /// Where only others speak, in samples of the dictation, in order.
    others: Vec<Range<usize>>,
}

impl Heard {
    fn hear(&mut self, samples: &[f32]) {
        let most = ms_to_samples(WINDOW_MS);
        if self.sound.len() >= 2 * most {
            let old = self.sound.len() - most;
            self.sound.drain(..old);
            self.first += old;
        }
        self.sound.extend_from_slice(samples);
    }

    fn end(&self) -> usize {
        self.first + self.sound.len()
    }

    fn overdue(&self) -> bool {
        self.end() - self.looked >= ms_to_samples(OVERDUE_MS)
    }

    /// The newest sound up to `end`, unless a look heard it already.
    fn look(&mut self, end: usize) -> Option<Look> {
        let end = end.min(self.end());
        let start = end.saturating_sub(ms_to_samples(WINDOW_MS)).max(self.first);
        if end <= self.looked || end - start < ms_to_samples(LEAST_MS) {
            return None;
        }
        self.looked = end;
        Some(Look {
            start,
            sound: self.sound[start - self.first..end - self.first].to_vec(),
        })
    }

    /// Takes in where only others speak, counted from `start`. What is known about other sound
    /// stays, and where the model failed everything does.
    fn learn(&mut self, start: usize, end: usize, found: Option<Vec<Range<usize>>>) {
        let Some(found) = found else {
            return;
        };
        let mut now: Vec<_> = clipped(&self.others, &(0..start)).collect();
        now.extend(
            found
                .iter()
                .map(|part| part.start + start..part.end + start),
        );
        now.extend(clipped(&self.others, &(end..usize::MAX)));
        self.others = now;
    }
}

fn clipped(parts: &[Range<usize>], to: &Range<usize>) -> impl Iterator<Item = Range<usize>> {
    parts
        .iter()
        .map(|part| part.start.max(to.start)..part.end.min(to.end))
        .filter(|part| !part.is_empty())
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    const SECOND: usize = 16_000;

    #[test]
    fn sound_is_looked_at_once_and_a_moment_of_it_not_at_all() {
        let mut heard = Heard::default();
        heard.hear(&vec![0.1; SECOND]);
        assert!(heard.look(SECOND).is_none());
        heard.hear(&vec![0.1; 2 * SECOND]);
        let look = heard.look(4 * SECOND).expect("three seconds");
        assert_eq!((look.start, look.end()), (0, 3 * SECOND));
        assert!(heard.look(3 * SECOND).is_none());
    }

    #[test]
    fn a_later_look_replaces_what_an_earlier_one_found_in_the_same_sound() {
        let mut heard = Heard::default();
        heard.learn(
            0,
            10 * SECOND,
            Some(vec![SECOND..2 * SECOND, 7 * SECOND..9 * SECOND]),
        );
        heard.learn(5 * SECOND, 12 * SECOND, Some(vec![6 * SECOND..7 * SECOND]));
        let known = [SECOND..2 * SECOND, 11 * SECOND..12 * SECOND];
        assert_eq!(heard.others, known);
        heard.learn(0, 12 * SECOND, None);
        assert_eq!(heard.others, known);
    }

    #[test]
    fn a_long_dictation_is_heard_in_windows() {
        let mut heard = Heard::default();
        let mut windows = Vec::new();
        for _ in 0..100 {
            heard.hear(&vec![0.1; SECOND]);
            if heard.overdue() {
                let look = heard.look(heard.end()).expect("overdue");
                windows.push((look.start / SECOND, look.end() / SECOND));
            }
        }
        assert_eq!(windows, [(0, 20), (13, 40), (33, 60), (53, 80), (73, 100)]);
        assert!(heard.sound.len() <= 55 * SECOND);
    }

    #[test]
    fn nobody_waits_for_a_look_longer_than_they_can() {
        let (looks, sound) = mpsc::channel();
        let (found_tx, found) = mpsc::channel();
        let mut own_voice = OwnVoice::new(Voices::default());
        let part = 0..3 * SECOND;
        own_voice.hear(&vec![0.5; 3 * SECOND]);
        // The speaker model is not loaded yet. What it missed until then it hears later.
        own_voice.look(3 * SECOND);
        assert!(!own_voice.learn(&part, || false));
        own_voice.listener = Some(Listener {
            looks,
            found,
            open: 0,
        });
        own_voice.look(3 * SECOND);
        assert!(!own_voice.learn(&part, || true));
        let look = sound.recv().unwrap();
        let other = SECOND..2 * SECOND;
        found_tx
            .send((look.start, look.end(), Some(vec![other])))
            .unwrap();
        assert!(
            own_voice.learn(&part, || false),
            "a late answer still counts"
        );
        assert_eq!(
            own_voice.only_user(&[0.5; 100], SECOND + 8_000)[..],
            [0.0; 100]
        );
        assert!(!own_voice.learn(&part, || false));
    }
}
