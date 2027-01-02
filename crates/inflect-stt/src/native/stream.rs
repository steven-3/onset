//! Streams for [`super::NativeSttEngine`]: the thread that owns the recognizer session while
//! a dictation is in flight, clause commits at pauses, decoding ahead of release, and live
//! previews while the speaker talks.

use super::*;
use crate::vad::frame_rms;
use std::time::Duration;

/// How long the speaker must be quiet before the unsent audio is decoded ahead of release.
const QUIET_BEFORE_DECODE_MS: u32 = 60;
/// Least time between the starts of two live previews.
const PREVIEW_INTERVAL: Duration = Duration::from_millis(400);
/// Time to the next preview after one that showed nothing new, which usually means the
/// newest word was not finished.
const PREVIEW_RETRY: Duration = Duration::from_millis(150);
/// Quiet after which a live preview gives the recognizer up, so that the decode at the pause,
/// or at a release, never waits for it.
const PREVIEW_YIELD_QUIET_MS: u32 = QUIET_BEFORE_DECODE_MS;
/// Most audio a preview decodes, counting the silence after it. A release waits for the part
/// of a preview in flight that cannot be cancelled, the encoder among it: on an M4 about 10 ms
/// up to 1.25 s of audio, and 18 to 20 ms from 1.35 s to 2 s. A preview catches up with speech
/// that outgrew its window in pieces of this length.
const PREVIEW_MAX_AUDIO_MS: u32 = 1_250;
/// A word leaves the preview window once two previews of the window agree on it and the
/// speaker has gone on this long past its end, so the recognizer heard what follows it.
const PREVIEW_KEEP_MS: u32 = 300;
/// Speech in a window after which a preview moves it past the words it heard without waiting
/// for the next preview to agree.
const PREVIEW_PATIENCE_MS: u32 = 800;
/// Silence a preview hears after the speech. A preview's last word is not shown until a later
/// one agrees and its full stop is left out, so it needs far less than a decode that counts,
/// and every millisecond of audio adds to the wait at a release.
const PREVIEW_TAIL_MS: u32 = 50;
/// How far either way a new window start moves to the quietest 20 ms.
const PREVIEW_SNAP_MS: u32 = 60;
/// A word the speaker has gone on this long after was heard whole.
const PREVIEW_WHOLE_MS: u32 = 2 * PREVIEW_SNAP_MS;
/// Quiet after which the last word of a decode at a pause is over. Before that the lips may only
/// be closed for a "p" inside it, and the recognizer guesses the rest of the word.
const WORD_OVER_MS: u32 = 200;
/// The same when the last word is one of [`GUESSES`].
const GUESS_OVER_MS: u32 = 600;
/// What the recognizers write for a breath, for the beginning of a word and for the silence filled
/// in behind the speech. People say these too, so one of them shows once a word follows it, or once
/// nothing did for `GUESS_OVER_MS`.
const GUESSES: [&str; 16] = [
    "ah", "hmm", "mm", "mm-hmm", "no", "oh", "ok", "okay", "right", "so", "thank", "thanks", "uh",
    "um", "yeah", "you",
];
/// What can end a sentence or a part of one.
const END_MARKS: [char; 8] = ['.', '!', '?', ',', ';', ':', '\u{2026}', '\u{2014}'];
/// Silence the recognizer hears after the last speech. Only the first `QUIET_BEFORE_DECODE_MS`
/// of it is recorded audio, so a decode made ahead of release hears exactly what a decode at
/// release would. With less than this the recognizer's punctuation becomes erratic.
const TAIL_SILENCE_MS: u32 = 300;
/// Longest a release waits for who spoke once the words are there. After that every word stays.
/// A look takes about as long as the decode beside it, and longer only on a busy GPU.
const LATE_LOOK: Duration = Duration::from_millis(100);

pub(super) enum StreamStrategy {
    Native { parakeet_buffered: bool },
    PauseChunked(ClausePlan),
}

pub(super) struct ClausePlan {
    pub(super) chunk_cfg: PauseChunkConfig,
    pub(super) trim: Option<TrimConfig>,
    pub(super) decode_ahead: bool,
    pub(super) live_preview: bool,
    pub(super) sentence_commit_min_ms: Option<u32>,
}

pub(super) enum StreamCmd {
    Feed {
        samples: Vec<f32>,
        /// Where speech last ended in the stream, as of the end of these samples.
        speech_end: Option<usize>,
    },
    Names(Vec<String>),
    Finish {
        reply_tx: Sender<Result<Transcript>>,
        started_at: Instant,
    },
    Abort,
}

/// Decides which recognizer runs a caller may interrupt.
///
/// The cancel token is shared by the stream thread, which runs the recognizer, and the thread
/// that feeds it. Both touch the token only while holding this lock, so a cancel meant for one
/// run can never abort the next.
#[derive(Default)]
pub(super) struct RunGate {
    pub(super) state: Mutex<GateState>,
}

/// What a recognizer run is for, which decides who may interrupt it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RunKind {
    /// Decodes ahead of release at a pause. Worthless once speech resumes.
    Ahead,
    /// Shows the speaker their words. Gives way to every other decode.
    Preview,
    /// Its text will be delivered. Nothing interrupts it but closing the stream.
    Commit,
}

#[derive(Default)]
pub(super) struct GateState {
    pub(super) run: Option<RunKind>,
    /// The run hears again what the recognizer has words for already, on a PC where that takes
    /// long. The release takes those words.
    pub(super) again: bool,
    /// The key is up: no preview may start.
    pub(super) finishing: bool,
    pub(super) closing: bool,
}

impl RunGate {
    fn lock(&self) -> std::sync::MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Feeding side: speech resumed, so a run that decodes ahead is stale.
    fn speech_resumed(&self, cancel: &CancelToken) {
        let state = self.lock();
        if state.run == Some(RunKind::Ahead) {
            cancel.cancel();
        }
    }

    /// Feeding side: the speaker went quiet, and the decode at the pause will need the
    /// recognizer.
    fn speech_paused(&self, cancel: &CancelToken) {
        let state = self.lock();
        if state.run == Some(RunKind::Preview) {
            cancel.cancel();
        }
    }

    /// The key is up: stop a preview and start no other, so the release decode runs next.
    fn finishing(&self, cancel: &CancelToken) {
        let mut state = self.lock();
        state.finishing = true;
        if state.run == Some(RunKind::Preview) || state.again {
            cancel.cancel();
        }
    }

    /// The stream is being dropped: stop any run and refuse new ones.
    fn close(&self, cancel: &CancelToken) {
        let mut state = self.lock();
        state.closing = true;
        cancel.cancel();
    }
}

/// The stream thread's side of the [`RunGate`].
pub(super) struct RunControl {
    pub(super) gate: Arc<RunGate>,
    pub(super) cancel: CancelToken,
    pub(super) alive: Arc<AtomicBool>,
}

