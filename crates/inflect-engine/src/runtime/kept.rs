//! Dictations that were cancelled or failed, on their way into History.
//!
//! A cancel ends the dictation for the user at once, and so does a speech helper that fails, a
//! model that does not load or a microphone that goes away (`failure.rs`). What it had produced
//! is finished on the `inflect-kept` thread, without a language model: audio is transcribed, and
//! the built-in clean-up turns the transcript into the text that is kept. Nothing is pasted.
//!
//! The recognizer belongs to the dictation in progress. Audio waits while a dictation runs and
//! while no speech model is loaded. A pass on it is started in a turn of the recognizer's
//! interrupter, and the key going down ends that turn, so the pass gives the recognizer back
//! within one decoding step. The audio goes back to the front of the queue and is tried again
//! once the engine is idle. A recognizer without an interrupter runs its pass to the end.
//!
//! At most `MAX_WAITING` recordings and `MAX_WAITING_MS` of audio wait. Past either, the oldest
//! waiting recording is given up, and the log says so without its words. Turning History off
//! and clearing it give up everything that waits, and a pass in flight is interrupted. Quitting
//! first gives what waits `KEPT_WAIT` to finish and be saved, or `CUT_OFF_WAIT` when it cut a
//! dictation off, then gives up the rest the same way.

use super::field::{Moment, SecureField};
use super::rewrite::{About, written_by_rules};
use super::{EngineMsg, epoch_ms, next_unique_id};
use crate::log::{LogEvent, LogSender};
use inflect_audio::trim_to_speech;
use inflect_core::{
    AppContext, AppliedStyle, CancelledDictation, CancelledStage, CodePlace, HistoryEntry,
    HistoryId, HistoryStatus, InflectError, Made, Mode, ModelId, Rewrite, SessionId, SessionState,
    SttEngine, SttInterrupt, SttOptions, Timings, Transcript,
};
use inflect_text::{Formatting, OwnName, Spoken, VocabMatcher};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Recordings that may wait for the recognizer at once.
pub(super) const MAX_WAITING: usize = 8;
/// Audio that may wait for the recognizer at once: five minutes.
pub(super) const MAX_WAITING_MS: u64 = 5 * 60 * 1_000;
/// Times a recording is tried before it is given up. An interrupted pass does not count.
const MAX_ATTEMPTS: u8 = 2;
/// How long quitting waits for a pass to end once interrupted, and again once the recognizer
/// was stopped.
const QUIT_WAIT: Duration = Duration::from_secs(1);
/// How long quitting lets cancelled dictations finish and be saved.
const KEPT_WAIT: Duration = Duration::from_secs(2);
/// The same when quitting cut a dictation off, whose whole recording may be left to transcribe.
/// The Windows app is ended 5 s after it was asked to quit, with `QUIT_WAIT` still to come.
const CUT_OFF_WAIT: Duration = Duration::from_secs(if cfg!(windows) { 3 } else { 10 });
/// How long saving a cancelled dictation waits for the looks at its field. A look that has not
/// ended by then counts as one that found a password field.
const FIELD_LOOK_WAIT: Duration = Duration::from_millis(500);
const SAMPLE_RATE: u64 = 16_000;

/// What the dictation was, when it was cancelled or failed.
pub(super) struct KeptContext {
    pub(super) mode: Mode,
    /// The model that heard the dictation. Audio transcribed later names the model that did it.
    pub(super) model: ModelId,
    pub(super) app: Option<AppContext>,
    pub(super) style: Option<AppliedStyle>,
    /// How the rewrite went, when it had ended: the words are then the ones it left.
    pub(super) rewrite: Option<Rewrite>,
    /// What made it. The language comes with the transcript.
    pub(super) made: Made,
    pub(super) ended_at_ms: u64,
    /// What History says happened to the words.
    pub(super) status: HistoryStatus,
    pub(super) timings: Timings,
    pub(super) matcher: Arc<VocabMatcher>,
    /// The smart formatting setting when the dictation ended.
    pub(super) smart_formatting: bool,
    pub(super) to_mail: bool,
    pub(super) place: CodePlace,
    pub(super) own_name: Arc<OnceLock<Option<OwnName>>>,
    pub(super) opts: SttOptions,
    /// The looks at the field the words were meant for, the one at the end included.
    pub(super) field: Arc<SecureField>,
}

