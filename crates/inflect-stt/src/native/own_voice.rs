//! Hears who speaks when in a dictation, so that the recognizer gets only the user's words.
//! `inflect_core::own_voice` decides who the user is and which sound to leave out.

use super::*;
use inflect_core::own_voice::{Turn, Voices, remember, silenced, voices, without};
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
pub(super) type LoadedVoiceModel = Arc<OnceLock<VoiceModel>>;

/// How the user sounds, from the dictations in which nobody else spoke. It is in memory only.
#[derive(Clone, Default)]
pub(super) struct KnownVoice(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    sound: Vec<f32>,
    /// There is more in `sound` than whoever keeps it was told.
    news: bool,
}

impl KnownVoice {
    fn lock(&self) -> std::sync::MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn set(&self, sound: Vec<f32>) {
        *self.lock() = Known { sound, news: false };
    }

    fn remember(&self, alone: &[f32]) {
        let mut known = self.lock();
        remember(&mut known.sound, alone);
        known.news = true;
    }

    pub(super) fn news(&self) -> Option<Vec<f32>> {
        let mut known = self.lock();
        std::mem::take(&mut known.news).then(|| known.sound.clone())
    }
}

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
            .voices(&[0.0; WARM_UP_SILENCE_SAMPLES * 4], &[], &[]);
        Ok(voices)
    }

    /// Starts to listen to one dictation.
    fn listen(&self, known: KnownVoice) -> Result<Listener> {
        let mut speakers = self.speakers()?;
        let (sound_tx, sound_rx) = mpsc::channel::<Look>();
        let (found_tx, found_rx) = mpsc::channel();
        thread::Builder::new()
            .name("inflect-stt-own-voice".to_owned())
            .spawn(move || {
                // Where only others speak, as the look before found.
                let mut others = Vec::new();
                for look in sound_rx {
                    let known = known.lock().sound.clone();
                    let heard = look.start..look.end();
                    let settled: Vec<_> = clipped(&others, &heard)
                        .map(|part| shifted(&part, |at| at - look.start))
                        .collect();
                    let voices = speakers.voices(&look.sound, &known, &settled);
                    let found = voices.iter().flat_map(|voices| &voices.others);
                    others = found
                        .map(|part| shifted(part, |at| at + look.start))
                        .collect();
                    if found_tx.send((look.start, look.end(), voices)).is_err() {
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
    model: LoadedVoiceModel,
    known: KnownVoice,
    /// From the first look after the speaker model is loaded.
    listener: Option<Listener>,
    heard: Heard,
}

impl OwnVoice {
    pub(super) fn new(model: LoadedVoiceModel, known: KnownVoice) -> Self {
        Self {
            model,
            known,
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
            let model = self.model.get();
            self.listener = model.and_then(|model| model.listen(self.known.clone()).ok());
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
                Ok((start, end, voices)) => {
                    listener.open -= 1;
                    self.heard.learn(start, end, voices);
                }
                Err(RecvTimeoutError::Timeout) if !enough() => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => listener.open = 0,
            }
        }
        !clipped(&self.heard.others, part).eq(before)
    }

    /// `samples`, which start at sample `start` of the dictation, without the others and with
    /// little of the silence in their place. Only for a decode that needs no times.
    pub(super) fn users_words<'a>(&self, samples: &'a [f32], start: usize) -> Cow<'a, [f32]> {
        without(samples, start, &self.heard.others)
    }

    /// `samples`, which start at sample `start` of the dictation, without the others.
    pub(super) fn only_user<'a>(&self, samples: &'a [f32], start: usize) -> Cow<'a, [f32]> {
        silenced(samples, start, &self.heard.others)
    }

    /// The dictation is over. When nobody but the user spoke in it, that is how they sound.
    pub(super) fn end(self) {
        let heard_all = self.listener.is_some_and(|listener| listener.open == 0);
        if let Some(alone) = self.heard.alone.filter(|_| heard_all) {
            self.known.remember(&alone);
        }
    }
}