impl RunControl {
    /// Clears a stale cancel and marks a run as started. Returns `false` when the stream is
    /// closing or its engine was unloaded, in which case no run may start, and for a preview
    /// once the key is up.
    fn begin(&self, kind: RunKind) -> bool {
        let mut state = self.gate.lock();
        if state.closing
            || (kind == RunKind::Preview && state.finishing)
            || !self.alive.load(Ordering::SeqCst)
        {
            return false;
        }
        self.cancel.reset();
        // `unload` clears `alive` before it cancels, so a cancel that the reset above
        // swallowed is still seen here.
        if !self.alive.load(Ordering::SeqCst) {
            return false;
        }
        state.run = Some(kind);
        true
    }

    fn end(&self) {
        let mut state = self.gate.lock();
        state.run = None;
        state.again = false;
    }

    fn is_finishing(&self) -> bool {
        self.gate.lock().finishing
    }

    /// The run under way goes on to hear its sound once more, until the key comes up. Returns
    /// `false` when it is up.
    fn may_run_again(&self) -> bool {
        let mut state = self.gate.lock();
        state.again = !state.finishing;
        state.again
    }
}

/// Called after a stream's live text changes, on whichever thread changed it.
pub type LiveListener = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub(super) struct StreamSharedState {
    pub(super) live: LiveText,
    pub(super) listener: Option<LiveListener>,
    pub(super) error: Option<InflectError>,
}

/// Applies `change` to the live text. A change that alters it bumps its revision and tells the
/// listener, outside the lock. Returns whether it altered it.
fn update_live(shared: &Mutex<StreamSharedState>, change: impl FnOnce(&mut LiveText)) -> bool {
    let listener = {
        let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
        let before = guard.live.clone();
        change(&mut guard.live);
        if guard.live == before {
            return false;
        }
        guard.live.revision = before.revision + 1;
        guard.listener.clone()
    };
    if let Some(listener) = listener {
        listener();
    }
    true
}

/// Speech resumed: what a release would deliver is no longer known.
fn unsettle(shared: &Mutex<StreamSharedState>) {
    update_live(shared, |live| live.settled = None);
}

/// A decode of everything heard, made once the speaker went quiet.
fn settle(shared: &Mutex<StreamSharedState>, text: String) {
    update_live(shared, |live| {
        live.settled = (!text.is_empty()).then_some(text);
    });
}

/// Shows `text` as far as it is known: the recognizer puts a full stop before every silence, and
/// only the words that follow tell whether a sentence ended there.
fn show(shared: &Mutex<StreamSharedState>, text: &str) -> bool {
    let text = text.trim_end_matches(|c: char| END_MARKS.contains(&c) || c.is_whitespace());
    !text.is_empty() && update_live(shared, |live| live.shown = Some(text.to_owned()))
}

/// Shows what a preview heard. See [`steady`].
fn show_preview(shared: &Mutex<StreamSharedState>, text: &str) -> bool {
    let shown = {
        let guard = shared.lock().unwrap_or_else(|e| e.into_inner());
        steady(guard.live.shown.as_deref().unwrap_or(""), text)
    };
    shown.is_some_and(|text| show(shared, &text))
}

/// What the bar shows after `text`, a preview, when it shows `shown`. Words that are the same stay
/// as they stand there, with their commas and capitals, and a word does not go away because a
/// preview, which hears little, did not hear it again. For a moment of breath the recognizer can
/// also fall into another language. `None` leaves the bar as it is.
fn steady(shown: &str, text: &str) -> Option<String> {
    let before = words_of(shown);
    let after = words_of(text);
    let same = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| fold(a) == fold(b))
        .count();
    let other_script = !before.is_empty() && !is_foreign(shown) && is_foreign(text);
    if same == after.len() || other_script {
        return None;
    }
    // What stood last was shown without the mark after it.
    let as_they_were = same.min(before.len().saturating_sub(1));
    Some(join_words(
        &[&before[..as_they_were], &after[as_they_were..]].concat(),
    ))
}

pub(super) struct NativeSttStream {
    pub(super) cmd_tx: Option<Sender<StreamCmd>>,
    pub(super) shared: Arc<Mutex<StreamSharedState>>,
    pub(super) alive: Arc<AtomicBool>,
    pub(super) cancel: CancelToken,
    pub(super) gate: Arc<RunGate>,
    /// Present for streams that decode clauses, which need to know when the speaker is quiet.
    pub(super) speech_end: Option<SpeechEndTracker>,
    pub(super) handle: Option<JoinHandle<()>>,
    pub(super) finished: bool,
}

impl NativeSttStream {
    fn check_alive(&self) -> Result<()> {
        if !self.alive.load(Ordering::SeqCst) {
            return Err(InflectError::Stt(
                "STT engine was unloaded during active stream".to_owned(),
            ));
        }
        let guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(err) = &guard.error {
            return Err(err.clone());
        }
        Ok(())
    }
}

impl SttStream for NativeSttStream {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        self.check_alive()?;
        if audio.is_empty() {
            return Ok(());
        }
        let tx = self
            .cmd_tx
            .as_ref()
            .ok_or_else(|| InflectError::Stt("STT stream already closed".to_owned()))?;
        let speech_resumed = self
            .speech_end
            .as_mut()
            .is_some_and(|tracker| tracker.push(audio));
        tx.send(StreamCmd::Feed {
            samples: audio.to_vec(),
            speech_end: self.speech_end.as_ref().and_then(|t| t.speech_end()),
        })
        .map_err(|_| InflectError::Stt("STT stream thread exited unexpectedly".to_owned()))?;
        // After the send, so the stream thread finds the new audio as soon as its run stops.
        if speech_resumed {
            unsettle(&self.shared);
            self.gate.speech_resumed(&self.cancel);
        }
        if self
            .speech_end
            .as_ref()
            .and_then(SpeechEndTracker::quiet_samples)
            .is_some_and(|quiet| quiet >= ms_to_samples(PREVIEW_YIELD_QUIET_MS))
        {
            self.gate.speech_paused(&self.cancel);
        }
        Ok(())
    }

    fn listen_for(&mut self, names: &[String]) -> Result<()> {
        self.check_alive()?;
        self.cmd_tx
            .as_ref()
            .and_then(|tx| tx.send(StreamCmd::Names(names.to_vec())).ok())
            .ok_or_else(|| InflectError::Stt("STT stream already closed".to_owned()))
    }

    fn live(&self) -> LiveText {
        let guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        guard.live.clone()
    }

    fn finish(mut self: Box<Self>) -> Result<Transcript> {
        self.check_alive()?;
        let started_at = Instant::now();
        self.gate.finishing(&self.cancel);
        let (reply_tx, reply_rx) = mpsc::channel();
        if let Some(tx) = self.cmd_tx.take() {
            tx.send(StreamCmd::Finish {
                reply_tx,
                started_at,
            })
            .map_err(|_| InflectError::Stt("STT stream thread exited before finish".to_owned()))?;
        }
        self.finished = true;
        let result = reply_rx.recv().map_err(|_| {
            InflectError::Stt("STT stream thread closed without returning transcript".to_owned())
        })?;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        result
    }
}