pub(super) enum KeptText {
    /// Audio for the recognizer.
    Audio(Vec<f32>),
    /// The transcript was ready. The clean-up is left.
    Transcript(Transcript),
    /// The text was ready to paste.
    Final {
        raw_text: String,
        final_text: String,
        audio_ms: u32,
    },
}

struct KeptJob {
    context: KeptContext,
    text: KeptText,
    attempts: u8,
}

impl KeptJob {
    fn audio_ms(&self) -> u64 {
        match &self.text {
            KeptText::Audio(samples) => samples.len() as u64 * 1_000 / SAMPLE_RATE,
            _ => 0,
        }
    }
}

#[derive(Default)]
struct KeptState {
    jobs: VecDeque<KeptJob>,
    /// Ends with Clear and with History off. Work from an older generation is not kept.
    generation: u64,
    /// A dictation runs. Audio waits, and a pass in flight was interrupted.
    dictating: bool,
    /// The speech model the recognizer holds, as the engine knows it. `None` while none is
    /// loaded and while one loads.
    model: Option<ModelId>,
    /// The worker holds a job.
    running: bool,
    /// The job the worker holds is audio, which needs the recognizer.
    running_audio: bool,
    /// Finished entries sent to the engine that it has not handed to History yet.
    ready: usize,
    quitting: bool,
    exited: bool,
}

impl KeptState {
    fn audio_waiting(&self) -> impl Iterator<Item = &KeptJob> {
        self.jobs
            .iter()
            .filter(|job| matches!(job.text, KeptText::Audio(_)))
    }
}

