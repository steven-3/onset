use super::failure::Fault;
use super::nearby::NamesToCome;
use super::{
    ActiveCapture, CaptureOutput, EngineActor, EngineMsg, ObserverEvent, PendingTranscribe, Reply,
    StopCaptureCmd, StyleState, elapsed_ms, epoch_ms,
};
use crate::engine::TranscriptionRun;
use crate::log::{HeardLogPayload, LogEvent, ModelLoadKind, heard};
use inflect_audio::{SpeechGate, read_wav_16k_mono, trim_to_speech};
use inflect_core::voice::is_guess_for_a_noise;
use inflect_core::{
    AudioLevel, AudioSource, InflectError, LiveText, Mode, ModeId, ModeKind, ModelCapabilities,
    ModelId, Result, SessionEvent, SessionId, SessionState, SttEngine, SttOptions, SttStream,
    Timings, Transcript, copy, wanted_language,
};
use inflect_text::names_to_hear;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const PUMP_POLL_INTERVAL: Duration = Duration::from_millis(15);
const LEVEL_THROTTLE: Duration = Duration::from_millis(50);
/// Quiet after which the speaker has stopped talking. Longer than the closed lips inside a word.
const STOPPED_TALKING: usize = 100 * 16;
/// Most time the microphone stays open after the release, for a word still being spoken.
const MAX_RELEASE_TAIL: Duration = Duration::from_millis(300);
/// A microphone that sends nothing for this long has nothing more to wait for.
const MIC_STALLED: Duration = Duration::from_millis(60);
const RELEASE_TAIL_POLL: Duration = Duration::from_millis(5);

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
            self.own_voice.helper_died();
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
        let own_voice = self.own_voice.model();
        let _ = thread::Builder::new()
            .name("inflect-model-load".to_owned())
            .spawn(move || {
                let started = Instant::now();
                let result = match stt.lock() {
                    Ok(mut engine) => {
                        engine.set_own_voice(own_voice.as_deref());
                        engine.load(&path).map(|()| engine.capabilities())
                    }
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
        if self.is_talk() {
            self.connect_for_a_question();
            return;
        }
        self.warm_delivery();
        self.prepare_chatgpt();
        let looking = self
            .active_meta
            .as_ref()
            .is_some_and(|m| matches!(m.style, StyleState::Looking { .. }));
        if !looking {
            self.warm_local_llm_if_active();
        } else if self.front.is_some() {
            // The look only confirms what the shell said about the app in front.
            self.warm_local_llm_for(self.expected_mode());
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
        // Looking for the speech model, which comes first, may have ended the dictation.
        if self.session.session_id() != Some(session) {
            return;
        }
        if let Some(old) = self.active_capture.take() {
            let _ = old.stop_tx.send(StopCaptureCmd::DISCARD);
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
        let names = self.names_to_come(session);
        let handle = thread::Builder::new()
            .name("inflect-audio-pump".to_owned())
            .spawn(move || {
                run_audio_pump(
                    session, audio, device, want_ahead, names, stop_rx, stream_rx, engine_tx,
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
        let own_voice = self.own_voice.model();
        if let Ok(mut stt) = self.stt.try_lock() {
            if !stt.is_loaded() {
                return false;
            }
            stt.set_own_voice(own_voice.as_deref());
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
        let tx = self.self_tx.clone();
        let _ = thread::Builder::new()
            .name("inflect-stream-init".to_owned())
            .spawn(move || {
                if cancel_flag.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(mut engine) = stt.lock() {
                    if !engine.is_loaded() {
                        drop(engine);
                        // While this had the recognizer, the engine took it for one that lives.
                        let _ = tx.send(EngineMsg::KeptNeedsModel);
                        return;
                    }
                    if cancel_flag.load(Ordering::SeqCst) {
                        return;
                    }
                    engine.set_own_voice(own_voice.as_deref());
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
        // A cancel closes the microphone at once. So does a release, unless a word is under way.
        let hear_out = !discard && matches!(self.session, SessionState::Transcribing { .. });
        let _ = capture.stop_tx.send(StopCaptureCmd { discard, hear_out });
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
        // Before the next look at the field, which would hold the names back while it runs.
        let stt_opts = self.stt_options_for(session);
        // Beside the transcription, so the rewrite after it does not wait for the look.
        self.look_at_field_on_release(session);

        let cancel_flag = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .map(|m| m.cancel_flag.clone())
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));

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
        let log = self.log.clone();
        let own_voice = self.settings.own_voice;
        let _ = thread::Builder::new()
            .name("inflect-stt".to_owned())
            .spawn(move || {
                let PendingTranscribe {
                    session,
                    mut captured,
                    stt_opts,
                    cancel_flag,
                } = job;
                let samples = std::mem::take(&mut captured.samples);
                let end = captured.speech.as_ref().map_or(0, |speech| speech.end);
                let (result, keeps_sound) =
                    run_transcribe_job(stt, captured, &samples, &stt_opts, &cancel_flag, turn);
                let measure = |samples: &[f32]| {
                    log.emit(LogEvent::DictationHeard(Box::new(HeardLogPayload {
                        at_ms: epoch_ms(),
                        session: session.0,
                        sound: heard(samples, end),
                        own_voice,
                    })));
                };
                let done = |unheard| {
                    let _ = tx.send(EngineMsg::TranscriptDone {
                        session,
                        result,
                        unheard,
                    });
                };
                if keeps_sound {
                    measure(&samples);
                    done(Some(samples));
                } else {
                    // After the words are on their way, so that nobody waits for it.
                    done(None);
                    measure(&samples);
                }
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
        } else if self.model_load_in_flight.is_some() {
            // Another model was picked meanwhile. It takes this one's place, and the dictation
            // waits for it.
            match result {
                Ok(caps) => {
                    self.observed_capabilities.insert(model_id, caps);
                }
                Err(error) => self.log_speech_load_error(&model_id, &error),
            }
            return;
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
        let stt_opts = SttOptions {
            without_slips: !matches!(target_mode.kind, ModeKind::Raw),
            ..self.build_stt_options()
        };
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
                    let trimmed = trim_to_speech(&samples);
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

    /// [`Self::build_stt_options`] with the names of the window `session` was said into, for a
    /// pass over all of it.
    pub(super) fn stt_options_for(&self, session: SessionId) -> SttOptions {
        let mut opts = self.build_stt_options();
        if let Some(names) = self.names_to_come(session).with_the_window() {
            opts.names = names;
        }
        opts
    }

    pub(super) fn build_stt_options(&self) -> SttOptions {
        SttOptions {
            language: wanted_language(
                self.settings.spoken_language.as_deref(),
                self.computer_language.as_deref(),
            ),
            hints: self.vocab_matcher.hints().to_vec(),
            names: names_to_hear(self.vocab_matcher.hints(), None),
            word_timings: false,
            // Every other mode drops them later anyway, and so do the styles an app rule picks.
            without_slips: !matches!(self.dictation_mode(None).kind, ModeKind::Raw),
            // The user's choice, for a bar that shows live words.
            live_preview: self.settings.live_words
                && self
                    .observer
                    .as_ref()
                    .is_some_and(|observer| observer.shows_live_text()),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_audio_pump(
    session: SessionId,
    mut audio: Box<dyn AudioSource>,
    device: Option<String>,
    want_ahead: bool,
    names: NamesToCome,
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
            speech: None,
            sound: None,
            stream_lost: false,
        };
    }

    let mut samples = Vec::new();
    let mut drain_buf = Vec::new();
    let mut gated_buf = Vec::new();
    let mut stream_backlog = Vec::new();
    let mut gate = SpeechGate::new();
    let mut stream: Option<Box<dyn SttStream>> = None;
    let mut stream_lost = false;
    let mut told_names = false;
    let mut sent_first_sample = false;
    let mut sent_exhausted = false;
    let mut last_level_at: Option<Instant> = None;
    let mut live = LiveText::default();
    let stop;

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
        if !told_names
            && fed.is_ok()
            && let Some(s) = stream.as_mut()
            && let Some(names) = names.with_the_window()
        {
            told_names = true;
            if !names.is_empty() {
                fed = s.listen_for(&names);
            }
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
                samples.extend_from_slice(&drain_buf);
                gate.pass(&samples, &mut gated_buf);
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
                    speech: gate.speech(),
                    sound: gate.sound_without_a_voice(),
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
            let mut level = audio.level();
            if is_talking(&gate) {
                level = level.shown_while_talking();
            }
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
                stop = cmd;
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                stop = StopCaptureCmd::DISCARD;
                break;
            }
        }
    }

    let mut hear = |sound: &[f32]| {
        samples.extend_from_slice(sound);
        gated_buf.clear();
        gate.pass(&samples, &mut gated_buf);
        if !gated_buf.is_empty()
            && let Some(s) = stream.as_mut()
            && let Err(error) = s.feed(&gated_buf)
        {
            stream = None;
            stream_lost = true;
            let _ = engine_tx.send(EngineMsg::StreamLost { session, error });
        }
        is_talking(&gate)
    };
    if stop.hear_out {
        hear_word_out(audio.as_mut(), &mut hear);
    }
    let rest = audio.stop().unwrap_or_default();
    if stop.discard {
        return CaptureOutput {
            audio,
            samples: Vec::new(),
            stream: None,
            speech: None,
            sound: None,
            stream_lost: false,
        };
    }
    hear(&rest);

    CaptureOutput {
        audio,
        samples,
        stream,
        speech: gate.speech(),
        sound: gate.sound_without_a_voice(),
        stream_lost,
    }
}

fn is_talking(gate: &SpeechGate) -> bool {
    gate.since_talk()
        .is_some_and(|quiet| quiet < STOPPED_TALKING)
}

/// People let go while the last word is still in their mouth. Keeps recording until they have
/// stopped talking, at most `MAX_RELEASE_TAIL`, and not at all when they already had. `hear`
/// takes new sound and says whether they are talking.
fn hear_word_out(audio: &mut dyn AudioSource, hear: &mut dyn FnMut(&[f32]) -> bool) {
    let released = Instant::now();
    let mut last_sound = released;
    let mut sound = Vec::new();
    loop {
        sound.clear();
        // What a failure leaves is what was recorded up to it.
        if matches!(audio.drain(&mut sound), Ok(n) if n > 0) {
            last_sound = Instant::now();
        }
        if !hear(&sound)
            || audio.is_exhausted()
            || last_sound.elapsed() >= MIC_STALLED
            || released.elapsed() >= MAX_RELEASE_TAIL
        {
            return;
        }
        thread::sleep(RELEASE_TAIL_POLL);
    }
}

/// Transcribes a finished capture, whose sound is `samples`. The second value says that the sound is
/// still wanted: the dictation was cancelled first or the recognizer failed, so it can go to History.
fn run_transcribe_job(
    stt: Arc<Mutex<Box<dyn SttEngine>>>,
    mut captured: CaptureOutput,
    samples: &[f32],
    opts: &SttOptions,
    cancel_flag: &AtomicBool,
    turn: u64,
) -> (Result<Transcript>, bool) {
    let sound = captured
        .sound
        .take()
        .filter(|_| captured.speech.is_none() && !cancel_flag.load(Ordering::SeqCst));
    let Some(sound) = sound else {
        return transcribe_speech(stt, captured, samples, opts, cancel_flag, turn);
    };
    // No voice, but a sound as loud as a word, and nothing of it went to the stream yet.
    if let Some(stream) = captured.stream.as_mut()
        && stream.feed(&samples[sound.clone()]).is_err()
    {
        captured.stream = None;
    }
    captured.speech = Some(sound);
    let (heard, _) = transcribe_speech(stt, captured, samples, opts, cancel_flag, turn);
    // It was a noise far more often than a word, so a failure is not worth a message.
    let heard = heard
        .ok()
        .filter(|heard| !is_guess_for_a_noise(&heard.text))
        .unwrap_or_else(empty_transcript);
    (Ok(heard), false)
}

fn transcribe_speech(
    stt: Arc<Mutex<Box<dyn SttEngine>>>,
    captured: CaptureOutput,
    samples: &[f32],
    opts: &SttOptions,
    cancel_flag: &AtomicBool,
    turn: u64,
) -> (Result<Transcript>, bool) {
    let CaptureOutput { stream, speech, .. } = captured;
    if cancel_flag.load(Ordering::SeqCst) {
        drop(stream);
        return (Ok(empty_transcript()), true);
    }

    let Some(speech) = speech else {
        return (Ok(empty_transcript()), false);
    };
    if let Some(stream) = stream {
        // Holding the recognizer while the stream finishes makes a key press that comes
        // meanwhile open its stream on a helper thread, instead of waiting on the engine thread.
        let _held = stt.lock();
        let heard = stream.finish();
        let failed = heard.is_err();
        return (heard, failed);
    }

    let heard = {
        let trimmed = &samples[speech];
        let Ok(mut engine) = stt.lock() else {
            let poisoned = InflectError::Stt("stt lock poisoned".to_owned());
            return (Err(poisoned), true);
        };
        if cancel_flag.load(Ordering::SeqCst) {
            None
        } else if engine.capabilities().streaming {
            match engine.start_stream(opts) {
                Ok(mut stream) => {
                    // The recognizer stays held, as above.
                    let finished = stream.feed(trimmed).and_then(|()| stream.finish());
                    drop(engine);
                    let failed = finished.is_err();
                    return (finished, failed);
                }
                Err(InflectError::NotImplemented(_)) => {
                    Some(engine.transcribe_unless_interrupted(trimmed, opts, turn))
                }
                Err(err) => return (Err(err), true),
            }
        } else {
            Some(engine.transcribe_unless_interrupted(trimmed, opts, turn))
        }
    };
    match heard {
        None => (Ok(empty_transcript()), true),
        Some(Ok(Some(transcript))) => (Ok(transcript), false),
        Some(Ok(None)) => (Ok(empty_transcript()), true),
        Some(Err(err)) => (Err(err), true),
    }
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