impl Drop for NativeSttStream {
    fn drop(&mut self) {
        if !self.finished {
            self.gate.close(&self.cancel);
            if let Some(tx) = self.cmd_tx.take() {
                let _ = tx.send(StreamCmd::Abort);
            }
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_native_stream_loop(
    session: &mut Session,
    opts: &SttOptions,
    language: &PassLanguage,
    profile: ModelProfile,
    parakeet_buffered: bool,
    cmd_rx: Receiver<StreamCmd>,
    ready_tx: Sender<Result<()>>,
    shared: &Arc<Mutex<StreamSharedState>>,
) {
    let run_opts = build_run_options(opts, language, profile, None, false);
    let stream_opts = StreamOptions {
        family: if parakeet_buffered {
            // Spike's balanced (70, 7, 7) config: ~72 ms finalize p50, clean accuracy.
            Some(StreamExtension::ParakeetBuffered(
                ParakeetBufferedStreamOptions {
                    left_ms: Some(5_600),
                    chunk_ms: Some(560),
                    right_ms: Some(560),
                },
            ))
        } else {
            None
        },
        ..Default::default()
    };

    let mut stream = match session.stream(&run_opts, &stream_opts) {
        Ok(s) => {
            let _ = ready_tx.send(Ok(()));
            s
        }
        Err(err) => {
            let _ = ready_tx.send(Err(InflectError::Stt(format!(
                "native stream begin failed: {err}"
            ))));
            return;
        }
    };

    let mut total_samples = 0usize;
    let mut failed: Option<InflectError> = None;

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            // The one model that streams by itself takes no names.
            StreamCmd::Names(_) => {}
            StreamCmd::Feed { samples, .. } => {
                if failed.is_some() {
                    continue;
                }
                total_samples = total_samples.saturating_add(samples.len());
                match stream.feed(&samples) {
                    Ok(upd) => {
                        if upd.committed_changed {
                            show(shared, &stream.text().committed);
                        }
                    }
                    Err(err) => {
                        let e = InflectError::Stt(format!("native stream feed failed: {err}"));
                        let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
                        guard.error = Some(e.clone());
                        failed = Some(e);
                    }
                }
            }
            StreamCmd::Finish {
                reply_tx,
                started_at,
            } => {
                if let Some(err) = failed {
                    let _ = reply_tx.send(Err(err));
                    break;
                }
                let res = stream.finalize().map(|_| {
                    let infer_ms = elapsed_ms(started_at);
                    let snap = stream.snapshot();
                    let audio_ms = samples_to_ms(total_samples);
                    convert_transcript(snap, opts, language, 0, audio_ms, infer_ms)
                });
                let mapped = res.map_err(|err| {
                    InflectError::Stt(format!("native stream finalize failed: {err}"))
                });
                let _ = reply_tx.send(mapped);
                break;
            }
            StreamCmd::Abort => {
                stream.reset();
                break;
            }
        }
    }
}

pub(super) struct Clause {
    pub(super) text: String,
    pub(super) segments: Vec<Segment>,
    pub(super) language: Option<String>,
    pub(super) words: Vec<TimedWord>,
    pub(super) lead_samples: usize,
}

pub(super) enum Decoded {
    Clause(Clause),
    /// The audio held no speech.
    Silent,
    /// The run was interrupted before it produced a transcript.
    Cancelled,
}

/// Runs the recognizer one clause at a time and keeps the transcript committed so far.
pub(super) struct ClauseDecoder<'a> {
    pub(super) session: &'a mut Session,
    pub(super) opts: SttOptions,
    pub(super) language: &'a PassLanguage,
    pub(super) profile: ModelProfile,
    pub(super) trim: Option<TrimConfig>,
    pub(super) runs: RunControl,
    /// Leaves out what others say. `None` where nobody asked for that.
    pub(super) own_voice: Option<OwnVoice>,
    pub(super) text: String,
    pub(super) segments: Vec<Segment>,
    /// The language of the first clause that has one.
    pub(super) heard_language: Option<String>,
}

impl ClauseDecoder<'_> {
    /// Decodes like [`Self::decode`], from sample `start` of the dictation on, but only what the
    /// user says. Who speaks is heard while the recognizer runs, so where the user is alone this
    /// takes no longer. Where somebody else turns up the recognizer runs again without them.
    fn decode_user(
        &mut self,
        samples: &[f32],
        start: usize,
        silence_fill: usize,
        force_word_timings: bool,
    ) -> Result<Decoded> {
        let start_ms = samples_to_ms(start);
        let Some(mut own_voice) = self.own_voice.take() else {
            return self.decode(samples, start_ms, silence_fill, force_word_timings, None);
        };
        let timed = self.opts.word_timings || force_word_timings;
        let user = |own_voice: &OwnVoice| {
            if timed {
                own_voice.only_user(samples, start)
            } else {
                own_voice.users_words(samples, start)
            }
        };
        let part = start..start + samples.len();
        let slow = own_voice.is_slow();
        own_voice.take_in();
        if slow && self.runs.is_finishing() {
            own_voice.stop_looking();
        } else {
            own_voice.look(part.end);
        }
        let known = user(&own_voice);
        let mut decoded = self.decode(&known, start_ms, silence_fill, force_word_timings, None);
        let decoded_at = Instant::now();
        let late = if slow { Duration::ZERO } else { LATE_LOOK };
        let changed = own_voice.learn(&part, || {
            self.runs.cancel.is_cancelled()
                || (self.runs.is_finishing() && decoded_at.elapsed() >= late)
        });
        if changed
            && matches!(decoded, Ok(Decoded::Clause(_) | Decoded::Silent))
            && (!slow || self.runs.may_run_again())
        {
            let user = user(&own_voice);
            let again = self.decode(&user, start_ms, silence_fill, force_word_timings, None);
            // When the recognizer fails now, or the key comes up on a slow PC, the words it heard
            // before stay.
            let released =
                slow && self.runs.is_finishing() && matches!(again, Ok(Decoded::Cancelled));
            if again.is_ok() && !released {
                decoded = again;
            }
        }
        self.own_voice = Some(own_voice);
        decoded
    }

    /// Decodes `samples`, followed by `silence_fill` samples of silence, as the clause that
    /// follows `context`, or the committed text when it is `None`. The caller has called
    /// [`RunControl::begin`].
    fn decode(
        &mut self,
        samples: &[f32],
        start_ms: u32,
        silence_fill: usize,
        force_word_timings: bool,
        context: Option<&str>,
    ) -> Result<Decoded> {
        let (pcm, lead_samples, lead_ms) = match &self.trim {
            Some(cfg) => match trim_silence(samples, cfg) {
                Some(trimmed) => (trimmed.samples, trimmed.lead_samples, trimmed.lead_ms()),
                // Only sound that seemed to hold speech reaches a stream, so in doubt the
                // recognizer decides.
                None if !samples.is_empty() => (samples, 0, 0),
                None => return Ok(Decoded::Silent),
            },
            None if samples.is_empty() => return Ok(Decoded::Silent),
            None => (samples, 0, 0),
        };

        let prompt = if self.profile.supports_context_prompt {
            context_prompt_tail(context.unwrap_or(&self.text), CONTEXT_PROMPT_MAX_CHARS)
        } else {
            None
        };
        let run_opts = build_run_options(
            &self.opts,
            self.language,
            self.profile,
            prompt,
            force_word_timings,
        );
        let mut pcm = raise_soft_speech(pcm);
        if silence_fill > 0 {
            pcm.to_mut().extend(std::iter::repeat_n(0.0, silence_fill));
        }
        let raw = match self.language.run(self.session, &pcm, run_opts) {
            Ok(raw) => raw,
            Err(_) if self.session.was_aborted() => return Ok(Decoded::Cancelled),
            Err(err) => {
                return Err(InflectError::Stt(format!(
                    "clause transcription failed: {err}"
                )));
            }
        };

        let words = if force_word_timings {
            raw.words
                .iter()
                .map(|w| TimedWord {
                    text: w.text.clone(),
                    start_ms: clamp_ms(w.t0_ms),
                    end_ms: clamp_ms(w.t1_ms),
                })
                .collect()
        } else {
            Vec::new()
        };
        let converted = convert_transcript(
            raw,
            &self.opts,
            self.language,
            start_ms.saturating_add(lead_ms),
            samples_to_ms(samples.len()),
            0,
        );
        Ok(Decoded::Clause(Clause {
            text: converted.text,
            segments: converted.segments,
            language: converted.language,
            words,
            lead_samples,
        }))
    }

    fn commit(&mut self, clause: Clause) {
        if self.heard_language.is_none() {
            self.heard_language = clause.language;
        }
        self.text = join_chunk_text(&self.text, &clause.text);
        self.segments.extend(clause.segments);
    }

    /// Decodes a clause that will not be decoded again and appends it to the transcript.
    fn decode_and_commit(
        &mut self,
        samples: &[f32],
        start: usize,
        silence_fill: usize,
    ) -> Result<()> {
        let cancelled = || InflectError::Stt("clause transcription was cancelled".to_owned());
        if !self.runs.begin(RunKind::Commit) {
            return Err(cancelled());
        }
        let decoded = self.decode_user(samples, start, silence_fill, false);
        self.runs.end();
        match decoded? {
            Decoded::Clause(clause) => self.commit(clause),
            Decoded::Silent => {}
            Decoded::Cancelled => return Err(cancelled()),
        }
        Ok(())
    }
}