struct Shared {
    state: Mutex<KeptState>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, KeptState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub(super) struct KeptWorker {
    shared: Arc<Shared>,
    interrupter: Option<Arc<dyn SttInterrupt>>,
    log: LogSender,
    handle: Option<JoinHandle<()>>,
}

impl KeptWorker {
    pub(super) fn spawn(
        stt: Arc<Mutex<Box<dyn SttEngine>>>,
        interrupter: Option<Arc<dyn SttInterrupt>>,
        engine_tx: mpsc::Sender<EngineMsg>,
        log: LogSender,
    ) -> inflect_core::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(KeptState::default()),
            changed: Condvar::new(),
        });
        let worker = Worker {
            shared: shared.clone(),
            stt,
            interrupter: interrupter.clone(),
            engine_tx,
            log: log.clone(),
        };
        let handle = thread::Builder::new()
            .name("inflect-kept".to_owned())
            .spawn(move || worker.run())
            .map_err(|err| InflectError::Io(format!("spawn kept thread: {err}")))?;
        Ok(Self {
            shared,
            interrupter,
            log,
            handle: Some(handle),
        })
    }

    /// Queues what a dictation produced. Audio past the bounds pushes out the oldest.
    pub(super) fn keep(&self, context: KeptContext, text: KeptText) {
        let mut state = self.shared.lock();
        if state.quitting {
            return;
        }
        state.jobs.push_back(KeptJob {
            context,
            text,
            attempts: 0,
        });
        loop {
            let count = state.audio_waiting().count();
            let waiting_ms: u64 = state.audio_waiting().map(KeptJob::audio_ms).sum();
            if count <= MAX_WAITING && (waiting_ms <= MAX_WAITING_MS || count <= 1) {
                break;
            }
            let oldest = state
                .jobs
                .iter()
                .position(|job| matches!(job.text, KeptText::Audio(_)))
                .expect("waiting audio");
            let dropped = state.jobs.remove(oldest).expect("oldest job");
            self.log_dropped(&dropped, "queue_full");
        }
        self.shared.changed.notify_all();
    }

    /// A dictation started. A pass in flight gives the recognizer back.
    pub(super) fn dictation_started(&self) {
        let mut state = self.shared.lock();
        state.dictating = true;
        if state.running {
            self.interrupt();
        }
    }

    pub(super) fn dictation_ended(&self) {
        self.shared.lock().dictating = false;
        self.shared.changed.notify_all();
    }

    pub(super) fn set_model(&self, model: Option<ModelId>) {
        self.shared.lock().model = model;
        self.shared.changed.notify_all();
    }

    /// Audio waits for a speech model, or a pass on it is giving the recognizer back.
    pub(super) fn needs_model(&self) -> bool {
        let state = self.shared.lock();
        state.model.is_none() && (state.running_audio || state.audio_waiting().next().is_some())
    }

    /// Anything is waiting or with the worker. The model stays loaded meanwhile.
    pub(super) fn is_busy(&self) -> bool {
        let state = self.shared.lock();
        state.running || !state.jobs.is_empty()
    }

    /// A cancelled dictation has not reached History's thread yet.
    pub(super) fn has_unsaved(&self) -> bool {
        let state = self.shared.lock();
        state.running || !state.jobs.is_empty() || state.ready > 0
    }

    /// The engine took a finished entry.
    fn taken(&self) {
        let mut state = self.shared.lock();
        state.ready = state.ready.saturating_sub(1);
    }

    pub(super) fn generation(&self) -> u64 {
        self.shared.lock().generation
    }

    /// Gives up the audio that waits for a model that is not coming.
    pub(super) fn drop_audio(&self, reason: &'static str) {
        let mut state = self.shared.lock();
        let jobs = std::mem::take(&mut state.jobs);
        for job in jobs {
            if matches!(job.text, KeptText::Audio(_)) {
                self.log_dropped(&job, reason);
            } else {
                state.jobs.push_back(job);
            }
        }
        self.shared.changed.notify_all();
    }

    /// Interrupts a pass in flight, keeping its audio, so the engine can take the recognizer.
    pub(super) fn yield_recognizer(&self) {
        let state = self.shared.lock();
        if state.running && !state.dictating {
            self.interrupt();
        }
    }

    /// Gives up everything not yet kept, as History was cleared or turned off.
    pub(super) fn forget(&self, reason: &'static str) {
        let mut state = self.shared.lock();
        state.generation = state.generation.wrapping_add(1);
        for job in std::mem::take(&mut state.jobs) {
            self.log_dropped(&job, reason);
        }
        // During a dictation the pass in flight was already interrupted, and interrupting
        // again could end the dictation's own pass.
        if state.running && !state.dictating {
            self.interrupt();
        }
        self.shared.changed.notify_all();
    }

    /// Stops the worker. A pass in flight is interrupted, then, if it does not end, the
    /// recognizer is stopped. Returns within about two seconds either way.
    pub(super) fn shut_down(&mut self) {
        let mut state = self.shared.lock();
        state.quitting = true;
        state.generation = state.generation.wrapping_add(1);
        for job in std::mem::take(&mut state.jobs) {
            self.log_dropped(&job, "quit");
        }
        if state.running && !state.dictating {
            self.interrupt();
        }
        self.shared.changed.notify_all();
        let (state, waited) = self.wait_for_exit(state);
        let exited = if waited {
            true
        } else {
            if let Some(interrupter) = &self.interrupter {
                interrupter.stop();
            }
            self.wait_for_exit(state).1
        };
        if exited && let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    fn wait_for_exit<'a>(
        &self,
        state: MutexGuard<'a, KeptState>,
    ) -> (MutexGuard<'a, KeptState>, bool) {
        let (state, _) = self
            .shared
            .changed
            .wait_timeout_while(state, QUIT_WAIT, |state| !state.exited)
            .unwrap_or_else(|e| e.into_inner());
        let exited = state.exited;
        (state, exited)
    }

    fn interrupt(&self) {
        if let Some(interrupter) = &self.interrupter {
            interrupter.interrupt();
        }
    }

    fn log_dropped(&self, job: &KeptJob, reason: &'static str) {
        if matches!(job.text, KeptText::Audio(_)) {
            self.log.emit(LogEvent::KeptAudioDropped {
                at_ms: epoch_ms(),
                audio_ms: u32::try_from(job.audio_ms()).unwrap_or(u32::MAX),
                reason,
            });
        }
    }
}

struct Worker {
    shared: Arc<Shared>,
    stt: Arc<Mutex<Box<dyn SttEngine>>>,
    interrupter: Option<Arc<dyn SttInterrupt>>,
    engine_tx: mpsc::Sender<EngineMsg>,
    log: LogSender,
}

enum Heard {
    Kept(HistoryEntry),
    Nothing,
    Interrupted(KeptJob),
    /// The recognizer failed. The audio is tried again, up to `MAX_ATTEMPTS` times.
    Failed(KeptJob),
}

