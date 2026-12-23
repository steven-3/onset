use super::failure::Fault;
use super::{
    ActiveCapture, CaptureOutput, EngineActor, EngineMsg, ObserverEvent, PendingTranscribe, Reply,
    StopCaptureCmd, StyleState, elapsed_ms, epoch_ms,
};
use crate::engine::TranscriptionRun;
use crate::log::ModelLoadKind;
use inflect_audio::{VadEvent, VoiceActivityDetector, read_wav_16k_mono};
use inflect_core::{
    AudioLevel, AudioSource, InflectError, LiveText, Mode, ModeId, ModelCapabilities, ModelId,
    Result, SessionEvent, SessionId, SessionState, SttEngine, SttOptions, SttStream, Timings,
    Transcript, copy,
};
use inflect_text::Formatting;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const PUMP_POLL_INTERVAL: Duration = Duration::from_millis(15);
const LEVEL_THROTTLE: Duration = Duration::from_millis(50);

impl EngineActor {
    pub(super) fn execute_warm_model(&mut self) {
        // Finding the local language model reads the models folder. Queue it so that capture,
        // which this effect precedes, does not wait for it.
        let _ = self.self_tx.send(EngineMsg::WarmLocalLlm);

        let target_id = self
            .active_meta
            .as_ref()
            .map(|m| m.model.clone())
            .or_else(|| self.settings.speech_model.clone())
            .or_else(|| {
                self.resolve_speech_model()
                    .ok()
                    .flatten()
                    .map(|installed| installed.spec.id)
            });

        let Some(model_id) = target_id else {
            if let Some(session) = self.session.session_id() {
                self.fail_dictation(session, Fault::Load, InflectError::NoModel, None);
            }
            return;
        };

        if self.model_load_in_flight.as_ref() == Some(&model_id) {
            return;
        }
        if self.loaded_model.as_ref() == Some(&model_id) {
            let still_alive = self.stt.try_lock().map_or(true, |s| s.is_loaded());
            if still_alive {
                return;
            }
            self.loaded_model = None;
            self.loaded_capabilities = None;
        }

        let installed = match self.models.find_installed(&model_id) {
            Ok(Some(installed)) => installed,
            Ok(None) => {
                if let Some(session) = self.session.session_id() {
                    self.fail_dictation(session, Fault::Load, InflectError::NoModel, None);
                }
                return;
            }
            Err(error) => {
                if let Some(session) = self.session.session_id() {
                    self.fail_dictation(session, Fault::Load, error, None);
                }
                return;
            }
        };

        self.start_model_load(model_id, installed.path);
    }

    /// Loads `model_id` on its own thread. `ModelLoaded` reports the outcome.
    pub(super) fn start_model_load(&mut self, model_id: ModelId, path: PathBuf) {
        self.model_load_in_flight = Some(model_id.clone());
        // Cancelled audio waits until the engine knows which model it will run on.
        self.kept.set_model(None);
        let stt = self.stt.clone();
        let tx = self.self_tx.clone();
        let _ = thread::Builder::new()
            .name("inflect-model-load".to_owned())
            .spawn(move || {
                let started = Instant::now();
                let result = match stt.lock() {
                    Ok(mut engine) => engine.load(&path).map(|()| engine.capabilities()),
                    Err(_) => Err(InflectError::Stt("stt lock poisoned".to_owned())),
                };
                let _ = tx.send(EngineMsg::ModelLoaded {
                    model_id,
                    load_ms: elapsed_ms(started),
                    result,
                });
            });
    }

    /// At key down, queued behind capture. The language model waits for the dictation's style
    /// when the app is still being read: the style decides which instructions to prime.
    pub(super) fn warm_for_dictation(&mut self) {
        self.warm_delivery();
        let looking = self
            .active_meta
            .as_ref()
            .is_some_and(|m| matches!(m.style, StyleState::Looking { .. }));
        if !looking {
            self.warm_local_llm_if_active();
        }
    }

    fn warm_delivery(&mut self) {
        if !self.delivery_warmed {
            self.delivery_warmed = true;
            let front_app = self.front_app.clone();
            if let Ok(handle) = thread::Builder::new()
                .name("inflect-deliver-warm".to_owned())
                .spawn(move || {
                    let _ = front_app.current();
                })
            {
                self.warm_up_threads.retain(|h| !h.is_finished());
                self.warm_up_threads.push(handle);
            }
        }
    }