/// The part of a preview worth showing. A preview ends where the speaker is, usually inside a
/// word the recognizer can only guess, so unless it was `whole`, its last word waits until a
/// later preview, which heard more of it, ends with the same word. See also [`GUESSES`].
fn finished_words<'a>(text: &'a str, whole: bool, last_word: &mut Option<String>) -> &'a str {
    let word = words_of(text).last().map(|word| fold(word));
    let sure = whole || (word.is_some() && word == *last_word);
    *last_word = word;
    let mut text = if sure {
        text.trim_end()
    } else {
        without_last_word(text)
    };
    // "Thank you" is one guess.
    while words_of(text)
        .last()
        .is_some_and(|word| is_guess(&fold(word)))
    {
        text = without_last_word(text);
    }
    text
}

fn is_guess(word: &str) -> bool {
    GUESSES.contains(&word)
}

/// Whether letters other than Latin ones are in `text`.
fn is_foreign(text: &str) -> bool {
    // Vietnamese letters are Latin ones with two marks.
    let latin = |c| c <= '\u{24f}' || ('\u{1e00}'..='\u{1eff}').contains(&c);
    text.chars().any(|c| c.is_alphabetic() && !latin(c))
}

/// The audio one preview decodes, as absolute sample indices.
struct PreviewWindow {
    start: usize,
    end: usize,
    silence_fill: usize,
    /// Speech outgrew the window, which ends before where the speaker is. This preview only
    /// moves it on, past the words it hears.
    catching_up: bool,
}