impl Worker {
    fn run(self) {
        loop {
            let Some((job, turn, model, generation)) = self.next_job() else {
                let mut state = self.shared.lock();
                state.exited = true;
                self.shared.changed.notify_all();
                return;
            };
            let heard = self.finish(job, turn, model);
            let mut state = self.shared.lock();
            state.running = false;
            state.running_audio = false;
            let current = generation == state.generation && !state.quitting;
            match heard {
                Heard::Kept(entry) if current => {
                    state.ready += 1;
                    let _ = self.engine_tx.send(EngineMsg::KeptReady {
                        entry: Box::new(entry),
                        generation,
                    });
                }
                Heard::Interrupted(job) if current => state.jobs.push_front(job),
                Heard::Failed(mut job) if current => {
                    job.attempts += 1;
                    if job.attempts < MAX_ATTEMPTS {
                        state.jobs.push_front(job);
                    } else {
                        self.log.emit(LogEvent::KeptAudioDropped {
                            at_ms: epoch_ms(),
                            audio_ms: u32::try_from(job.audio_ms()).unwrap_or(u32::MAX),
                            reason: "transcription_failed",
                        });
                    }
                    // The recognizer may have lost its model, as when its helper died.
                    state.model = None;
                    let _ = self.engine_tx.send(EngineMsg::KeptNeedsModel);
                }
                _ => {}
            }
            if state.jobs.is_empty() {
                let _ = self.engine_tx.send(EngineMsg::KeptIdle);
            }
            self.shared.changed.notify_all();
        }
    }

    /// Waits for a job it may start: text at any time, audio when no dictation runs and a
    /// model is loaded. `None` when quitting.
    #[allow(clippy::type_complexity)]
    fn next_job(&self) -> Option<(KeptJob, u64, Option<ModelId>, u64)> {
        let mut state = self.shared.lock();
        loop {
            if state.quitting {
                return None;
            }
            let ready = state.jobs.iter().position(|job| {
                !matches!(job.text, KeptText::Audio(_))
                    || (!state.dictating && state.model.is_some())
            });
            if let Some(index) = ready {
                let job = state.jobs.remove(index).expect("ready job");
                state.running = true;
                state.running_audio = matches!(job.text, KeptText::Audio(_));
                // Read while no dictation runs: a key press from here on ends this turn.
                let turn = self.interrupter.as_ref().map_or(0, |i| i.turn());
                return Some((job, turn, state.model.clone(), state.generation));
            }
            state = self
                .shared
                .changed
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
    }

    fn finish(&self, job: KeptJob, turn: u64, model: Option<ModelId>) -> Heard {
        let KeptJob {
            context,
            text,
            attempts,
        } = job;
        let (transcript, model) = match text {
            KeptText::Final {
                raw_text,
                final_text,
                audio_ms,
            } => {
                let model = context.model.clone();
                return entry(context, model, raw_text, final_text, audio_ms, None);
            }
            KeptText::Transcript(transcript) => (transcript, context.model.clone()),
            KeptText::Audio(samples) => {
                let Some(model) = model else {
                    return Heard::Interrupted(KeptJob {
                        context,
                        text: KeptText::Audio(samples),
                        attempts,
                    });
                };
                let heard = self.transcribe(&samples, &context.opts, turn);
                match heard {
                    Ok(Some(transcript)) => (transcript, model),
                    Ok(None) => {
                        return Heard::Interrupted(KeptJob {
                            context,
                            text: KeptText::Audio(samples),
                            attempts,
                        });
                    }
                    Err(_) => {
                        return Heard::Failed(KeptJob {
                            context,
                            text: KeptText::Audio(samples),
                            attempts,
                        });
                    }
                }
            }
        };
        let about = About {
            to_mail: context.to_mail,
            place: context.place,
            own_name: context.own_name.get().and_then(Option::as_ref),
            nearby: None,
        };
        let final_text = written_by_rules(
            Spoken::Heard(&transcript.text),
            &context.mode,
            &context.matcher,
            Formatting::for_language(context.smart_formatting, transcript.language.as_deref()),
            about,
        )
        .map_or_else(|_| transcript.text.clone(), |(polished, _)| polished.text);
        let infer_ms = Some(transcript.infer_ms);
        let mut context = context;
        context.made.language = transcript.language;
        entry(
            context,
            model,
            transcript.text,
            final_text,
            transcript.audio_ms,
            infer_ms,
        )
    }

    /// One pass of the recognizer over the speech in `samples`. `Ok(None)` when a dictation
    /// took the recognizer back first.
    fn transcribe(
        &self,
        samples: &[f32],
        opts: &SttOptions,
        turn: u64,
    ) -> inflect_core::Result<Option<Transcript>> {
        let speech = trim_to_speech(samples);
        if speech.is_empty() {
            return Ok(Some(Transcript {
                text: String::new(),
                segments: Vec::new(),
                language: None,
                audio_ms: 0,
                infer_ms: 0,
            }));
        }
        let mut stt = self
            .stt
            .lock()
            .map_err(|_| InflectError::Stt("stt lock poisoned".to_owned()))?;
        if !stt.is_loaded() {
            return Err(InflectError::NoModel);
        }
        let started = Instant::now();
        let heard = stt.transcribe_unless_interrupted(speech, opts, turn);
        drop(stt);
        heard.map(|heard| {
            heard.map(|mut transcript| {
                if transcript.infer_ms == 0 {
                    transcript.infer_ms = super::elapsed_ms(started);
                }
                transcript
            })
        })
    }
}

fn entry(
    context: KeptContext,
    model: ModelId,
    raw_text: String,
    final_text: String,
    audio_ms: u32,
    stt_ms: Option<u32>,
) -> Heard {
    if final_text.trim().is_empty() {
        return Heard::Nothing;
    }
    let sensitive = context.field.seen_by(Instant::now() + FIELD_LOOK_WAIT);
    Heard::Kept(HistoryEntry {
        id: HistoryId::new(next_unique_id("hist")),
        created_at: context.ended_at_ms,
        raw_text,
        final_text,
        mode: context.mode.id,
        model,
        app: context.app,
        audio_ms,
        timings: Timings {
            stt_ms: context.timings.stt_ms.or(stt_ms),
            ..context.timings
        },
        status: context.status,
        sensitive,
        blocked_by: None,
        style: context.style,
        rewrite: context.rewrite,
        made: Some(context.made),
    })
}

/// The engine's side: what a cancel hands over, and when the recognizer may take it.
impl super::EngineActor {
    pub(super) fn execute_keep_cancelled(&mut self, cancelled: CancelledDictation) {
        let CancelledDictation {
            session,
            stage,
            timings,
        } = cancelled;
        self.look_at_field(session, Moment::Cancel);
        let mut context = self.kept_context(session, timings);
        let text = match stage {
            CancelledStage::Recording => match self.captured_for_transcribe.take() {
                Some((captured_session, captured))
                    if captured_session == session && captured.speech.is_some() =>
                {
                    // The helper serves one stream at a time and the next dictation needs it.
                    drop(captured.stream);
                    KeptText::Audio(captured.samples)
                }
                _ => return,
            },
            CancelledStage::Transcribing => match self.pending_transcribe.take() {
                Some(pending) if pending.session == session => {
                    drop(pending.captured.stream);
                    KeptText::Audio(pending.captured.samples)
                }
                _ => {
                    // The transcription is running. What it hears, or the audio it gives back
                    // when the cancel ends its pass, arrives as `TranscriptDone`.
                    self.cancelled_in_flight
                        .insert(session, (context, self.kept.generation()));
                    return;
                }
            },
            CancelledStage::Polishing { transcript } => {
                // The rules write it from what was heard.
                context.rewrite = None;
                KeptText::Transcript(transcript)
            }
            CancelledStage::Delivering {
                raw_text,
                final_text,
                audio_ms,
            } => KeptText::Final {
                raw_text,
                final_text,
                audio_ms,
            },
        };
        self.kept.keep(context, text);
    }