    /// The mode of the dictation under way (of `session`, when given), or the selected one.
    pub(super) fn dictation_mode(&self, session: Option<SessionId>) -> Mode {
        self.active_meta
            .as_ref()
            .filter(|m| session.is_none_or(|s| m.session == s))
            .map(|m| m.mode.clone())
            .unwrap_or_else(|| self.resolve_mode(&self.settings.mode))
    }

    pub(super) fn execute_start_capture(&mut self, session: SessionId) {
        if let Some(old) = self.active_capture.take() {
            let _ = old.stop_tx.send(StopCaptureCmd { discard: true });
            if let Ok(output) = old.handle.join() {
                self.audio = Some(output.audio);
            }
        }

        let Some(audio) = self.audio.take() else {
            let error = InflectError::Audio("audio source unavailable".to_owned());
            self.fail_dictation(session, Fault::Capture, error, None);
            return;
        };

        let (stop_tx, stop_rx) = mpsc::channel::<StopCaptureCmd>();
        let (stream_tx, stream_rx) = mpsc::channel::<Box<dyn SttStream>>();

        let device = self.settings.mic_device.clone();
        let engine_tx = self.self_tx.clone();
        let want_ahead = self.may_rewrite_ahead();
        let handle = thread::Builder::new()
            .name("inflect-audio-pump".to_owned())
            .spawn(move || {
                run_audio_pump(
                    session, audio, device, want_ahead, stop_rx, stream_rx, engine_tx,
                )
            });

        match handle {
            Ok(handle) => {
                self.active_capture = Some(ActiveCapture {
                    session,
                    stop_tx,
                    stream_tx,
                    stream_requested: false,
                    handle,
                });
                // Opening the recognizer stream is a round trip to the speech helper. Capture
                // and the recording status must not wait for it, so it is queued behind them.
                // The pump holds the audio until the stream arrives.
                if self.loaded_model.is_some() && self.model_load_in_flight.is_none() {
                    let _ = self.self_tx.send(EngineMsg::AttachStream { session });
                }
            }
            Err(err) => {
                self.apply_session_event(SessionEvent::Failed {
                    session,
                    error: InflectError::Io(format!("spawn audio pump: {err}")),
                });
            }
        }
    }

    /// Opens the recognizer stream for the capture of `session`, unless it already has one.
    pub(super) fn attach_stream_to_running_capture(&mut self, session: SessionId) {
        let stream_tx = self
            .active_capture
            .as_ref()
            .filter(|c| c.session == session && !c.stream_requested)
            .map(|c| c.stream_tx.clone());
        if let Some(stream_tx) = stream_tx {
            let requested = self.attach_stream_to_capture(session, stream_tx);
            if let Some(capture) = self.active_capture.as_mut()
                && capture.session == session
            {
                capture.stream_requested = requested;
            }
        }
    }

    fn attach_stream_to_capture(
        &self,
        session: SessionId,
        stream_tx: mpsc::Sender<Box<dyn SttStream>>,
    ) -> bool {
        let opts = self.build_stt_options();
        if let Ok(mut stt) = self.stt.try_lock() {
            if !stt.is_loaded() {
                return false;
            }
            if let Ok(stream) = stt.start_stream(&opts) {
                let _ = stream_tx.send(stream);
                return true;
            }
            return false;
        }

        let cancel_flag = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .map(|m| m.cancel_flag.clone())
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let stt = self.stt.clone();
        let _ = thread::Builder::new()
            .name("inflect-stream-init".to_owned())
            .spawn(move || {
                if cancel_flag.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(mut engine) = stt.lock() {
                    if cancel_flag.load(Ordering::SeqCst) || !engine.is_loaded() {
                        return;
                    }
                    if let Ok(stream) = engine.start_stream(&opts) {
                        let _ = stream_tx.send(stream);
                    }
                }
            });
        true
    }

    pub(super) fn execute_stop_capture(&mut self, session: SessionId, discard: bool) {
        let Some(capture) = self.active_capture.take() else {
            return;
        };
        let _ = capture.stop_tx.send(StopCaptureCmd { discard });
        match capture.handle.join() {
            Ok(mut output) => {
                let audio = std::mem::replace(&mut output.audio, Box::new(NullAudioSource));
                self.audio = Some(audio);
                if !discard && capture.session == session {
                    self.captured_for_transcribe = Some((session, output));
                }
            }
            Err(_) => {
                if !discard {
                    self.apply_session_event(SessionEvent::Failed {
                        session,
                        error: InflectError::Audio("audio capture thread panicked".to_owned()),
                    });
                }
            }
        }
    }

