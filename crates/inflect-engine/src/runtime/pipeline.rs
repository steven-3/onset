use super::failure::Fault;
use super::{
    ActiveCapture, AheadPolish, AheadPolishState, CaptureOutput, EngineActor, EngineMsg,
    ObserverEvent, PendingPolish, PendingTranscribe, PolishPass, Reply, StopCaptureCmd, StyleState,
    elapsed_ms, epoch_ms, style::SetAside,
};
use crate::engine::{PolishRun, TranscriptionRun};
use crate::log::{FallbackLogPayload, LogEvent, ModelLoadKind};
use inflect_audio::{VadEvent, VoiceActivityDetector, read_wav_16k_mono};
use inflect_core::{
    AudioLevel, AudioSource, InflectError, LiveText, LlmCancel, LlmProvider, LlmRequest,
    LlmResponse, Mode, ModeId, ModeKind, ModelCapabilities, ModelId, PolishBackend, ProviderConfig,
    ProviderId, ProviderKind, Result, Rewrite, RewriteOutcome, SessionEvent, SessionId,
    SessionState, SttEngine, SttOptions, SttStream, Timings, Transcript, VocabEntry, VocabId, copy,
};
use inflect_text::{
    Formatting, ModelRewrite, VocabMatchResult, VocabMatcher, accept_clean_false_start_output,
    build_clean_false_start_prompt, build_mode_prompt, has_false_start_candidate,
    polish_with_matcher_with_hits, prepare_for_model, rewrite_from_model,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const PUMP_POLL_INTERVAL: Duration = Duration::from_millis(15);
const LEVEL_THROTTLE: Duration = Duration::from_millis(50);
const MAX_LLM_TOKENS: u32 = 1_024;
const LOCAL_LLM_WARM_TIMEOUT: Duration = Duration::from_secs(10);
/// Dedicated cap for Clean's on-demand local-model pass. Picked from measured warm primed p99
/// (126 ms across 105 short-to-25-word candidates; max 129 ms) with headroom so warm passes finish
/// reliably while busy or contended runs paste the rules text promptly instead of stalling.
pub(super) const CLEAN_FALSE_START_TIMEOUT_MS: u32 = 200;
/// Extra wire-level grace past `CLEAN_FALSE_START_TIMEOUT_MS` so cooperative `Cancel` drains
/// `WorkerEvent::Cancelled` cleanly without killing and reloading the local worker.
const CLEAN_CANCEL_GRACE: Duration = Duration::from_millis(1_000);
/// Why a rewrite was skipped. The rules' text is used instead.
const SECRET_FIELD: &str = "the words go to a field that takes secret text";
/// How the log and History name a rewrite that stopped for one.
const PASSWORD_FIELD: &str = "password_field";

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

    pub(super) fn warm_local_llm_if_active(&mut self) {
        let mode = self.dictation_mode(None);
        let PolishBackend::Llm(provider_id) = &mode.polish else {
            return;
        };
        let Some(provider_cfg) = self.resolve_provider_config(provider_id) else {
            return;
        };
        if !matches!(provider_cfg.kind, ProviderKind::LocalLlama { .. }) {
            return;
        }
        let Ok(provider) = self.get_or_build_llm(&provider_cfg) else {
            return;
        };
        let formatting = self.prompt_formatting();
        if let Ok(handle) = thread::Builder::new()
            .name("inflect-llm-warm".to_owned())
            .spawn(move || {
                let deadline = Instant::now() + LOCAL_LLM_WARM_TIMEOUT;
                if provider.warm(deadline).is_err() {
                    return;
                }
                // Every request for this mode opens with the same instructions, and the helper
                // keeps what it has read. Have it read them while the user is still speaking,
                // so the polish after release starts at the transcript. The prompt is built on
                // this thread to keep the key-down path free of it.
                if let Ok(prompt) =
                    build_mode_prompt(&mode, &empty_transcript(), None, &[], formatting)
                {
                    let _ = provider.prime(&LlmRequest {
                        system_prompt: prompt.system,
                        user_prompt: prompt.user,
                        max_tokens: 1,
                        temperature: 0.0,
                        deadline,
                    });
                }
            })
        {
            self.track_llm_thread(handle);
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

    /// The provider that rewrites `session` after release. A style a rule chose runs only on the
    /// built-in local kind, whatever the provider's id, so a rule never sends words off this
    /// computer; without one it is written by rules. A mode the user selected keeps the provider
    /// it names.
    fn rewrite_provider(
        &self,
        session: SessionId,
        provider_id: &ProviderId,
    ) -> Option<ProviderConfig> {
        let config = self.resolve_provider_config(provider_id)?;
        let chosen_by_rule = self
            .active_meta
            .as_ref()
            .is_some_and(|m| m.session == session && m.style.applied().is_some());
        (!chosen_by_rule || matches!(config.kind, ProviderKind::LocalLlama { .. }))
            .then_some(config)
    }

    /// Whether text decoded ahead may be rewritten ahead: the mode uses the local model, or the
    /// app is still being read and a rule may pick a style that does.
    fn may_rewrite_ahead(&self) -> bool {
        if self
            .active_meta
            .as_ref()
            .is_some_and(|m| matches!(m.style, StyleState::Looking { .. }))
        {
            return true;
        }
        let mode = self.dictation_mode(None);
        let PolishBackend::Llm(provider_id) = &mode.polish else {
            return false;
        };
        self.resolve_provider_config(provider_id)
            .is_some_and(|cfg| matches!(cfg.kind, ProviderKind::LocalLlama { .. }))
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

    /// Ends the polish step with the text the rules produced.
    fn finish_polish_with_rules(
        &mut self,
        session: SessionId,
        rules: VocabMatchResult,
        started_at: Instant,
    ) {
        self.record_vocab_hits_later(rules.matched_ids);
        self.apply_session_event(SessionEvent::Polished {
            session,
            text: rules.text,
            polish_ms: elapsed_ms(started_at),
        });
    }

    pub(super) fn handle_pump_ahead_text(&mut self, session: SessionId, text: Option<String>) {
        let recording =
            matches!(self.session, SessionState::Recording { session: s, .. } if s == session);
        if !recording {
            return;
        }
        let Some(raw_text) = text else {
            self.cancel_ahead_polish();
            return;
        };
        if raw_text.trim().is_empty() {
            return;
        }
        // The style decides the rewrite. Keep the text until the app has been read.
        if let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session)
            && let StyleState::Looking { ahead } = &mut meta.style
        {
            *ahead = Some(raw_text);
            return;
        }

        let mode = self.dictation_mode(Some(session));

        if self
            .ahead_polish
            .as_ref()
            .is_some_and(|a| a.session == session && a.mode_id == mode.id && a.raw_text == raw_text)
        {
            return;
        }

        let PolishBackend::Llm(provider_id) = &mode.polish else {
            return;
        };
        let Some(provider_cfg) = self.resolve_provider_config(provider_id) else {
            return;
        };
        // Never speculatively call remote LLM APIs while recording.
        if !matches!(provider_cfg.kind, ProviderKind::LocalLlama { .. }) {
            return;
        }
        let Ok(provider) = self.get_or_build_llm(&provider_cfg) else {
            return;
        };

        let pre_vocab = prepare_for_model(
            &raw_text,
            &mode,
            &self.vocab_matcher,
            self.text_formatting(None),
        );
        let vocab_transcript = Transcript {
            text: pre_vocab.text,
            segments: Vec::new(),
            language: None,
            audio_ms: 0,
            infer_ms: 0,
        };
        let Ok(prompt) = build_mode_prompt(
            &mode,
            &vocab_transcript,
            None,
            &self.vocab_entries,
            self.prompt_formatting(),
        ) else {
            return;
        };

        self.cancel_ahead_polish();

        let timeout = Duration::from_millis(u64::from(self.settings.llm_timeout_ms.max(1)));
        let req = LlmRequest {
            system_prompt: prompt.system,
            user_prompt: prompt.user,
            max_tokens: MAX_LLM_TOKENS,
            temperature: temperature_for(&mode),
            deadline: Instant::now() + timeout,
        };

        let ahead_cancel = LlmCancel::new();
        let session_cancel = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .map(|m| m.cancel_flag.clone())
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));

        let ahead_id = self.next_ahead_id;
        self.next_ahead_id = self.next_ahead_id.wrapping_add(1);
        let secure_field = if self.words_go_into_the_field() {
            let Some(field) = self.secure_field(session) else {
                return;
            };
            Some(field)
        } else {
            None
        };
        let front_app = self.front_app.clone();

        self.ahead_polish = Some(AheadPolish {
            session,
            mode_id: mode.id.clone(),
            raw_text,
            state: AheadPolishState::InFlight {
                id: ahead_id,
                cancel: ahead_cancel.clone(),
                provider: provider.clone(),
            },
        });

        let tx = self.self_tx.clone();
        if let Ok(handle) = thread::Builder::new()
            .name("inflect-llm-ahead".to_owned())
            .spawn(move || {
                if ahead_cancel.is_cancelled() || session_cancel.load(Ordering::SeqCst) {
                    return;
                }
                let secret = secure_field
                    .as_ref()
                    .is_some_and(|field| field.look(front_app.as_ref()));
                let result = if secret {
                    Err(InflectError::Llm(SECRET_FIELD.to_owned()))
                } else {
                    provider.complete_cancellable(&req, &ahead_cancel, &mut |_| {})
                };
                let _ = tx.send(EngineMsg::AheadPolishDone {
                    session,
                    ahead_id,
                    result,
                });
            })
        {
            self.track_llm_thread(handle);
        }
    }

    pub(super) fn handle_ahead_polish_done(
        &mut self,
        session: SessionId,
        ahead_id: u64,
        result: Result<LlmResponse>,
    ) {
        if self
            .pending_polish
            .as_ref()
            .is_some_and(|p| p.session == session && p.promoted_ahead_id == Some(ahead_id))
        {
            self.handle_llm_polish_done(session, result);
            return;
        }
        if let Some(ahead) = self.ahead_polish.as_mut()
            && ahead.session == session
            && let AheadPolishState::InFlight { id, cancel, .. } = &ahead.state
            && *id == ahead_id
            && !cancel.is_cancelled()
        {
            ahead.state = AheadPolishState::Ready { result };
        }
    }

    pub(super) fn execute_polish(&mut self, session: SessionId, transcript: Transcript) {
        let started_at = Instant::now();
        // The look at key down has not answered: the selected mode applies.
        if self
            .active_meta
            .as_ref()
            .is_some_and(|m| m.session == session && matches!(m.style, StyleState::Looking { .. }))
        {
            self.choose_style(session, None);
        }
        // A password field seen since key down switches the rule off, as one seen at key down.
        if self.found_a_password_field(session) {
            self.set_style_aside(session, SetAside::PasswordField);
        }
        let mode = self.dictation_mode(Some(session));
        let matcher = self.vocab_matcher.clone();
        let formatting = self.text_formatting(transcript.language.as_deref());

        let rules =
            match polish_with_matcher_with_hits(&transcript.text, &mode, &matcher, formatting) {
                Ok(res) => res,
                Err(error) => {
                    self.cancel_ahead_polish();
                    self.apply_session_event(SessionEvent::Failed { session, error });
                    return;
                }
            };
        // Beside a rule's style, the selected mode's text, which costs rules only: the paste
        // sends it instead when the rule no longer holds.
        if let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session)
            && meta.style.applied().is_some()
        {
            meta.selected_text = polish_with_matcher_with_hits(
                &transcript.text,
                &meta.selected,
                &matcher,
                formatting,
            )
            .ok()
            .map(|selected| selected.text);
        }

        let PolishBackend::Llm(provider_id) = &mode.polish else {
            self.cancel_ahead_polish();
            if matches!(mode.kind, ModeKind::Clean)
                && has_false_start_candidate(&rules.text)
                && let Some(provider) = self.local_llama_provider()
            {
                let prompt = build_clean_false_start_prompt(&rules.text);
                if !provider.is_primed_now(&prompt.system) {
                    self.warm_clean_local_llm_in_background(provider);
                    self.finish_polish_with_rules(session, rules, started_at);
                    return;
                }
                self.rearm_idle_unload();
                let cap_ms = self
                    .settings
                    .llm_timeout_ms
                    .clamp(1, CLEAN_FALSE_START_TIMEOUT_MS);
                let timeout = Duration::from_millis(u64::from(cap_ms));
                let deadline = Instant::now() + timeout;
                let llm_cancel = LlmCancel::new();
                let req = LlmRequest {
                    system_prompt: prompt.system,
                    user_prompt: prompt.user,
                    max_tokens: MAX_LLM_TOKENS,
                    temperature: 0.0,
                    deadline: deadline + CLEAN_CANCEL_GRACE,
                };
                self.pending_polish = Some(PendingPolish {
                    session,
                    deadline,
                    started_at,
                    pre_vocab_text: rules.text.clone(),
                    pre_vocab_hits: rules.matched_ids.clone(),
                    rules_text: rules.text,
                    rules_hits: rules.matched_ids,
                    mode,
                    pass: PolishPass::CleanFalseStart,
                    cancel: Some((llm_cancel.clone(), Arc::clone(&provider))),
                    promoted_ahead_id: None,
                });
                self.spawn_llm_polish_request(session, provider, req, deadline, Some(llm_cancel));
                return;
            }
            self.finish_polish_with_rules(session, rules, started_at);
            return;
        };

        let Some(provider_cfg) = self.rewrite_provider(session, provider_id) else {
            self.cancel_ahead_polish();
            self.rewrite_ended(session, &mode, RewriteOutcome::NoModel);
            self.finish_polish_with_rules(session, rules, started_at);
            return;
        };

        let provider = match self.get_or_build_llm(&provider_cfg) {
            Ok(provider) => provider,
            Err(_) => {
                self.cancel_ahead_polish();
                self.rewrite_ended(session, &mode, RewriteOutcome::ModelError);
                self.finish_polish_with_rules(session, rules, started_at);
                return;
            }
        };

        let pre_vocab = prepare_for_model(&transcript.text, &mode, &matcher, formatting);
        let timeout = Duration::from_millis(u64::from(self.settings.llm_timeout_ms.max(1)));
        let deadline = Instant::now() + timeout;

        if let Some(ahead) = self.ahead_polish.take() {
            let matches = ahead.session == session
                && ahead.mode_id == mode.id
                && ahead.raw_text == transcript.text
                // The rewrite ahead started before the recognizer named the language.
                && formatting == self.text_formatting(None);
            match ahead.state {
                AheadPolishState::Ready { result: Ok(resp) } if matches => {
                    self.pending_polish = Some(PendingPolish {
                        session,
                        deadline,
                        started_at,
                        pre_vocab_text: pre_vocab.text,
                        pre_vocab_hits: pre_vocab.matched_ids,
                        rules_text: rules.text,
                        rules_hits: rules.matched_ids,
                        mode,
                        pass: PolishPass::ModeRewrite,
                        cancel: None,
                        promoted_ahead_id: None,
                    });
                    self.handle_llm_polish_done(session, Ok(resp));
                    return;
                }
                AheadPolishState::InFlight { id, cancel, .. }
                    if matches && !cancel.is_cancelled() =>
                {
                    self.pending_polish = Some(PendingPolish {
                        session,
                        deadline,
                        started_at,
                        pre_vocab_text: pre_vocab.text,
                        pre_vocab_hits: pre_vocab.matched_ids,
                        rules_text: rules.text,
                        rules_hits: rules.matched_ids,
                        mode,
                        pass: PolishPass::ModeRewrite,
                        cancel: None,
                        promoted_ahead_id: Some(id),
                    });
                    return;
                }
                AheadPolishState::InFlight {
                    cancel,
                    provider: ahead_provider,
                    ..
                } => {
                    cancel.cancel();
                    ahead_provider.cancel_in_flight();
                }
                AheadPolishState::Ready { .. } => {}
            }
        }

        let vocab_transcript = Transcript {
            text: pre_vocab.text.clone(),
            ..transcript
        };
        let prompt = match build_mode_prompt(
            &mode,
            &vocab_transcript,
            None,
            &self.vocab_entries,
            self.prompt_formatting(),
        ) {
            Ok(prompt) => prompt,
            Err(_) => {
                self.rewrite_ended(session, &mode, RewriteOutcome::ModelError);
                self.finish_polish_with_rules(session, rules, started_at);
                return;
            }
        };

        let req = LlmRequest {
            system_prompt: prompt.system,
            user_prompt: prompt.user,
            max_tokens: MAX_LLM_TOKENS,
            temperature: temperature_for(&mode),
            deadline,
        };

        self.pending_polish = Some(PendingPolish {
            session,
            deadline,
            started_at,
            pre_vocab_text: pre_vocab.text,
            pre_vocab_hits: pre_vocab.matched_ids,
            rules_text: rules.text,
            rules_hits: rules.matched_ids,
            mode,
            pass: PolishPass::ModeRewrite,
            cancel: None,
            promoted_ahead_id: None,
        });

        self.spawn_llm_polish_request(session, provider, req, deadline, None);
    }

    /// Returns an already-cached local llama provider without evicting another mode's provider,
    /// or builds the default local llama provider when no local worker is cached yet.
    fn local_llama_provider(&mut self) -> Option<Arc<dyn LlmProvider>> {
        if let Some((_, provider)) = &self.cached_local_llm {
            return Some(Arc::clone(provider));
        }
        let cfg = self.resolve_provider_config(&ProviderId::local())?;
        if !matches!(cfg.kind, ProviderKind::LocalLlama { .. }) {
            return None;
        }
        self.get_or_build_llm(&cfg).ok()
    }

    /// Loads and/or primes the local model in the background after Clean encounters an unresolved
    /// candidate on an unloaded or differently-primed worker, so subsequent Clean dictations can
    /// run within the short warm cap without stalling or killing the helper. Respects
    /// `unload_after_idle_secs == Some(0)` and skips when the worker is currently busy.
    fn warm_clean_local_llm_in_background(&mut self, provider: Arc<dyn LlmProvider>) {
        if self.settings.warm.unload_after_idle_secs == Some(0) {
            return;
        }
        // Skip if a worker is already loaded and busy serving another request.
        if provider.worker_pid().is_some() && !provider.is_ready_now() {
            return;
        }
        if self
            .clean_llm_warm_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        self.rearm_idle_unload();
        let in_flight = Arc::clone(&self.clean_llm_warm_in_flight);
        if let Ok(handle) = thread::Builder::new()
            .name("inflect-clean-warm".to_owned())
            .spawn(move || {
                struct ResetFlag(Arc<AtomicBool>);
                impl Drop for ResetFlag {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::SeqCst);
                    }
                }
                let _reset = ResetFlag(in_flight);
                let deadline = Instant::now() + LOCAL_LLM_WARM_TIMEOUT;
                if provider.warm(deadline).is_err() {
                    return;
                }
                let prompt = build_clean_false_start_prompt("");
                let _ = provider.prime(&LlmRequest {
                    system_prompt: prompt.system,
                    user_prompt: String::new(),
                    max_tokens: 1,
                    temperature: 0.0,
                    deadline,
                });
            })
        {
            self.track_llm_thread(handle);
        } else {
            self.clean_llm_warm_in_flight.store(false, Ordering::SeqCst);
        }
    }

    fn spawn_llm_polish_request(
        &mut self,
        session: SessionId,
        provider: Arc<dyn LlmProvider>,
        req: LlmRequest,
        field_deadline: Instant,
        llm_cancel: Option<LlmCancel>,
    ) {
        let cancel_flag = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .map(|m| m.cancel_flag.clone())
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let tx = self.self_tx.clone();
        self.look_at_field_on_release(session);
        let into_the_field = self.words_go_into_the_field();
        let secure_field = self.field_of(session);
        if let Ok(handle) = thread::Builder::new()
            .name("inflect-llm".to_owned())
            .spawn(move || {
                if cancel_flag.load(Ordering::SeqCst)
                    || llm_cancel.as_ref().is_some_and(LlmCancel::is_cancelled)
                {
                    return;
                }
                let secret = into_the_field
                    && secure_field
                        .as_ref()
                        .is_none_or(|field| field.secret_at_release(field_deadline));
                let result = if secret {
                    Err(InflectError::Llm(SECRET_FIELD.to_owned()))
                } else if let Some(cancel) = llm_cancel.as_ref() {
                    provider.complete_cancellable(&req, cancel, &mut |_| {})
                } else {
                    provider.complete(&req, &mut |_| {})
                };
                if !cancel_flag.load(Ordering::SeqCst)
                    && !llm_cancel.as_ref().is_some_and(LlmCancel::is_cancelled)
                {
                    let _ = tx.send(EngineMsg::LlmPolishDone { session, result });
                }
            })
        {
            self.track_llm_thread(handle);
        }
    }

    pub(super) fn handle_llm_polish_done(
        &mut self,
        session: SessionId,
        result: Result<LlmResponse>,
    ) {
        let Some(pending) = self.pending_polish.as_ref() else {
            return;
        };
        if pending.session != session {
            return;
        }
        let pending = self.pending_polish.take().expect("pending polish");
        if matches!(pending.pass, PolishPass::CleanFalseStart) {
            let chosen_text = match result {
                Ok(resp) => accept_clean_false_start_output(&pending.rules_text, &resp.text)
                    .unwrap_or(pending.rules_text),
                Err(_) => pending.rules_text,
            };
            self.record_vocab_hits_later(pending.rules_hits);
            self.apply_session_event(SessionEvent::Polished {
                session,
                text: chosen_text,
                polish_ms: elapsed_ms(pending.started_at),
            });
            return;
        }
        let mut partly = None;
        let decision = match result {
            Ok(resp) => match rewrite_from_model(
                &pending.pre_vocab_text,
                &resp.text,
                &pending.rules_text,
                &pending.mode.kind,
                self.prompt_formatting(),
            ) {
                ModelRewrite::Whole(accepted) => Ok(accepted),
                ModelRewrite::Part { text, reason } => {
                    partly = Some(reason.as_str_for_part());
                    Ok(text)
                }
                ModelRewrite::Refused(reason) => {
                    Err(RewriteOutcome::Refused(reason.as_str().to_owned()))
                }
            },
            Err(InflectError::Llm(message)) if message == SECRET_FIELD => {
                Err(RewriteOutcome::Refused(PASSWORD_FIELD.to_owned()))
            }
            Err(error) if missed_its_time(&error, pending.deadline) => Err(RewriteOutcome::TooSlow),
            Err(_) => Err(RewriteOutcome::ModelError),
        };
        let outcome = match &decision {
            Ok(_) if partly.is_some() => RewriteOutcome::PartlyUsed,
            Ok(_) => RewriteOutcome::Used,
            Err(outcome) => outcome.clone(),
        };
        let password_field = outcome.fell_back() == Some(PASSWORD_FIELD);
        self.rewrite_ended(session, &pending.mode, outcome);
        // A password field found while a rule's style was being written: the selected mode's
        // text goes out instead, as it would with styles off.
        let selected = if password_field {
            self.set_style_aside(session, SetAside::PasswordField)
        } else {
            None
        };
        if let Some(reason) = partly {
            self.log_fell_back(session, &pending.mode, reason);
        }
        let (chosen_text, hit_ids) = match decision {
            Ok(accepted) => {
                let post_vocab = self.vocab_matcher.apply_with_hits(&accepted);
                let merged = merge_vocab_hits(&pending.pre_vocab_hits, &post_vocab.matched_ids);
                (post_vocab.text, merged)
            }
            Err(_) => match selected {
                Some(text) => (text, Vec::new()),
                None => (pending.rules_text, pending.rules_hits),
            },
        };

        self.record_vocab_hits_later(hit_ids);
        self.apply_session_event(SessionEvent::Polished {
            session,
            text: chosen_text,
            polish_ms: elapsed_ms(pending.started_at),
        });
    }

    /// Keeps how the rewrite of `session` in `mode` went for History, and logs why its text was
    /// not used. Reads nothing from the disk: the text has yet to go out.
    pub(super) fn rewrite_ended(
        &mut self,
        session: SessionId,
        mode: &Mode,
        outcome: RewriteOutcome,
    ) {
        if let Some(reason) = outcome.fell_back() {
            self.log_fell_back(session, mode, reason);
        }
        let service = outcome != RewriteOutcome::NoModel
            && matches!(&mode.polish, PolishBackend::Llm(id) if self.settings.providers.iter()
                .any(|p| &p.id == id && !matches!(p.kind, ProviderKind::LocalLlama { .. })));
        if let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) {
            meta.rewrite = Some(Rewrite { outcome, service });
        }
    }

    fn log_fell_back(&mut self, session: SessionId, mode: &Mode, reason: &str) {
        self.log
            .emit(LogEvent::RewriteFellBack(Box::new(FallbackLogPayload {
                at_ms: epoch_ms(),
                session: session.0,
                mode: mode.id.to_string(),
                reason: reason.to_owned(),
            })));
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
        let vocab = self.vocab_entries.clone();
        let matcher = self.vocab_matcher.clone();
        let stt_opts = self.build_stt_options();
        let llm_timeout_ms = self.settings.llm_timeout_ms;
        let smart_formatting = self.settings.smart_formatting;
        let loaded_model = self.loaded_model.clone();
        let llm_provider = match &target_mode.polish {
            PolishBackend::Rules => None,
            PolishBackend::Llm(provider_id) => self
                .resolve_provider_config(provider_id)
                .and_then(|cfg| self.get_or_build_llm(&cfg).ok()),
        };
        if llm_provider.is_some() {
            self.rearm_idle_unload();
        }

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
                    let (run, hit_ids) = run_polish_pipeline(
                        &transcript,
                        &target_mode,
                        &vocab,
                        &matcher,
                        llm_provider,
                        llm_timeout_ms,
                        smart_formatting,
                    )?;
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

    pub(super) fn spawn_polish_text(
        &mut self,
        text: String,
        mode_id: Option<ModeId>,
        timeout_ms: Option<u32>,
        reply: Reply<Result<PolishRun>>,
    ) {
        let target_id = mode_id.unwrap_or_else(|| self.settings.mode.clone());
        let Some(target_mode) = self.settings.find_mode(&target_id) else {
            let _ = reply.send(Err(InflectError::Io(format!("unknown mode: {target_id}"))));
            return;
        };

        let vocab = self.vocab_entries.clone();
        let matcher = self.vocab_matcher.clone();
        let llm_timeout_ms = timeout_ms.unwrap_or(self.settings.llm_timeout_ms);
        let smart_formatting = self.settings.smart_formatting;
        if matches!(target_mode.kind, ModeKind::Clean)
            && matches!(target_mode.polish, PolishBackend::Rules)
        {
            let total_start = Instant::now();
            let formatting = formatting_for(smart_formatting, None);
            let rules =
                match polish_with_matcher_with_hits(&text, &target_mode, &matcher, formatting) {
                    Ok(res) => res,
                    Err(err) => {
                        let _ = reply.send(Err(err));
                        return;
                    }
                };
            let rules_ms = elapsed_ms(total_start);
            let provider = if has_false_start_candidate(&rules.text) {
                self.local_llama_provider()
            } else {
                None
            };
            let Some(provider) = provider else {
                if !rules.matched_ids.is_empty() {
                    let _ = self.self_tx.send(EngineMsg::RecordVocabHits {
                        ids: rules.matched_ids,
                    });
                }
                let _ = reply.send(Ok(PolishRun {
                    raw_text: text,
                    final_text: rules.text,
                    mode_id: target_mode.id,
                    used_llm: false,
                    fallback_reason: None,
                    model_text: None,
                    rules_ms,
                    llm_ms: None,
                    total_ms: elapsed_ms(total_start),
                }));
                return;
            };
            let prompt = build_clean_false_start_prompt(&rules.text);
            if !provider.is_primed_now(&prompt.system) {
                self.warm_clean_local_llm_in_background(provider);
                if !rules.matched_ids.is_empty() {
                    let _ = self.self_tx.send(EngineMsg::RecordVocabHits {
                        ids: rules.matched_ids,
                    });
                }
                let _ = reply.send(Ok(PolishRun {
                    raw_text: text,
                    final_text: rules.text,
                    mode_id: target_mode.id,
                    used_llm: false,
                    fallback_reason: Some("local model not ready".to_owned()),
                    model_text: None,
                    rules_ms,
                    llm_ms: None,
                    total_ms: elapsed_ms(total_start),
                }));
                return;
            }
            self.rearm_idle_unload();
            let cap_ms = llm_timeout_ms.clamp(1, CLEAN_FALSE_START_TIMEOUT_MS);
            let self_tx = self.self_tx.clone();
            if let Ok(handle) = thread::Builder::new()
                .name("inflect-polish".to_owned())
                .spawn(move || {
                    let run = run_clean_false_start_llm(
                        text,
                        target_mode.id,
                        rules.text,
                        rules_ms,
                        total_start,
                        provider,
                        cap_ms,
                    );
                    if !rules.matched_ids.is_empty() {
                        let _ = self_tx.send(EngineMsg::RecordVocabHits {
                            ids: rules.matched_ids,
                        });
                    }
                    let _ = reply.send(Ok(run));
                })
            {
                self.track_llm_thread(handle);
            }
            return;
        }
        let llm_provider = match &target_mode.polish {
            PolishBackend::Rules => None,
            PolishBackend::Llm(provider_id) => self
                .resolve_provider_config(provider_id)
                .and_then(|cfg| self.get_or_build_llm(&cfg).ok()),
        };
        if llm_provider.is_some() {
            self.rearm_idle_unload();
        }
        let self_tx = self.self_tx.clone();

        if let Ok(handle) = thread::Builder::new()
            .name("inflect-polish".to_owned())
            .spawn(move || {
                let transcript = Transcript {
                    text,
                    segments: Vec::new(),
                    language: None,
                    audio_ms: 0,
                    infer_ms: 0,
                };
                let res = run_polish_pipeline(
                    &transcript,
                    &target_mode,
                    &vocab,
                    &matcher,
                    llm_provider,
                    llm_timeout_ms,
                    smart_formatting,
                )
                .map(|(run, hit_ids)| {
                    if !hit_ids.is_empty() {
                        let _ = self_tx.send(EngineMsg::RecordVocabHits { ids: hit_ids });
                    }
                    run
                });
                let _ = reply.send(res);
            })
        {
            self.track_llm_thread(handle);
        }
    }

    /// The rules format a dictation when the setting is on and the recognizer did not report
    /// another language. The rules also check the text itself before they change it.
    fn text_formatting(&self, language: Option<&str>) -> Formatting {
        formatting_for(self.settings.smart_formatting, language)
    }

    /// The prompt depends on the setting alone, so the instructions primed at key down are the
    /// ones the request after release sends.
    fn prompt_formatting(&self) -> Formatting {
        formatting_for(self.settings.smart_formatting, None)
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

fn run_clean_false_start_llm(
    raw_text: String,
    mode_id: ModeId,
    rules_text: String,
    rules_ms: u32,
    total_start: Instant,
    provider: Arc<dyn LlmProvider>,
    llm_timeout_ms: u32,
) -> PolishRun {
    let prompt = build_clean_false_start_prompt(&rules_text);
    let timeout = Duration::from_millis(u64::from(llm_timeout_ms.max(1)));
    let llm_start = Instant::now();
    let req = LlmRequest {
        system_prompt: prompt.system,
        user_prompt: prompt.user,
        max_tokens: MAX_LLM_TOKENS,
        temperature: 0.0,
        deadline: llm_start + timeout + CLEAN_CANCEL_GRACE,
    };

    let (done_tx, done_rx) = mpsc::channel();
    let cancel = LlmCancel::new();
    let worker_cancel = cancel.clone();
    let worker_provider = Arc::clone(&provider);
    let worker_handle = thread::Builder::new()
        .name("inflect-llm-sync".to_owned())
        .spawn(move || {
            let _ = done_tx.send(worker_provider.complete_cancellable(
                &req,
                &worker_cancel,
                &mut |_| {},
            ));
        });

    let mut model_text = None;
    let outcome = match done_rx.recv_timeout(timeout) {
        Ok(Ok(resp)) => {
            if let Ok(handle) = worker_handle {
                let _ = handle.join();
            }
            model_text = Some(resp.text.clone());
            match accept_clean_false_start_output(&rules_text, &resp.text) {
                Some(accepted) => Ok(accepted),
                None => Err("false start edit not accepted".to_owned()),
            }
        }
        Ok(Err(err)) => {
            if let Ok(handle) = worker_handle {
                let _ = handle.join();
            }
            Err(err.to_string())
        }
        Err(_) => {
            cancel.cancel();
            provider.cancel_in_flight();
            Err(format!("deadline exceeded ({llm_timeout_ms} ms)"))
        }
    };
    let llm_ms = elapsed_ms(llm_start);

    match outcome {
        Ok(final_text) => PolishRun {
            raw_text,
            final_text,
            mode_id,
            used_llm: true,
            fallback_reason: None,
            model_text,
            rules_ms,
            llm_ms: Some(llm_ms),
            total_ms: elapsed_ms(total_start),
        },
        Err(reason) => PolishRun {
            raw_text,
            final_text: rules_text,
            mode_id,
            used_llm: false,
            fallback_reason: Some(reason),
            model_text,
            rules_ms,
            llm_ms: Some(llm_ms),
            total_ms: elapsed_ms(total_start),
        },
    }
}

fn run_polish_pipeline(
    transcript: &Transcript,
    mode: &Mode,
    vocab: &[VocabEntry],
    matcher: &VocabMatcher,
    llm_provider: Option<Arc<dyn LlmProvider>>,
    llm_timeout_ms: u32,
    smart_formatting: bool,
) -> Result<(PolishRun, Vec<VocabId>)> {
    let total_start = Instant::now();
    let rules_start = Instant::now();
    let formatting = formatting_for(smart_formatting, transcript.language.as_deref());
    let rules = polish_with_matcher_with_hits(&transcript.text, mode, matcher, formatting)?;
    let rules_ms = elapsed_ms(rules_start);

    let Some(provider) = llm_provider else {
        let fallback_reason = match &mode.polish {
            PolishBackend::Rules => None,
            PolishBackend::Llm(_) => Some("no language model available".to_owned()),
        };
        return Ok((
            PolishRun {
                raw_text: transcript.text.clone(),
                final_text: rules.text,
                mode_id: mode.id.clone(),
                used_llm: false,
                fallback_reason,
                model_text: None,
                rules_ms,
                llm_ms: None,
                total_ms: elapsed_ms(total_start),
            },
            rules.matched_ids,
        ));
    };

    let pre_vocab = prepare_for_model(&transcript.text, mode, matcher, formatting);
    let vocab_transcript = Transcript {
        text: pre_vocab.text.clone(),
        ..transcript.clone()
    };
    let prompt = match build_mode_prompt(
        mode,
        &vocab_transcript,
        None,
        vocab,
        formatting_for(smart_formatting, None),
    ) {
        Ok(prompt) => prompt,
        Err(err) => {
            return Ok((
                PolishRun {
                    raw_text: transcript.text.clone(),
                    final_text: rules.text,
                    mode_id: mode.id.clone(),
                    used_llm: false,
                    fallback_reason: Some(format!("prompt build failed: {err}")),
                    model_text: None,
                    rules_ms,
                    llm_ms: None,
                    total_ms: elapsed_ms(total_start),
                },
                rules.matched_ids,
            ));
        }
    };

    let timeout = Duration::from_millis(u64::from(llm_timeout_ms.max(1)));
    let llm_start = Instant::now();
    let req = LlmRequest {
        system_prompt: prompt.system,
        user_prompt: prompt.user,
        max_tokens: MAX_LLM_TOKENS,
        temperature: temperature_for(mode),
        deadline: llm_start + timeout,
    };

    let (done_tx, done_rx) = mpsc::channel();
    let worker_handle = thread::Builder::new()
        .name("inflect-llm-sync".to_owned())
        .spawn(move || {
            let _ = done_tx.send(provider.complete(&req, &mut |_| {}));
        });

    let mut model_text = None;
    let outcome = match done_rx.recv_timeout(timeout) {
        Ok(Ok(resp)) => {
            if let Ok(handle) = worker_handle {
                let _ = handle.join();
            }
            model_text = Some(resp.text.clone());
            let rejected = |reason| format!("model output rejected ({reason:?})");
            let used = match rewrite_from_model(
                &pre_vocab.text,
                &resp.text,
                &rules.text,
                &mode.kind,
                formatting_for(smart_formatting, None),
            ) {
                ModelRewrite::Whole(accepted) => Ok((accepted, None)),
                ModelRewrite::Part { text, reason } => Ok((text, Some(rejected(reason)))),
                ModelRewrite::Refused(reason) => Err(rejected(reason)),
            };
            used.map(|(accepted, partly)| {
                let post_vocab = matcher.apply_with_hits(&accepted);
                let merged = merge_vocab_hits(&pre_vocab.matched_ids, &post_vocab.matched_ids);
                (post_vocab.text, merged, partly)
            })
        }
        Ok(Err(err)) => {
            if let Ok(handle) = worker_handle {
                let _ = handle.join();
            }
            Err(err.to_string())
        }
        Err(_) => Err(format!("deadline exceeded ({llm_timeout_ms} ms)")),
    };
    let llm_ms = elapsed_ms(llm_start);

    match outcome {
        Ok((final_text, hit_ids, partly)) => Ok((
            PolishRun {
                raw_text: transcript.text.clone(),
                final_text,
                mode_id: mode.id.clone(),
                used_llm: true,
                fallback_reason: partly,
                model_text,
                rules_ms,
                llm_ms: Some(llm_ms),
                total_ms: elapsed_ms(total_start),
            },
            hit_ids,
        )),
        Err(reason) => Ok((
            PolishRun {
                raw_text: transcript.text.clone(),
                final_text: rules.text,
                mode_id: mode.id.clone(),
                used_llm: false,
                fallback_reason: Some(reason),
                model_text,
                rules_ms,
                llm_ms: Some(llm_ms),
                total_ms: elapsed_ms(total_start),
            },
            rules.matched_ids,
        )),
    }
}

/// Whether a request failed because its time was up. One started ahead of release has less time
/// than `deadline`, and every provider then says that its deadline expired.
fn missed_its_time(error: &InflectError, deadline: Instant) -> bool {
    Instant::now() >= deadline
        || matches!(error, InflectError::Network(message) if message.contains("deadline expired"))
}

/// A Prompt rewrite copies the request with cuts; any sampling only invites rewording.
fn temperature_for(mode: &Mode) -> f32 {
    if matches!(mode.kind, ModeKind::Prompt) {
        0.0
    } else {
        0.2
    }
}

fn merge_vocab_hits(pre: &[VocabId], post: &[VocabId]) -> Vec<VocabId> {
    let mut pre_counts: HashMap<&VocabId, usize> = HashMap::new();
    for id in pre {
        *pre_counts.entry(id).or_default() += 1;
    }
    let mut post_counts: HashMap<&VocabId, usize> = HashMap::new();
    for id in post {
        *post_counts.entry(id).or_default() += 1;
    }

    let mut out = Vec::with_capacity(pre.len().max(post.len()));
    let mut seen = HashMap::new();
    for id in pre.iter().chain(post.iter()) {
        if seen.insert(id, ()).is_some() {
            continue;
        }
        let count = pre_counts
            .get(id)
            .copied()
            .unwrap_or(0)
            .max(post_counts.get(id).copied().unwrap_or(0));
        for _ in 0..count {
            out.push(id.clone());
        }
    }
    out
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

fn empty_transcript() -> Transcript {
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
