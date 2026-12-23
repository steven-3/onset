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
        if state.run == Some(RunKind::Preview) {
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
        self.gate.lock().run = None;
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
        let text = (!text.is_empty()).then_some(text);
        if text.is_some() {
            live.shown.clone_from(&text);
        }
        live.settled = text;
    });
}

fn show(shared: &Mutex<StreamSharedState>, text: String) -> bool {
    !text.is_empty() && update_live(shared, |live| live.shown = Some(text))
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

pub(super) fn run_native_stream_loop(
    session: &mut Session,
    opts: &SttOptions,
    profile: ModelProfile,
    parakeet_buffered: bool,
    cmd_rx: Receiver<StreamCmd>,
    ready_tx: Sender<Result<()>>,
    shared: &Arc<Mutex<StreamSharedState>>,
) {
    let run_opts = build_run_options(opts, profile, None, false);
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
            StreamCmd::Feed { samples, .. } => {
                if failed.is_some() {
                    continue;
                }
                total_samples = total_samples.saturating_add(samples.len());
                match stream.feed(&samples) {
                    Ok(upd) => {
                        if upd.committed_changed {
                            show(shared, stream.text().committed.trim().to_owned());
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
                    convert_transcript(snap, opts, 0, samples_to_ms(total_samples), infer_ms)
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
    pub(super) opts: &'a SttOptions,
    pub(super) profile: ModelProfile,
    pub(super) trim: Option<TrimConfig>,
    pub(super) runs: RunControl,
    /// Leaves out what others say. `None` where nobody asked for that.
    pub(super) own_voice: Option<OwnVoice>,
    pub(super) text: String,
    pub(super) segments: Vec<Segment>,
    pub(super) language: Option<String>,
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
        let part = start..start + samples.len();
        own_voice.look(part.end);
        let known = own_voice.only_user(samples, start);
        let mut decoded = self.decode(&known, start_ms, silence_fill, force_word_timings, None);
        let decoded_at = Instant::now();
        let changed = own_voice.learn(&part, || {
            self.runs.cancel.is_cancelled()
                || (self.runs.gate.lock().finishing && decoded_at.elapsed() >= LATE_LOOK)
        });
        if changed && matches!(decoded, Ok(Decoded::Clause(_) | Decoded::Silent)) {
            let user = own_voice.only_user(samples, start);
            decoded = self.decode(&user, start_ms, silence_fill, force_word_timings, None);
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
        let run_opts = build_run_options(self.opts, self.profile, prompt, force_word_timings);
        let mut pcm = raise_soft_speech(pcm);
        if silence_fill > 0 {
            pcm.to_mut().extend(std::iter::repeat_n(0.0, silence_fill));
        }
        let raw = match self.session.run(&pcm, &run_opts) {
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
        let language = raw.language.clone();
        let converted = convert_transcript(
            raw,
            self.opts,
            start_ms.saturating_add(lead_ms),
            samples_to_ms(samples.len()),
            0,
        );
        Ok(Decoded::Clause(Clause {
            text: converted.text,
            segments: converted.segments,
            language,
            words,
            lead_samples,
        }))
    }

    fn commit(&mut self, clause: Clause) {
        if self.language.is_none() {
            self.language = clause.language;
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
/// word the recognizer can only guess, so its last word waits until a later preview, which
/// heard more of it, ends with the same word. The full stop the recognizer puts before the
/// silence a preview ends in is left out.
fn finished_words<'a>(text: &'a str, last_word: &mut Option<String>) -> &'a str {
    let text = text.trim_end();
    let word = text.split_whitespace().last().map(fold);
    let agreed = word.is_some() && word == *last_word;
    *last_word = word;
    if agreed {
        text.trim_end_matches('.')
    } else {
        text.rsplit_once(char::is_whitespace)
            .map_or("", |(head, _)| head.trim_end())
    }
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
    /// A preview catching up heard words without timings, so it cannot tell where to move to.
    /// Previews wait for the next pause.
    stalled: bool,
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
            stalled: false,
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
        self.shown_words = self.kept.split_whitespace().count();
        self.stalled = false;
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
        if self.stalled {
            return None;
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
        let tokens: Vec<&str> = clause.text.split_whitespace().collect();
        let folded: Vec<String> = tokens.iter().map(|word| fold(word)).collect();
        let words = &clause.words;
        let timed = words.len() == tokens.len()
            && words.iter().zip(&tokens).all(|(w, t)| w.text.trim() == *t);
        let at = |ms: u32| window.start + clause.lead_samples + ms_to_samples(ms);
        // The window starts on the last kept word. Its first word is that one, heard as the
        // same word or as one that ends where it did.
        let seam = self.kept.split_whitespace().last().map(fold);
        let skip = usize::from(
            seam.is_some()
                && (folded.first() == seam.as_ref()
                    || (timed
                        && words
                            .first()
                            .zip(self.seam_end)
                            .is_some_and(|(first, end)| {
                                at(first.end_ms) <= end + ms_to_samples(PREVIEW_SNAP_MS * 2)
                            }))),
        );
        let shown = (!window.catching_up).then(|| {
            let heard = tokens[skip..].join(" ");
            without_stray_stops(&join_chunk_text(
                &self.kept,
                finished_words(&heard, &mut self.last_word),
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
                            && end + ms_to_samples(PREVIEW_SNAP_MS * 2) <= window.end))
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
                self.kept = join_chunk_text(&self.kept, &tokens[skip..skip + agreed].join(" "));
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
        self.window_words = heard[agreed..].to_vec();
        // Without word timings a window catching up cannot tell where to move to, and the same
        // window would decode the same again.
        self.stalled = window.catching_up && !timed;
        // Catching up shows the kept words once they reach past what the bar shows.
        let shown = shown.or_else(|| {
            (self.kept.split_whitespace().count() > self.shown_words)
                .then(|| without_stray_stops(&self.kept))
        })?;
        self.shown_words = shown.split_whitespace().count();
        Some(shown)
    }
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
                            if let Some((schedule, _)) = preview.as_mut() {
                                schedule.restart(
                                    chunker.base_sample(),
                                    active_cut.end_sample,
                                    &clause.text,
                                );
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
                                                show(shared, join_chunk_text(&clauses.text, &tail))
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
            StreamCmd::Feed {
                samples,
                speech_end: end,
            } => {
                if failed.is_some() {
                    continue;
                }
                if end != speech_end {
                    unsettle(shared);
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
                let infer_ms = elapsed_ms(started_at);
                let out = tail_res.map(|()| Transcript {
                    text: std::mem::take(&mut clauses.text),
                    segments: std::mem::take(&mut clauses.segments),
                    language: clauses
                        .language
                        .take()
                        .or_else(|| normalize_language(&clauses.opts.language)),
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