    pub(super) fn execute_transcribe(&mut self, session: SessionId) {
        let Some((cap_session, captured)) = self.captured_for_transcribe.take() else {
            self.apply_session_event(SessionEvent::Failed {
                session,
                error: InflectError::Audio("no captured audio available".to_owned()),
            });
            return;
        };
        if cap_session != session {
            return;
        }
        if captured.stream_lost {
            // The helper most likely died. Its model is loaded again before the transcription.
            self.forget_dead_recognizer();
        }
        // Beside the transcription, so the rewrite after it does not wait for the look.
        self.look_at_field_on_release(session);

        let cancel_flag = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .map(|m| m.cancel_flag.clone())
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let stt_opts = self.build_stt_options();

        if self.model_load_in_flight.is_some() || self.loaded_model.is_none() {
            self.pending_transcribe = Some(PendingTranscribe {
                session,
                captured,
                stt_opts,
                cancel_flag,
            });
            if self.model_load_in_flight.is_none() {
                self.execute_warm_model();
            }
            return;
        }

        self.spawn_transcribe_worker(PendingTranscribe {
            session,
            captured,
            stt_opts,
            cancel_flag,
        });
    }

    pub(super) fn spawn_transcribe_worker(&self, job: PendingTranscribe) {
        let stt = self.stt.clone();
        let tx = self.self_tx.clone();
        // A cancel from here on ends this turn, and with it a pass on the whole recording.
        let turn = self.interrupter.as_ref().map_or(0, |i| i.turn());
        let _ = thread::Builder::new()
            .name("inflect-stt".to_owned())
            .spawn(move || {
                let (result, unheard) =
                    run_transcribe_job(stt, job.captured, &job.stt_opts, &job.cancel_flag, turn);
                let _ = tx.send(EngineMsg::TranscriptDone {
                    session: job.session,
                    result,
                    unheard,
                });
            });
    }

    pub(super) fn handle_model_loaded(
        &mut self,
        model_id: ModelId,
        load_ms: u32,
        result: Result<ModelCapabilities>,
    ) {
        if self.model_load_in_flight.as_ref() == Some(&model_id) {
            self.model_load_in_flight = None;
        }

        match result {
            Ok(caps) => {
                self.log_model_loaded(
                    ModelLoadKind::Speech,
                    Some(model_id.to_string()),
                    Some(load_ms),
                );
                self.loaded_model = Some(model_id.clone());
                self.speech_loads.succeeded();
                self.kept.set_model(Some(model_id.clone()));
                self.loaded_capabilities = Some(caps);
                self.observed_capabilities.insert(model_id, caps);
                if let Some(pending) = self.pending_transcribe.take()
                    && self.session.session_id() == Some(pending.session)
                {
                    self.spawn_transcribe_worker(pending);
                } else if let SessionState::Recording { session, .. } = self.session {
                    self.attach_stream_to_running_capture(session);
                } else if self.session == SessionState::Idle {
                    self.rearm_idle_unload();
                }
                self.emit_status_if_changed();
            }
            Err(error) => {
                self.log_speech_load_error(&model_id, &error);
                let tell = self.speech_loads.failed(&model_id, &error);
                if let Some(session) = self.session.session_id() {
                    self.fail_dictation(session, Fault::Load, error, None);
                } else {
                    if tell {
                        self.emit_observer(ObserverEvent::Error(InflectError::Stt(
                            copy::SPEECH_MODEL_NOT_LOADED.to_owned(),
                        )));
                    }
                    self.ensure_model_for_kept();
                    self.emit_status_if_changed();
                }
            }
        }
    }