/// The start and end of the sound a look heard, and who speaks in it. `None` when the model
/// failed.
type Found = (usize, usize, Option<Voices>);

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
    fn voices(&mut self, sound: &[f32], known: &[f32], settled: &[Range<usize>]) -> Option<Voices> {
        voices(sound, known, settled, |sound| {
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
    /// Some of what was said, while one voice said everything.
    alone: Option<Vec<f32>>,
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

    /// Takes in who speaks between `start` and `end`, counted from `start`. What is known about
    /// other sound stays, and where the model failed everything does.
    fn learn(&mut self, start: usize, end: usize, found: Option<Voices>) {
        let (found, alone) = found.map_or((None, None), |v| (Some(v.others), v.alone));
        // A look at a later part cannot say that nobody else spoke before it.
        if start == 0 || self.alone.is_some() {
            self.alone = alone;
        }
        let Some(found) = found else {
            return;
        };
        let mut now: Vec<_> = clipped(&self.others, &(0..start)).collect();
        now.extend(found.iter().map(|part| shifted(part, |at| at + start)));
        now.extend(clipped(&self.others, &(end..usize::MAX)));
        self.others = now;
    }
}

fn shifted(part: &Range<usize>, by: impl Fn(usize) -> usize) -> Range<usize> {
    by(part.start)..by(part.end)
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

    fn others(others: Vec<Range<usize>>) -> Option<Voices> {
        Some(Voices {
            others,
            alone: None,
        })
    }

    fn alone(sound: &[f32]) -> Option<Voices> {
        Some(Voices {
            others: Vec::new(),
            alone: Some(sound.to_vec()),
        })
    }

    /// What is known of the user after a dictation with these looks.
    fn known_after(looks: Vec<(usize, Option<Voices>)>, open: usize) -> usize {
        let known = KnownVoice::default();
        let mut own_voice = OwnVoice::new(LoadedVoiceModel::default(), known.clone());
        own_voice.listener = Some(Listener {
            looks: mpsc::channel().0,
            found: mpsc::channel().1,
            open,
        });
        for (start, found) in looks {
            own_voice.heard.learn(start, start + 20 * SECOND, found);
        }
        own_voice.end();
        let news = known.news();
        assert_eq!(known.news(), None, "told once");
        news.map_or(0, |sound| sound.len())
    }

    #[test]
    fn only_a_dictation_without_anybody_else_says_how_the_user_sounds() {
        let one = || alone(&[0.1; SECOND]);
        let two = || others(vec![0..SECOND]);
        assert_eq!(known_after(vec![(0, one())], 0), SECOND);
        // A later look heard all of it, so what an earlier one said does not count.
        assert_eq!(known_after(vec![(0, two()), (0, one())], 0), SECOND);
        assert_eq!(known_after(vec![(0, one()), (SECOND, one())], 0), SECOND);
        for looks in [
            vec![],
            vec![(0, two())],
            vec![(0, None)],
            vec![(0, one()), (0, two())],
            vec![(0, one()), (SECOND, two())],
            vec![(0, one()), (SECOND, None)],
            vec![(0, two()), (SECOND, one())],
        ] {
            let what = format!("{:?}", looks.iter().map(|l| l.0).collect::<Vec<_>>());
            assert_eq!(known_after(looks, 0), 0, "{what}");
        }
        assert_eq!(known_after(vec![(0, one())], 1), 0, "a look is not done");
    }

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
            others(vec![SECOND..2 * SECOND, 7 * SECOND..9 * SECOND]),
        );
        heard.learn(
            5 * SECOND,
            12 * SECOND,
            others(vec![6 * SECOND..7 * SECOND]),
        );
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
        let mut own_voice = OwnVoice::new(LoadedVoiceModel::default(), KnownVoice::default());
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
            .send((look.start, look.end(), others(vec![other])))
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