    pub(super) fn kept_context(&self, session: SessionId, timings: Timings) -> KeptContext {
        let context = self.session_context(session);
        KeptContext {
            mode: context.mode,
            model: context.model,
            app: context.app,
            style: context.style,
            rewrite: context.rewrite,
            made: context.made,
            ended_at_ms: epoch_ms(),
            status: HistoryStatus::Cancelled,
            timings,
            matcher: self.matcher_for(session),
            smart_formatting: self.settings.smart_formatting,
            to_mail: self.about(session).to_mail,
            place: self.about(session).place,
            own_name: self.own_name.clone(),
            opts: self.stt_options_for(session),
            field: self.field_of(session).unwrap_or_default(),
        }
    }

    /// The transcription of a dictation cancelled while it ran ended. Its transcript, or the
    /// audio it gave back unheard, goes to History.
    pub(super) fn cancelled_transcript_done(
        &mut self,
        session: SessionId,
        result: inflect_core::Result<Transcript>,
        unheard: Option<Vec<f32>>,
    ) {
        let Some((context, generation)) = self.cancelled_in_flight.remove(&session) else {
            return;
        };
        if generation != self.kept.generation() || !self.settings.history.enabled {
            return;
        }
        match (result, unheard) {
            (_, Some(samples)) => self.kept.keep(context, KeptText::Audio(samples)),
            (Ok(transcript), None) => self.kept.keep(context, KeptText::Transcript(transcript)),
            (Err(_), None) => {}
        }
    }