    pub(super) fn spawn_transcribe_file(
        &mut self,
        wav_path: PathBuf,
        model: Option<ModelId>,
        mode_id: Option<ModeId>,
        reply: Reply<Result<TranscriptionRun>>,
    ) {
        let target_model = model
            .or_else(|| self.settings.speech_model.clone())
            .or_else(|| {
                self.resolve_speech_model()
                    .ok()
                    .flatten()
                    .map(|installed| installed.spec.id)
            });
        let target_mode = self.resolve_mode(mode_id.as_ref().unwrap_or(&self.settings.mode));
        let stt_opts = self.build_stt_options();
        let loaded_model = self.loaded_model.clone();
        let polish = self.polish_job(target_mode, Some(self.settings.llm_timeout_ms));

        let models = self.models.clone();
        let stt = self.stt.clone();
        let self_tx = self.self_tx.clone();
        if target_model.is_some() && target_model != loaded_model {
            // The file may load another model. Cancelled audio waits to learn which.
            self.kept.set_model(None);
        }

        let _ = thread::Builder::new()
            .name("inflect-transcribe-file".to_owned())
            .spawn(move || {
                let res = (|| -> Result<TranscriptionRun> {
                    let samples = read_wav_16k_mono(&wav_path)?;
                    let vad = VoiceActivityDetector::new();
                    let trimmed = vad.trim_silence(&samples);
                    let audio_for_stt = if trimmed.is_empty() {
                        &samples[..]
                    } else {
                        trimmed
                    };

                    let transcript = {
                        let mut engine = stt
                            .lock()
                            .map_err(|_| InflectError::Stt("stt lock poisoned".to_owned()))?;
                        if let Some(model_id) = target_model.as_ref()
                            && (loaded_model.as_ref() != Some(model_id) || !engine.is_loaded())
                        {
                            let Some(installed) = models.find_installed(model_id)? else {
                                return Err(InflectError::NoModel);
                            };
                            let load_started = Instant::now();
                            engine.load(&installed.path)?;
                            let _ = self_tx.send(EngineMsg::ExternalModelLoaded {
                                model_id: model_id.clone(),
                                load_ms: elapsed_ms(load_started),
                                capabilities: engine.capabilities(),
                            });
                        } else if target_model.is_none() && !engine.is_loaded() {
                            return Err(InflectError::NoModel);
                        }
                        engine.transcribe(audio_for_stt, &stt_opts)?
                    };

                    let polish_start = Instant::now();
                    let (run, hit_ids) = polish.run(&transcript)?;
                    if !hit_ids.is_empty() {
                        let _ = self_tx.send(EngineMsg::RecordVocabHits { ids: hit_ids });
                    }
                    let polish_ms = elapsed_ms(polish_start);

                    Ok(TranscriptionRun {
                        raw_text: transcript.text,
                        final_text: run.final_text,
                        audio_ms: transcript.audio_ms,
                        timings: Timings {
                            key_down_to_first_sample_ms: None,
                            stt_ms: Some(transcript.infer_ms),
                            polish_ms: Some(polish_ms),
                            deliver_ms: None,
                            release_to_insert_ms: None,
                        },
                    })
                })();
                let _ = reply.send(res);
            });
    }

    pub(super) fn build_stt_options(&self) -> SttOptions {
        SttOptions {
            language: None,
            hints: self.vocab_matcher.hints().to_vec(),
            word_timings: false,
            // The user's choice, for a bar that shows live words.
            live_preview: self.settings.live_words
                && self
                    .observer
                    .as_ref()
                    .is_some_and(|observer| observer.shows_live_text()),
        }
    }
}

pub(super) fn formatting_for(smart_formatting: bool, language: Option<&str>) -> Formatting {
    let english = language.is_none_or(|lang| {
        lang.get(..2)
            .is_some_and(|code| code.eq_ignore_ascii_case("en"))
    });
    if smart_formatting && english {
        Formatting::Smart
    } else {
        Formatting::Plain
    }
}

fn advance_vad_gate(
    chunk: &[f32],
    samples: &mut Vec<f32>,
    vad: &mut VoiceActivityDetector,
    in_speech: &mut bool,
    had_speech: &mut bool,
    stream_fed_up_to: &mut usize,
    gated_out: &mut Vec<f32>,
) {
    if chunk.is_empty() {
        return;
    }
    samples.extend_from_slice(chunk);
    let events = vad.process_chunk(chunk);
    for event in events {
        match event {
            VadEvent::SpeechStart { sample_index } => {
                *had_speech = true;
                *in_speech = true;
                *stream_fed_up_to = sample_index.max(*stream_fed_up_to).min(samples.len());
            }
            VadEvent::PauseBoundary { sample_index } => {
                // Feed through the frame that confirmed the pause. Stopping wherever the last
                // drain happened to end would make the fed audio depend on thread timing.
                let end = sample_index
                    .saturating_add(vad.config().pause_settle_samples())
                    .min(samples.len());
                if end > *stream_fed_up_to {
                    gated_out.extend_from_slice(&samples[*stream_fed_up_to..end]);
                    *stream_fed_up_to = end;
                }
                *in_speech = false;
            }
        }
    }
    if *in_speech && *stream_fed_up_to < samples.len() {
        gated_out.extend_from_slice(&samples[*stream_fed_up_to..]);
        *stream_fed_up_to = samples.len();
    }
}