/// A word in lower case without the punctuation around it.
fn fold(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// Display-only decodes while the speaker talks.
///
/// A preview decodes only a short window at the end of the pending audio, so that a release
/// never waits long for one. The words before the window stay as the previews before showed
/// them, until a decode at a pause, which hears all the pending audio, replaces them.
struct PreviewSchedule {
    /// Where speech ended in the audio the last preview heard, as an absolute sample index.
    heard_until: usize,
    next_at: Instant,
    /// The last word of the last preview, folded to lower case without punctuation.
    last_word: Option<String>,
    /// Where the window starts, as an absolute sample index.
    from: usize,
    /// The start of the pending audio when `kept` was set. A commit moves it, and then the
    /// committed text holds some of what `kept` held.
    base: usize,
    /// Text for the pending audio before the window.
    kept: String,
    /// Where the last kept word ends, as an absolute sample index. The window starts on that
    /// word, so the recognizer hears the new words as the rest of a sentence, and the word
    /// itself is left out of what the window shows.
    seam_end: Option<usize>,
    /// The words of the last preview of this window, folded.
    window_words: Vec<String>,
    /// Words in the text last shown for the pending audio.
    shown_words: usize,
}

impl PreviewSchedule {
    fn new() -> Self {
        Self {
            heard_until: 0,
            next_at: Instant::now(),
            last_word: None,
            from: 0,
            base: 0,
            kept: String::new(),
            seam_end: None,
            window_words: Vec::new(),
            shown_words: 0,
        }
    }

    /// A decode of all the pending audio up to `end` heard `text`. The next window starts there.
    fn restart(&mut self, base: usize, end: usize, text: &str) {
        self.base = base;
        self.from = end;
        // The full stop the recognizer puts before the silence it heard. The speaker went on.
        self.kept = text.trim_end().trim_end_matches('.').to_owned();
        self.seam_end = None;
        self.window_words.clear();
        self.shown_words = words_of(&self.kept).len();
    }

    /// Whether the last preview ended with the last word of `text` too.
    fn heard_last(&self, text: &str) -> bool {
        let word = words_of(text).last().map(|word| fold(word));
        word == self.last_word && word.is_some_and(|word| !is_guess(&word))
    }

    /// The audio the next preview decodes, or `None` while the speaker is quiet or nothing new
    /// was said; or how long until a preview is due.
    fn due(
        &mut self,
        chunker: &PauseChunker,
        speech_end: Option<usize>,
        policy: &TailPolicy,
        trim: &TrimConfig,
    ) -> Option<std::result::Result<PreviewWindow, Duration>> {
        let end = speech_end.filter(|&end| end > self.heard_until)?;
        let quiet = chunker.total_samples().saturating_sub(end);
        if quiet >= ms_to_samples(PREVIEW_YIELD_QUIET_MS) {
            return None;
        }
        let cut = chunker.tail_cut(Some(end), policy)?;
        let base = chunker.base_sample();
        if base != self.base {
            self.restart(base, base, "");
        }
        let start = self.from.max(base);
        let window = chunker
            .pending_until(cut.end_sample)
            .get(start - base..)
            .filter(|window| !window.is_empty())?;
        // The quiet before the speaker went on is never decoded again.
        self.from = start + trim_silence(window, trim).map_or(0, |trimmed| trimmed.lead_samples);
        if let Some(wait) = self.next_at.checked_duration_since(Instant::now())
            && !wait.is_zero()
        {
            return Some(Err(wait));
        }
        let shorter = ms_to_samples(TAIL_SILENCE_MS - PREVIEW_TAIL_MS);
        let silence_fill = cut.silence_fill.saturating_sub(shorter);
        let most = ms_to_samples(PREVIEW_MAX_AUDIO_MS);
        Some(Ok(if cut.end_sample - self.from + silence_fill <= most {
            PreviewWindow {
                start: self.from,
                end: cut.end_sample,
                silence_fill,
                catching_up: false,
            }
        } else {
            let tail = ms_to_samples(PREVIEW_TAIL_MS);
            PreviewWindow {
                start: self.from,
                end: self.from + most - tail,
                silence_fill: tail,
                catching_up: true,
            }
        }))
    }

    /// The text to show after the committed text once a preview of `window` heard `clause`,
    /// or `None` to leave the bar as it is. Moves the window up to the last of the words this
    /// preview and the one before it agree on, once the speaker has gone on long enough past
    /// them, or past the words it heard when the window is long or catching up.
    fn shown_after(
        &mut self,
        clause: &Clause,
        window: &PreviewWindow,
        speech_end: usize,
        chunker: &PauseChunker,
    ) -> Option<String> {
        // A dash that stands alone is no word and has no time.
        let tokens: Vec<&str> = words_of(&clause.text)
            .into_iter()
            .filter(|token| token.contains(char::is_alphanumeric))
            .collect();
        let folded: Vec<String> = tokens.iter().map(|word| fold(word)).collect();
        let words = &clause.words;
        let timed = words.len() == tokens.len()
            && words.iter().zip(&tokens).all(|(w, t)| w.text.trim() == *t);
        let at = |ms: u32| window.start + clause.lead_samples + ms_to_samples(ms);
        // The window starts on the last kept word, or a moment before it. That word is among the
        // first ones, or the first one was heard as another word that ends where it did.
        let seam = words_of(&self.kept).last().map(|word| fold(word));
        let is_old = |i: usize| {
            timed
                && self.seam_end.zip(words.get(i)).is_some_and(|(end, word)| {
                    at(word.end_ms) <= end + ms_to_samples(PREVIEW_WHOLE_MS)
                })
        };
        let skip = (0..folded.len().min(3))
            .rev()
            .find(|&i| Some(&folded[i]) == seam.as_ref() && (i == 0 || is_old(i)))
            .or_else(|| (seam.is_some() && is_old(0)).then_some(0))
            .map_or(0, |i| i + 1);
        let whole = timed
            && words.last().is_some_and(|last| {
                at(last.end_ms) + ms_to_samples(PREVIEW_WHOLE_MS) <= speech_end
            });
        let shown = (!window.catching_up).then(|| {
            let heard = join_words(&tokens[skip..]);
            without_stray_stops(&join_chunk_text(
                &self.kept,
                finished_words(&heard, whole, &mut self.last_word),
            ))
        });

        let heard = &folded[skip..];
        let mut agreed = 0;
        if timed {
            // A window catching up ends inside the speech, where nothing was decided: every word
            // but its last one was heard whole.
            let keep_before = if window.catching_up {
                window.end
            } else {
                speech_end.saturating_sub(ms_to_samples(PREVIEW_KEEP_MS))
            };
            // Never the last word, which the window may end inside, unless a window catching up
            // heard the speaker go quiet after it.
            let settled = |i: usize| {
                let end = at(words[skip + i].end_ms);
                end <= keep_before
                    && (i + 1 < heard.len()
                        || (window.catching_up
                            && end + ms_to_samples(PREVIEW_WHOLE_MS) <= window.end))
            };
            while agreed < heard.len()
                && self.window_words.get(agreed) == Some(&heard[agreed])
                && settled(agreed)
            {
                agreed += 1;
            }
            let impatient = window.catching_up
                || speech_end.saturating_sub(window.start) > ms_to_samples(PREVIEW_PATIENCE_MS);
            if agreed == 0 && impatient {
                while agreed < heard.len() && settled(agreed) {
                    agreed += 1;
                }
            }
            if agreed > 0 {
                let last = &words[skip + agreed - 1];
                self.from = quietest_near(chunker, at(last.start_ms), keep_before);
                self.seam_end = Some(at(last.end_ms));
                self.kept = join_chunk_text(&self.kept, &join_words(&tokens[skip..skip + agreed]));
            } else if window.catching_up {
                // The window heard quiet after the last kept word, and at most one word, which
                // it ends inside. The next window starts at that word, or after this one.
                self.from = words
                    .get(skip)
                    .map(|word| quietest_near(chunker, at(word.start_ms), window.end))
                    .filter(|&from| from > window.start)
                    .unwrap_or(window.end);
            }
        }
        if window.catching_up && !timed {
            // Without timings the same window would hear the same again. The last word, which it
            // ends inside, takes about as long as a word is kept for.
            agreed = heard.len().saturating_sub(1);
            self.kept = join_chunk_text(&self.kept, &join_words(&tokens[skip..skip + agreed]));
            let last = window.end.saturating_sub(ms_to_samples(PREVIEW_KEEP_MS));
            self.from = quietest_near(chunker, last, window.end).max(window.start + 1);
            self.seam_end = None;
        }
        self.window_words = heard[agreed..].to_vec();
        // Catching up shows the kept words once they reach past what the bar shows.
        let shown = shown.or_else(|| {
            (words_of(&self.kept).len() > self.shown_words).then(|| without_stray_stops(&self.kept))
        })?;
        self.shown_words = words_of(&shown).len();
        Some(shown)
    }
}

/// The words of `text`, each with the marks around it. Chinese and Japanese put no spaces between
/// theirs, so there every letter counts as one.
fn words_of(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for run in text.split_whitespace() {
        let mut start = 0;
        let mut letter = None;
        for (at, c) in run.char_indices().filter(|(_, c)| c.is_alphanumeric()) {
            if letter.is_some_and(|last| is_unspaced(last) || is_unspaced(c)) {
                words.push(&run[start..at]);
                start = at;
            }
            letter = Some(c);
        }
        words.push(&run[start..]);
    }
    words
}

fn without_last_word(text: &str) -> &str {
    let last = words_of(text).last().map_or(0, |last| last.len());
    let text = text.trim_end();
    text[..text.len() - last].trim_end()
}

fn join_words(words: &[&str]) -> String {
    words
        .iter()
        .fold(String::new(), |text, word| join_chunk_text(&text, word))
}

/// `text` without a full stop that the next word, in lower case, says ended no sentence. A
/// short window can make the recognizer end a sentence where the speaker did not.
fn without_stray_stops(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::with_capacity(text.len());
    for (i, word) in words.iter().enumerate() {
        let next_lower = words
            .get(i + 1)
            .and_then(|next| next.chars().next())
            .is_some_and(char::is_lowercase);
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(if next_lower {
            word.strip_suffix('.').unwrap_or(word)
        } else {
            word
        });
    }
    out
}

/// What a decode at a pause heard after the committed text.
struct PauseText {
    committed: String,
    text: String,
    /// Where the audio it heard ends, as an absolute sample index.
    end: usize,
}

impl PauseText {
    /// The quiet after which its last word is sure, in samples.
    fn sure_after(&self) -> usize {
        let last = words_of(&self.text).last().map(|word| fold(word));
        ms_to_samples(if last.as_deref().is_some_and(is_guess) {
            GUESS_OVER_MS
        } else {
            WORD_OVER_MS
        })
    }

    /// Without the last word, which began `at` this absolute sample index.
    fn without_last_word(&self, at: usize) -> Self {
        Self {
            committed: self.committed.clone(),
            text: without_last_word(&self.text).to_owned(),
            end: at,
        }
    }

    /// Shows it, and lets the previews go on from there.
    fn show(
        self,
        shared: &Mutex<StreamSharedState>,
        schedule: Option<&mut PreviewSchedule>,
        base: usize,
    ) {
        show(shared, &join_chunk_text(&self.committed, &self.text));
        if let Some(schedule) = schedule {
            schedule.restart(base, self.end, &self.text);
        }
    }
}

/// The middle of the quietest 20 ms within `PREVIEW_SNAP_MS` of `at`, and before `limit`, as
/// an absolute sample index. A window that starts there does not cut into a word.
fn quietest_near(chunker: &PauseChunker, at: usize, limit: usize) -> usize {
    let frame = ms_to_samples(20);
    let reach = ms_to_samples(PREVIEW_SNAP_MS);
    let base = chunker.base_sample();
    let audio = chunker.pending_until(limit);
    let lo = at.saturating_sub(reach).max(base);
    let hi = (at + reach).min(base + audio.len()).saturating_sub(frame);
    (lo..=hi)
        .step_by(frame / 4)
        .map(|s| (frame_rms(&audio[s - base..s - base + frame]), s))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(at, |(_, s)| s + frame / 2)
}

/// Uncommitted audio duration at which a commit-eligible decode-ahead runs to completion even
/// if the speaker resumes mid-pass, preventing short inter-sentence pauses from starving commits.
const UNINTERRUPTIBLE_COMMIT_MS: u32 = 13_500;
/// Backoff before retrying an uninterruptible commit pass when no sentence boundary was found.
const COMMIT_RETRY_BACKOFF_MS: u32 = 1_500;

pub(super) fn run_pause_chunked_loop(
    mut clauses: ClauseDecoder<'_>,
    plan: ClausePlan,
    cmd_rx: Receiver<StreamCmd>,
    shared: &Arc<Mutex<StreamSharedState>>,
) {
    let mut chunker = PauseChunker::new(plan.chunk_cfg);
    let tail_policy = plan.trim.map(|_| TailPolicy {
        quiet_samples: ms_to_samples(QUIET_BEFORE_DECODE_MS),
        silence_samples: ms_to_samples(TAIL_SILENCE_MS),
    });
    let mut speech_end: Option<usize> = None;
    // The unsent audio, decoded while the speaker was quiet. `None` text means it held no speech.
    let mut ahead: Option<(TailCut, Option<Clause>)> = None;
    let mut next_forced_commit_samples = ms_to_samples(UNINTERRUPTIBLE_COMMIT_MS);
    let mut preview = plan
        .live_preview
        .then_some(plan.trim)
        .flatten()
        .map(|trim| (PreviewSchedule::new(), trim));
    // What a decode at a pause heard, not shown yet because its last word may not be over.
    let mut unsure: Option<PauseText> = None;
    let mut failed: Option<InflectError> = None;
    let fail = |err: InflectError, failed: &mut Option<InflectError>| {
        let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
        guard.error = Some(err.clone());
        *failed = Some(err);
    };

    loop {
        let quiet_tail = tail_policy
            .filter(|_| plan.decode_ahead && failed.is_none())
            .and_then(|policy| chunker.tail_cut(speech_end, &policy))
            .filter(|cut| cut.settled && ahead.as_ref().is_none_or(|(done, _)| done != cut));

        let force_commit = quiet_tail.is_some_and(|cut| {
            plan.sentence_commit_min_ms.is_some()
                && chunker.pending_until(cut.end_sample).len() >= next_forced_commit_samples
        });

        // Commands come first. Only an empty queue leaves time to decode ahead, and interruptible
        // runs are marked before the queue is checked so audio fed after the check cancels them.
        let kind = if force_commit {
            RunKind::Commit
        } else {
            RunKind::Ahead
        };
        let cmd = match quiet_tail {
            Some(cut) if clauses.runs.begin(kind) => match cmd_rx.try_recv() {
                Ok(cmd) => {
                    clauses.runs.end();
                    cmd
                }
                Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => {
                    let pending_slice = chunker.pending_until(cut.end_sample);
                    let pending_len_before = pending_slice.len();
                    let want_commit = plan
                        .sentence_commit_min_ms
                        .is_some_and(|min_ms| samples_to_ms(pending_len_before) >= min_ms);
                    let decoded = clauses.decode_user(
                        pending_slice,
                        cut.start_sample,
                        cut.silence_fill,
                        want_commit,
                    );
                    clauses.runs.end();
                    match decoded {
                        Ok(Decoded::Clause(mut clause)) => {
                            let mut active_cut = cut;
                            let mut committed_any = false;
                            let last_word_at = clause.words.last().map(|word| {
                                cut.start_sample
                                    + clause.lead_samples
                                    + ms_to_samples(word.start_ms)
                            });
                            if want_commit
                                && !clause.words.is_empty()
                                && let Some(commit) = find_confirmed_sentence_commit(
                                    &clause.text,
                                    &clause.words,
                                    chunker.pending_until(cut.end_sample),
                                    clause.lead_samples,
                                    &SentenceCommitConfig::default(),
                                )
                                && speech_end.is_some_and(|se| {
                                    se > chunker.base_sample() + commit.split_sample
                                })
                            {
                                let (committed_segs, rem_segs) =
                                    if clause.segments.len() == clause.words.len() {
                                        let rest =
                                            clause.segments.split_off(commit.committed_word_count);
                                        (std::mem::take(&mut clause.segments), rest)
                                    } else {
                                        (Vec::new(), std::mem::take(&mut clause.segments))
                                    };
                                clauses.commit(Clause {
                                    text: commit.committed_text,
                                    segments: committed_segs,
                                    language: clause.language.clone(),
                                    words: Vec::new(),
                                    lead_samples: 0,
                                });
                                chunker.discard_prefix(commit.split_sample);
                                clause.text = commit.remainder_text;
                                clause.segments = rem_segs;
                                clause.words.clear();
                                active_cut = TailCut {
                                    start_sample: chunker.base_sample(),
                                    ..cut
                                };
                                committed_any = true;
                            }
                            if force_commit {
                                if committed_any {
                                    next_forced_commit_samples =
                                        ms_to_samples(UNINTERRUPTIBLE_COMMIT_MS);
                                } else {
                                    next_forced_commit_samples = pending_len_before
                                        .saturating_add(ms_to_samples(COMMIT_RETRY_BACKOFF_MS));
                                }
                            }
                            settle(shared, join_chunk_text(&clauses.text, &clause.text));
                            let heard = PauseText {
                                committed: clauses.text.clone(),
                                text: clause.text.clone(),
                                end: active_cut.end_sample,
                            };
                            let schedule = preview.as_mut().map(|(schedule, _)| schedule);
                            let is_over = schedule
                                .as_ref()
                                .is_none_or(|schedule| schedule.heard_last(&heard.text));
                            if is_over {
                                heard.show(shared, schedule, chunker.base_sample());
                            } else {
                                // The committed words have left the pending audio, and the
                                // previews go on after them.
                                if let Some(at) = last_word_at.filter(|_| committed_any) {
                                    let before = heard.without_last_word(at);
                                    before.show(shared, schedule, chunker.base_sample());
                                }
                                unsure = Some(heard);
                            }
                            ahead = Some((active_cut, Some(clause)));
                        }
                        Ok(Decoded::Silent) => {
                            settle(shared, clauses.text.clone());
                            if let Some((schedule, _)) = preview.as_mut() {
                                schedule.restart(chunker.base_sample(), cut.end_sample, "");
                            }
                            ahead = Some((cut, None));
                        }
                        // Speech resumed or the stream is closing. The next command says which.
                        Ok(Decoded::Cancelled) => unsettle(shared),
                        Err(err) => fail(err, &mut failed),
                    }
                    continue;
                }
            },
            _ => {
                let due = preview
                    .as_mut()
                    .filter(|_| failed.is_none())
                    .zip(tail_policy)
                    .and_then(|((schedule, trim), policy)| {
                        schedule.due(&chunker, speech_end, &policy, trim)
                    });
                match due {
                    Some(Ok(window)) if clauses.runs.begin(RunKind::Preview) => {
                        match cmd_rx.try_recv() {
                            Ok(cmd) => {
                                clauses.runs.end();
                                cmd
                            }
                            Err(TryRecvError::Disconnected) => break,
                            Err(TryRecvError::Empty) => {
                                let started = Instant::now();
                                let base = chunker.base_sample();
                                let audio =
                                    &chunker.pending_until(window.end)[window.start - base..];
                                let audio = match &clauses.own_voice {
                                    Some(own_voice) => own_voice.only_user(audio, window.start),
                                    None => audio.into(),
                                };
                                let context = preview.as_ref().map(|(schedule, _)| {
                                    join_chunk_text(&clauses.text, &schedule.kept)
                                });
                                let decoded = clauses.decode(
                                    &audio,
                                    samples_to_ms(window.start),
                                    window.silence_fill,
                                    true,
                                    context.as_deref(),
                                );
                                clauses.runs.end();
                                if let Some((schedule, _)) = preview.as_mut() {
                                    let heard = speech_end.unwrap_or_default();
                                    let wait = match decoded {
                                        // The speaker paused or the key came up, and the
                                        // decode that counts runs next.
                                        Ok(Decoded::Cancelled) => continue,
                                        Ok(Decoded::Clause(clause)) => {
                                            let tail = schedule
                                                .shown_after(&clause, &window, heard, &chunker);
                                            let shown = tail.is_some_and(|tail| {
                                                show_preview(
                                                    shared,
                                                    &join_chunk_text(&clauses.text, &tail),
                                                )
                                            });
                                            if shown && !window.catching_up {
                                                PREVIEW_INTERVAL
                                            } else {
                                                PREVIEW_RETRY
                                            }
                                        }
                                        Ok(Decoded::Silent) => PREVIEW_RETRY,
                                        // A preview is only shown. The decode that counts
                                        // reports a failure.
                                        Err(_) => PREVIEW_INTERVAL,
                                    };
                                    schedule.heard_until = heard;
                                    schedule.next_at = started + wait;
                                }
                                continue;
                            }
                        }
                    }
                    Some(Err(wait)) => match cmd_rx.recv_timeout(wait) {
                        Ok(cmd) => cmd,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break,
                    },
                    _ => match cmd_rx.recv() {
                        Ok(cmd) => cmd,
                        Err(_) => break,
                    },
                }
            }
        };

        match cmd {
            StreamCmd::Names(names) => {
                if clauses.opts.names != names {
                    clauses.opts.names = names;
                    // It was decoded without them.
                    ahead = None;
                }
            }
            StreamCmd::Feed {
                samples,
                speech_end: end,
            } => {
                if failed.is_some() {
                    continue;
                }
                if end != speech_end {
                    unsettle(shared);
                    unsure = None;
                }
                speech_end = end;
                if let Some(own_voice) = clauses.own_voice.as_mut() {
                    own_voice.hear(&samples);
                }
                for chunk in chunker.push(&samples) {
                    if let Err(err) =
                        clauses.decode_and_commit(&chunk.samples, chunk.start_sample, 0)
                    {
                        fail(err, &mut failed);
                        break;
                    }
                    if !clauses.text.is_empty() {
                        update_live(shared, |live| {
                            live.shown.get_or_insert_with(|| clauses.text.clone());
                        });
                    }
                }
                let quiet = speech_end.map(|end| chunker.total_samples().saturating_sub(end));
                if let Some(heard) =
                    unsure.take_if(|heard| quiet.is_some_and(|quiet| quiet >= heard.sure_after()))
                {
                    let schedule = preview.as_mut().map(|(schedule, _)| schedule);
                    heard.show(shared, schedule, chunker.base_sample());
                }
            }
            StreamCmd::Finish {
                reply_tx,
                started_at,
            } => {
                if let Some(err) = failed {
                    let _ = reply_tx.send(Err(err));
                    break;
                }
                let cut = tail_policy.and_then(|policy| chunker.tail_cut(speech_end, &policy));
                let audio_ms = samples_to_ms(chunker.total_samples());
                let tail_res = match (cut, ahead.take()) {
                    (Some(cut), Some((done, clause))) if done == cut => {
                        if let Some(clause) = clause {
                            clauses.commit(clause);
                        }
                        Ok(())
                    }
                    // Nobody spoke since the words before were committed.
                    (None, _) if speech_end.is_some() => Ok(()),
                    _ => match chunker.take_remaining() {
                        Some(mut tail) => {
                            if let Some(cut) = cut {
                                tail.samples
                                    .truncate(cut.end_sample.saturating_sub(tail.start_sample));
                            }
                            let fill = cut.map_or(0, |cut| cut.silence_fill);
                            clauses.decode_and_commit(&tail.samples, tail.start_sample, fill)
                        }
                        None => Ok(()),
                    },
                };
                if let Some(own_voice) = clauses.own_voice.take() {
                    own_voice.end();
                }
                let infer_ms = elapsed_ms(started_at);
                let out = tail_res.map(|()| Transcript {
                    text: std::mem::take(&mut clauses.text),
                    segments: std::mem::take(&mut clauses.segments),
                    language: clauses
                        .heard_language
                        .take()
                        .or_else(|| clauses.language.expected.clone()),
                    audio_ms,
                    infer_ms,
                });
                let _ = reply_tx.send(out);
                break;
            }
            StreamCmd::Abort => {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_ends_a_second_decode_and_lets_none_begin() {
        let runs = RunControl {
            gate: Arc::default(),
            cancel: CancelToken::new(),
            alive: Arc::new(AtomicBool::new(true)),
        };
        // The first decode is what the release waits for, and goes on.
        assert!(runs.begin(RunKind::Ahead));
        runs.gate.finishing(&runs.cancel);
        assert!(!runs.cancel.is_cancelled());
        assert!(!runs.may_run_again());
        runs.end();

        runs.gate.lock().finishing = false;
        assert!(runs.begin(RunKind::Commit));
        assert!(runs.may_run_again());
        runs.gate.finishing(&runs.cancel);
        assert!(runs.cancel.is_cancelled());
        runs.end();
        assert!(!runs.gate.lock().again);
    }

    #[test]
    fn a_preview_adds_words_and_leaves_the_ones_before_as_they_stand() {
        let shown = "Send the report, please";
        for (heard, then) in [
            (
                "send the report please today",
                "Send the report, please today",
            ),
            (
                "Send the report please. Then",
                "Send the report, please. Then",
            ),
            (
                "Send the rapport please today",
                "Send the rapport please today",
            ),
        ] {
            assert_eq!(steady(shown, heard).as_deref(), Some(then));
        }
        // It heard less than the bar shows, or fell into another language for a breath.
        for less in [
            "Send the",
            "Send the report. Please.",
            "Send the report please نعم",
        ] {
            assert_eq!(steady(shown, less), None, "{less}");
        }
        assert_eq!(steady("", "Send").as_deref(), Some("Send"));
        assert_eq!(steady("मैं घर", "मैं घर जा").as_deref(), Some("मैं घर जा"));
        assert_eq!(
            steady("Tôi đi", "Tôi đi làm việc").as_deref(),
            Some("Tôi đi làm việc")
        );
    }

    #[test]
    fn a_language_without_spaces_shows_all_but_its_last_letter() {
        let mut last = None;
        assert_eq!(
            finished_words("今天天气很好", false, &mut last),
            "今天天气很"
        );
        assert_eq!(
            finished_words("今天天气很好,我", false, &mut last),
            "今天天气很好,"
        );
        assert_eq!(
            steady("今天天气", "今天天气很好").as_deref(),
            Some("今天天气很好")
        );
        assert_eq!(words_of("用 iPhone打。 ok"), ["用", "iPhone", "打。", "ok"]);
    }

    /// Two seconds of speech outgrew the window. Returns the schedule after a preview of the
    /// first 1.2 s of it heard `text`, and what the bar shows then.
    fn caught_up(text: &str, words: &[(&str, u32, u32)]) -> (PreviewSchedule, Option<String>) {
        let mut chunker = PauseChunker::new(PauseChunkConfig::disabled());
        chunker.push(&vec![0.1; ms_to_samples(2_000)]);
        let mut schedule = PreviewSchedule::new();
        let clause = Clause {
            text: text.to_owned(),
            segments: Vec::new(),
            language: None,
            words: words
                .iter()
                .map(|&(text, start_ms, end_ms)| TimedWord {
                    text: text.to_owned(),
                    start_ms,
                    end_ms,
                })
                .collect(),
            lead_samples: 0,
        };
        let window = PreviewWindow {
            start: 0,
            end: ms_to_samples(1_200),
            silence_fill: 0,
            catching_up: true,
        };
        let shown = schedule.shown_after(&clause, &window, ms_to_samples(2_000), &chunker);
        (schedule, shown)
    }

    #[test]
    fn a_preview_moves_on_whatever_the_recognizer_writes() {
        let words = [("We", 0, 300), ("hoped", 300, 700), ("for", 700, 1_150)];
        // A dash of its own has no time. The previews used to stop here until the next pause.
        for text in ["We hoped for", "We hoped for -"] {
            let (schedule, shown) = caught_up(text, &words);
            assert_eq!(shown.as_deref(), Some("We hoped"), "{text}");
            assert!(schedule.from > 0, "{text}");
        }
        let (schedule, shown) = caught_up("We hoped for", &[]);
        assert_eq!(shown.as_deref(), Some("We hoped"));
        assert!(schedule.from > ms_to_samples(700));
    }

    #[test]
    fn the_last_word_waits_until_it_is_sure() {
        let mut last = None;
        assert_eq!(finished_words("Send the rep", false, &mut last), "Send the");
        assert_eq!(
            finished_words("Send the report", false, &mut last),
            "Send the"
        );
        assert_eq!(
            finished_words("Send the report.", false, &mut last),
            "Send the report."
        );
        assert_eq!(
            finished_words("Send the files", true, &mut last),
            "Send the files"
        );
        // What a recognizer makes of a breath, however often it hears it.
        for _ in 0..3 {
            assert_eq!(
                finished_words("Send the files. Yeah.", true, &mut last),
                "Send the files."
            );
        }
        assert_eq!(finished_words("Yeah, send", true, &mut last), "Yeah, send");
        assert_eq!(
            finished_words("Send it. Thank you.", true, &mut last),
            "Send it."
        );
        assert_eq!(finished_words("Uh, the", false, &mut last), "");
    }

    #[test]
    fn the_bar_never_ends_in_an_end_mark() {
        let shared = Mutex::new(StreamSharedState::default());
        let shown = |shared: &Mutex<StreamSharedState>| shared.lock().unwrap().live.shown.clone();
        assert!(show(&shared, "Is it done? "));
        assert_eq!(shown(&shared).as_deref(), Some("Is it done"));
        assert!(!show(&shared, "Is it done."));
        assert!(!show(&shared, "..."));
        assert!(show_preview(&shared, "Is it done? Then"));
        assert_eq!(shown(&shared).as_deref(), Some("Is it done? Then"));
        // The decode at a pause is kept whole for the rewrite.
        settle(&shared, "Is it done? Then go.".to_owned());
        assert_eq!(
            shared.lock().unwrap().live.settled.as_deref(),
            Some("Is it done? Then go.")
        );
    }
}