    pub(super) fn kept_ready(&mut self, entry: HistoryEntry, generation: u64) {
        self.kept.taken();
        if generation == self.kept.generation() && self.settings.history.enabled {
            self.keep_in_history(entry);
        }
    }

    /// The worker found the recognizer without its model, as when its helper died.
    pub(super) fn kept_needs_model(&mut self) {
        let alive = self.stt.try_lock().map_or(true, |stt| stt.is_loaded());
        if alive {
            self.kept.set_model(self.loaded_model.clone());
        } else {
            self.loaded_model = None;
            self.loaded_capabilities = None;
            if self.session == SessionState::Idle {
                self.ensure_model_for_kept();
            } else if matches!(self.session, SessionState::Recording { .. })
                || self.pending_transcribe.is_some()
            {
                // The dictation that took the recognizer back needs it.
                self.execute_warm_model();
            }
        }
    }

    /// Loads the speech model for audio that waits for one, once the engine is idle. Audio no
    /// installed model can transcribe is given up. After a load that failed it starts one
    /// more, then the audio waits for the next load something else starts.
    pub(super) fn ensure_model_for_kept(&mut self) {
        if self.session != SessionState::Idle
            || self.model_load_in_flight.is_some()
            || !self.speech_loads.may_try_for_kept()
            || !self.kept.needs_model()
        {
            return;
        }
        if let Some(id) = self.loaded_model.clone() {
            self.kept.set_model(Some(id));
            return;
        }
        match self.next_speech_model() {
            Some(installed) => {
                self.start_model_load(installed.spec.id, installed.path);
                self.speech_loads.for_kept = true;
            }
            None => self.kept.drop_audio("model_unavailable"),
        }
    }

    /// Ends the dictation in progress, if any, and lets it and those cancelled before go to
    /// History before the engine quits, for a bounded time. Only their messages are handled
    /// meanwhile; the engine no longer answers anything else.
    pub(super) fn finish_dictations_before_quitting(&mut self, rx: &mpsc::Receiver<EngineMsg>) {
        let wait = if self.session == SessionState::Idle {
            KEPT_WAIT
        } else {
            self.cut_dictation_off();
            CUT_OFF_WAIT
        };
        let deadline = Instant::now() + wait;
        while self.kept_work_can_finish() {
            let now = Instant::now();
            if now >= deadline {
                return;
            }
            match rx.recv_timeout(deadline - now) {
                Ok(
                    msg @ (EngineMsg::KeptReady { .. }
                    | EngineMsg::KeptIdle
                    | EngineMsg::KeptNeedsModel
                    | EngineMsg::TranscriptDone { .. }
                    | EngineMsg::ModelLoaded { .. }
                    | EngineMsg::DeliverDone { .. }
                    | EngineMsg::HistorySaved { .. }),
                ) => {
                    let _ = self.handle_msg(msg);
                }
                Ok(_) => {}
                Err(_) => return,
            }
        }
    }

    /// Ends the dictation in progress as a cancel does, except that what the recognizer already
    /// did is not thrown away: a recording ends as on release, and a transcription under way
    /// runs on. A paste that has begun cannot be taken back, and stays the session.
    fn cut_dictation_off(&mut self) {
        let keep = self.settings.history.enabled;
        if keep {
            self.end_dictation_at(epoch_ms());
        }
        let heard_out = keep && matches!(self.session, SessionState::Transcribing { .. });
        if heard_out || self.cancel_active_session_internal() {
            self.apply_session_event(self.cancel_event());
        }
    }

    /// A paste has not ended, or something cancelled is not yet in History and the recognizer it
    /// needs is there or on its way.
    fn kept_work_can_finish(&self) -> bool {
        if self.session != SessionState::Idle {
            return true;
        }
        let waiting = self.kept.has_unsaved() || !self.cancelled_in_flight.is_empty();
        waiting && (!self.kept.needs_model() || self.model_load_in_flight.is_some())
    }

    /// Gives up what cancelled dictations left that is not yet in History.
    pub(super) fn forget_kept_dictations(&mut self, reason: &'static str) {
        self.cancelled_in_flight.clear();
        self.kept.forget(reason);
        self.rearm_idle_unload();
    }
}