fn run_audio_pump(
    session: SessionId,
    mut audio: Box<dyn AudioSource>,
    device: Option<String>,
    want_ahead: bool,
    stop_rx: mpsc::Receiver<StopCaptureCmd>,
    stream_rx: mpsc::Receiver<Box<dyn SttStream>>,
    engine_tx: mpsc::Sender<EngineMsg>,
) -> CaptureOutput {
    if let Err(error) = audio.start(device.as_deref()) {
        let _ = engine_tx.send(EngineMsg::CaptureFailed { session, error });
        return CaptureOutput {
            audio,
            samples: Vec::new(),
            stream: None,
            had_speech: false,
            stream_lost: false,
        };
    }

    let mut samples = Vec::new();
    let mut drain_buf = Vec::new();
    let mut gated_buf = Vec::new();
    let mut stream_backlog = Vec::new();
    let mut vad = VoiceActivityDetector::new();
    let mut in_speech = false;
    let mut had_speech = false;
    let mut stream_fed_up_to = 0usize;
    let mut stream: Option<Box<dyn SttStream>> = None;
    let mut stream_lost = false;
    let mut sent_first_sample = false;
    let mut sent_exhausted = false;
    let mut last_level_at: Option<Instant> = None;
    let mut live = LiveText::default();
    let discard;

    loop {
        let mut fed = Ok(());
        if stream.is_none()
            && !stream_lost
            && let Ok(mut arrived) = stream_rx.try_recv()
        {
            if !stream_backlog.is_empty() {
                fed = arrived.feed(&stream_backlog);
                stream_backlog.clear();
            }
            stream = Some(arrived);
        }

        drain_buf.clear();
        match audio.drain(&mut drain_buf) {
            Ok(n) if n > 0 => {
                if !sent_first_sample {
                    sent_first_sample = true;
                    let _ = engine_tx.send(EngineMsg::FirstAudioSample {
                        session,
                        at_ms: epoch_ms(),
                    });
                }
                gated_buf.clear();
                advance_vad_gate(
                    &drain_buf,
                    &mut samples,
                    &mut vad,
                    &mut in_speech,
                    &mut had_speech,
                    &mut stream_fed_up_to,
                    &mut gated_buf,
                );
                if !gated_buf.is_empty() {
                    if let Some(s) = stream.as_mut() {
                        if fed.is_ok() {
                            fed = s.feed(&gated_buf);
                        }
                    } else if !stream_lost {
                        stream_backlog.extend_from_slice(&gated_buf);
                    }
                }
                if !sent_exhausted && audio.is_exhausted() {
                    sent_exhausted = true;
                    let _ = engine_tx.send(EngineMsg::AudioSourceExhausted {
                        session,
                        at_ms: epoch_ms(),
                    });
                }
            }
            Ok(_) => {
                if !sent_exhausted && audio.is_exhausted() {
                    sent_exhausted = true;
                    let _ = engine_tx.send(EngineMsg::AudioSourceExhausted {
                        session,
                        at_ms: epoch_ms(),
                    });
                }
            }
            Err(error) => {
                let _ = audio.stop();
                let _ = engine_tx.send(EngineMsg::CaptureFailed { session, error });
                return CaptureOutput {
                    audio,
                    samples,
                    stream: None,
                    had_speech,
                    stream_lost: false,
                };
            }
        }

        if let Err(error) = fed {
            // The recording has every sample, and goes on.
            stream = None;
            stream_lost = true;
            let _ = engine_tx.send(EngineMsg::StreamLost { session, error });
        }

        let now = Instant::now();
        if sent_first_sample
            && last_level_at.is_none_or(|t| now.duration_since(t) >= LEVEL_THROTTLE)
        {
            last_level_at = Some(now);
            let level = audio.level();
            let _ = engine_tx.send(EngineMsg::PumpAudioLevel { session, level });
        }

        if let Some(s) = stream.as_ref() {
            let now_live = s.live();
            if now_live.revision != live.revision {
                if now_live.shown != live.shown
                    && let Some(text) = now_live.shown.clone()
                {
                    let _ = engine_tx.send(EngineMsg::PumpPartialText { session, text });
                }
                if want_ahead && now_live.settled != live.settled {
                    let _ = engine_tx.send(EngineMsg::PumpAheadText {
                        session,
                        text: now_live.settled.clone(),
                    });
                }
                live = now_live;
            }
        }

        match stop_rx.recv_timeout(PUMP_POLL_INTERVAL) {
            Ok(cmd) => {
                discard = cmd.discard;
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                discard = true;
                break;
            }
        }
    }

    let tail = audio.stop().unwrap_or_default();
    if discard {
        return CaptureOutput {
            audio,
            samples: Vec::new(),
            stream: None,
            had_speech: false,
            stream_lost: false,
        };
    }

    if !tail.is_empty() {
        gated_buf.clear();
        advance_vad_gate(
            &tail,
            &mut samples,
            &mut vad,
            &mut in_speech,
            &mut had_speech,
            &mut stream_fed_up_to,
            &mut gated_buf,
        );
        if !gated_buf.is_empty()
            && let Some(s) = stream.as_mut()
            && let Err(error) = s.feed(&gated_buf)
        {
            stream = None;
            stream_lost = true;
            let _ = engine_tx.send(EngineMsg::StreamLost { session, error });
        }
    }

    CaptureOutput {
        audio,
        samples,
        stream,
        had_speech,
        stream_lost,
    }
}

/// Transcribes a finished capture. The second value is the audio, given back when the dictation
/// was cancelled first and when the recognizer failed, so it can still go to History.
fn run_transcribe_job(
    stt: Arc<Mutex<Box<dyn SttEngine>>>,
    captured: CaptureOutput,
    opts: &SttOptions,
    cancel_flag: &AtomicBool,
    turn: u64,
) -> (Result<Transcript>, Option<Vec<f32>>) {
    let CaptureOutput {
        samples,
        stream,
        had_speech,
        ..
    } = captured;
    if cancel_flag.load(Ordering::SeqCst) {
        drop(stream);
        return (Ok(empty_transcript()), Some(samples));
    }

    if let Some(stream) = stream {
        if !had_speech {
            return (Ok(empty_transcript()), None);
        }
        // Holding the recognizer while the stream finishes makes a key press that comes
        // meanwhile open its stream on a helper thread, instead of waiting on the engine thread.
        let _held = stt.lock();
        return giving_back(stream.finish(), samples);
    }

    let heard = {
        let vad = VoiceActivityDetector::new();
        let trimmed = vad.trim_silence(&samples);
        if trimmed.is_empty() {
            return (Ok(empty_transcript()), None);
        }
        let Ok(mut engine) = stt.lock() else {
            let poisoned = InflectError::Stt("stt lock poisoned".to_owned());
            return (Err(poisoned), Some(samples));
        };
        if cancel_flag.load(Ordering::SeqCst) {
            None
        } else if engine.capabilities().streaming {
            match engine.start_stream(opts) {
                Ok(mut stream) => {
                    // The recognizer stays held, as above.
                    let finished = stream.feed(trimmed).and_then(|()| stream.finish());
                    drop(engine);
                    return giving_back(finished, samples);
                }
                Err(InflectError::NotImplemented(_)) => {
                    Some(engine.transcribe_unless_interrupted(trimmed, opts, turn))
                }
                Err(err) => return (Err(err), Some(samples)),
            }
        } else {
            Some(engine.transcribe_unless_interrupted(trimmed, opts, turn))
        }
    };
    match heard {
        None => (Ok(empty_transcript()), Some(samples)),
        Some(Ok(Some(transcript))) => (Ok(transcript), None),
        Some(Ok(None)) => (Ok(empty_transcript()), Some(samples)),
        Some(Err(err)) => (Err(err), Some(samples)),
    }
}

/// `heard`, with the audio when it holds no transcript.
fn giving_back(
    heard: Result<Transcript>,
    samples: Vec<f32>,
) -> (Result<Transcript>, Option<Vec<f32>>) {
    let unheard = heard.is_err().then_some(samples);
    (heard, unheard)
}

pub(super) fn empty_transcript() -> Transcript {
    Transcript {
        text: String::new(),
        segments: Vec::new(),
        language: None,
        audio_ms: 0,
        infer_ms: 0,
    }
}

struct NullAudioSource;

impl AudioSource for NullAudioSource {
    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        Err(InflectError::Audio("audio source closed".to_owned()))
    }

    fn drain(&mut self, _out: &mut Vec<f32>) -> Result<usize> {
        Ok(0)
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        Ok(Vec::new())
    }

    fn level(&self) -> AudioLevel {
        AudioLevel::default()
    }
}
