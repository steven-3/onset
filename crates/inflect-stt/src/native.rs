use crate::loudness::raise_soft_speech;
use crate::protocol::LoadedInfo;
use crate::vad::{
    PauseChunkConfig, PauseChunker, SentenceCommitConfig, SpeechEndTracker, TailCut, TailPolicy,
    TimedWord, TrimConfig, context_prompt_tail, find_confirmed_sentence_commit, is_unspaced,
    join_chunk_text, ms_to_samples, samples_to_ms, trim_silence,
};
use inflect_core::voice::holds_voice;
use inflect_core::{
    InflectError, LiveText, ModelCapabilities, Result, Segment, SttEngine, SttOptions, SttStream,
    Transcript,
};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use transcribe_cpp::sys::TRANSCRIBE_EXT_KIND_PARAKEET_BUFFERED_STREAM;
use transcribe_cpp::{
    Backend, CancelToken, ExtSlot, Feature, Model, ModelOptions, ParakeetBufferedStreamOptions,
    RunOptions, Session, SessionOptions, StreamExtension, StreamOptions, TimestampKind,
    TranscriptStyle,
};

mod language;
mod own_voice;
mod stream;

use language::PassLanguage;
use own_voice::{KnownVoice, LoadedVoiceModel, OwnVoice, VoiceModel};
pub use stream::LiveListener;
use stream::*;

const WARM_UP_SILENCE_SAMPLES: usize = 8_000;
const CONTEXT_PROMPT_MAX_CHARS: usize = 240;
/// Compute backend selection for [`NativeSttEngine`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NativeBackend {
    #[default]
    Auto,
    Cpu,
    CpuAccel,
    Metal,
    Vulkan,
    Cuda,
    Rocm,
}

impl From<NativeBackend> for Backend {
    fn from(value: NativeBackend) -> Self {
        match value {
            NativeBackend::Auto => Backend::Auto,
            NativeBackend::Cpu => Backend::Cpu,
            NativeBackend::CpuAccel => Backend::CpuAccel,
            NativeBackend::Metal => Backend::Metal,
            NativeBackend::Vulkan => Backend::Vulkan,
            NativeBackend::Cuda => Backend::Cuda,
            NativeBackend::Rocm => Backend::Rocm,
        }
    }
}

/// Configuration for the in-process `transcribe-cpp` engine.
#[derive(Debug, Clone)]
pub struct NativeConfig {
    pub backend: NativeBackend,
    /// Copy weights into anonymous memory instead of `mmap`. Defaults to `false`.
    pub no_mmap: bool,
    /// CPU thread count (`0` uses `transcribe-cpp` default).
    pub n_threads: i32,
    /// Trim leading and trailing silence before offline/clause inference.
    pub trim_silence: bool,
    pub trim_config: TrimConfig,
    /// Transcribe finished clauses at pauses on long recordings for non-native-streaming models.
    pub pause_chunking: bool,
    /// Decode the unsent audio as soon as the speaker goes quiet, so a release that follows
    /// finds the transcript ready. Needs `trim_silence`.
    pub decode_ahead: bool,
    /// Decode while the speaker talks, for the recording bar only, when a stream asks for it
    /// with `SttOptions::live_preview`. Needs `decode_ahead`.
    pub live_preview: bool,
    /// The speaker model that leaves out what others say while the user dictates. `None` writes
    /// down every voice. See [`ModelCapabilities::can_leave_out_others`].
    pub own_voice: Option<PathBuf>,
    /// Keep native `transcribe.cpp` and `ggml` stderr logging enabled.
    pub verbose_logging: bool,
}

impl Default for NativeConfig {
    fn default() -> Self {
        Self {
            backend: NativeBackend::Auto,
            no_mmap: false,
            n_threads: 0,
            trim_silence: true,
            trim_config: TrimConfig::default(),
            pause_chunking: true,
            decode_ahead: true,
            live_preview: true,
            own_voice: None,
            verbose_logging: false,
        }
    }
}

impl NativeConfig {
    /// Applies test/diagnostic environment overrides (`INFLECT_STT_VERBOSE`,
    /// `INFLECT_STT_NO_TRIM_SILENCE`, `INFLECT_STT_NO_PAUSE_CHUNKING`,
    /// `INFLECT_STT_NO_DECODE_AHEAD`, `INFLECT_STT_NO_LIVE_PREVIEW`).
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if env_flag("INFLECT_STT_VERBOSE") {
            cfg.verbose_logging = true;
        }
        if env_flag("INFLECT_STT_NO_TRIM_SILENCE") {
            cfg.trim_silence = false;
        }
        if env_flag("INFLECT_STT_NO_PAUSE_CHUNKING") {
            cfg.pause_chunking = false;
        }
        if env_flag("INFLECT_STT_NO_DECODE_AHEAD") {
            cfg.decode_ahead = false;
        }
        if env_flag("INFLECT_STT_NO_LIVE_PREVIEW") {
            cfg.live_preview = false;
        }
        cfg
    }
}

fn env_flag(name: &str) -> bool {
    env::var(name)
        .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes"))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy)]
struct ModelProfile {
    supports_vocabulary: bool,
    /// It takes `SttOptions::names`.
    hears_names: bool,
    supports_context_prompt: bool,
    supports_parakeet_buffered: bool,
    supports_transcript_style: bool,
    is_whisper: bool,
}

struct LoadedNative {
    model_path: PathBuf,
    _model: Model,
    session: Option<Session>,
    info: LoadedInfo,
    profile: ModelProfile,
    /// The languages the model lists.
    languages: Vec<String>,
    active_cancel: Option<CancelToken>,
    stream_return_rx: Option<Receiver<Session>>,
    alive: Arc<AtomicBool>,
}

/// Ends a pass of [`NativeSttEngine::transcribe_cancellable`] from another thread.
pub use transcribe_cpp::CancelToken as PassCancel;

/// Thread-safe handle that aborts any in-flight native compute on its [`NativeSttEngine`].
#[derive(Clone, Default)]
pub struct CancelHandle {
    slot: Arc<Mutex<Option<CancelToken>>>,
}

impl CancelHandle {
    pub fn cancel(&self) {
        if let Some(token) = self.slot.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            token.cancel();
        }
    }

    fn set(&self, token: Option<CancelToken>) {
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = token;
    }
}

/// In-process `SttEngine` backed directly by `transcribe-cpp`.
///
/// Used inside `inflect-stt-worker` on desktop and directly on mobile targets.
pub struct NativeSttEngine {
    config: NativeConfig,
    loaded: Option<LoadedNative>,
    cancel_handle: CancelHandle,
    live_listener: Option<LiveListener>,
    /// Empty until the speaker model is loaded, and for good when it cannot be.
    voice_model: LoadedVoiceModel,
    known_voice: KnownVoice,
}

impl std::fmt::Debug for NativeSttEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeSttEngine")
            .field("config", &self.config)
            .field("loaded", &self.loaded.is_some())
            .finish()
    }
}

impl Default for NativeSttEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for NativeSttEngine {
    fn drop(&mut self) {
        self.unload();
    }
}

impl NativeSttEngine {
    pub fn new() -> Self {
        Self::with_config(NativeConfig::default())
    }

    pub fn with_config(config: NativeConfig) -> Self {
        Self {
            config,
            loaded: None,
            cancel_handle: CancelHandle::default(),
            live_listener: None,
            voice_model: Arc::default(),
            known_voice: KnownVoice::default(),
        }
    }

    /// Loads the speaker model beside whatever goes on. A dictation that ends before it is there
    /// writes down every voice.
    fn load_voice_model(&mut self) {
        self.voice_model = LoadedVoiceModel::default();
        let can = self
            .loaded
            .as_ref()
            .is_some_and(|loaded| loaded.info.capabilities.can_leave_out_others());
        let Some(path) = self.config.own_voice.clone().filter(|_| can) else {
            return;
        };
        let (loaded, config) = (Arc::clone(&self.voice_model), self.config.clone());
        let _ = thread::Builder::new()
            .name("inflect-stt-voices".to_owned())
            .spawn(move || {
                #[cfg(windows)]
                inflect_core::windows_helper::work_behind_the_others();
                match VoiceModel::load(&path, &config) {
                    Ok(model) => drop(loaded.set(model)),
                    Err(err) => eprintln!("inflect-stt: no speaker model: {err}"),
                }
            });
    }

    /// Whether the speaker model is loaded.
    pub fn hears_own_voice(&self) -> bool {
        self.voice_model.get().is_some()
    }

    /// How the user sounds, from an earlier [`Self::learned_voice`]. While that is unknown
    /// everybody is written down.
    pub fn set_known_voice(&mut self, sound: Vec<f32>) {
        self.known_voice.set(sound);
    }

    /// How the user sounds, when the last dictation told more about it.
    pub fn learned_voice(&self) -> Option<Vec<f32>> {
        self.known_voice.news()
    }

    /// Called whenever the live text of a stream this engine opens changes.
    pub fn set_live_listener(&mut self, listener: LiveListener) {
        self.live_listener = Some(listener);
    }

    pub fn loaded_info(&self) -> Option<&LoadedInfo> {
        self.loaded.as_ref().map(|l| &l.info)
    }

    /// Returns a handle that cancels any in-flight native transcription from another thread.
    pub fn cancel_handle(&self) -> CancelHandle {
        self.cancel_handle.clone()
    }

    /// Transcribes `audio`, ending early once `cancel` is cancelled from another thread. The
    /// model polls it between decoding steps. Whisper's encoder pass is not interrupted.
    pub fn transcribe_cancellable(
        &mut self,
        audio: &[f32],
        opts: &SttOptions,
        cancel: &CancelToken,
    ) -> Result<Transcript> {
        self.reclaim_returned_session();
        let Some(loaded) = self.loaded.as_mut() else {
            return Err(InflectError::NoModel);
        };
        let Some(session) = loaded.session.as_mut() else {
            return Err(InflectError::Stt(
                "cannot call transcribe while a stream is active".to_owned(),
            ));
        };

        let language = PassLanguage::new(opts, &loaded.languages);
        let total_audio_ms = samples_to_ms(audio.len());
        let (pcm, lead_ms) = if self.config.trim_silence {
            // Whisper writes "Thank you." for a noise. The other models write nothing.
            let heard = (!loaded.profile.is_whisper || holds_voice(audio))
                .then(|| trim_silence(audio, &self.config.trim_config))
                .flatten();
            match heard {
                // Whisper zero-pads < 30 s audio to a fixed 30 s encoder window, so outer
                // trimming saves no compute there; still skip pure silence above.
                Some(_) if loaded.profile.is_whisper && total_audio_ms <= 30_000 => (audio, 0),
                Some(trimmed) => (trimmed.samples, trimmed.lead_ms()),
                None => {
                    return Ok(Transcript {
                        text: String::new(),
                        segments: Vec::new(),
                        language: language.expected,
                        audio_ms: total_audio_ms,
                        infer_ms: 0,
                    });
                }
            }
        } else if audio.is_empty() {
            return Ok(Transcript {
                text: String::new(),
                segments: Vec::new(),
                language: language.expected,
                audio_ms: 0,
                infer_ms: 0,
            });
        } else {
            (audio, 0)
        };

        let pcm = raise_soft_speech(pcm);

        let run_opts = build_run_options(opts, &language, loaded.profile, None, false);
        session.set_cancel_token(cancel);
        self.cancel_handle.set(Some(cancel.clone()));
        let t0 = Instant::now();
        let raw = language.run(session, &pcm, run_opts);
        session.clear_cancel_token();
        self.cancel_handle.set(None);
        let raw = raw.map_err(|err| InflectError::Stt(format!("transcription failed: {err}")))?;
        let infer_ms = elapsed_ms(t0);

        Ok(convert_transcript(
            raw,
            opts,
            &language,
            lead_ms,
            total_audio_ms,
            infer_ms,
        ))
    }

    fn reclaim_returned_session(&mut self) {
        let Some(loaded) = self.loaded.as_mut() else {
            return;
        };
        if loaded.session.is_none()
            && let Some(rx) = &loaded.stream_return_rx
            && let Ok(mut session) = rx.try_recv()
        {
            session.clear_cancel_token();
            loaded.session = Some(session);
            loaded.stream_return_rx = None;
            loaded.active_cancel = None;
            self.cancel_handle.set(None);
        }
    }
}

/// Pays the one-time Metal shader compilation cost for `model_path` by loading the model,
/// opening a session, running a short silent inference pass, and dropping all handles.
pub fn warm_up_in_process(model_path: &Path, config: &NativeConfig) -> Result<()> {
    configure_logging(config);
    let model = load_model_raw(model_path, config)?;
    let mut session = open_session_raw(&model, config)?;
    let silence = vec![0.0f32; WARM_UP_SILENCE_SAMPLES];
    let opts = RunOptions {
        timestamps: TimestampKind::None,
        ..Default::default()
    };
    session
        .run(&silence, &opts)
        .map_err(|err| InflectError::Stt(format!("warm-up inference failed: {err}")))?;
    drop(session);
    drop(model);
    Ok(())
}

fn configure_logging(config: &NativeConfig) {
    if !config.verbose_logging && !env_flag("INFLECT_STT_VERBOSE") {
        transcribe_cpp::disable_logging();
    }
}

fn load_model_raw(model_path: &Path, config: &NativeConfig) -> Result<Model> {
    let opts = ModelOptions {
        backend: config.backend.into(),
        no_mmap: config.no_mmap,
        ..Default::default()
    };
    Model::load_with(model_path, &opts).map_err(|err| {
        InflectError::Stt(format!(
            "model load failed ({}): {err}",
            model_path.display()
        ))
    })
}

fn open_session_raw(model: &Model, config: &NativeConfig) -> Result<Session> {
    model
        .session_with(&SessionOptions {
            n_threads: config.n_threads,
            ..Default::default()
        })
        .map_err(|err| InflectError::Stt(format!("session init failed: {err}")))
}

impl SttEngine for NativeSttEngine {
    fn load(&mut self, model_path: &Path) -> Result<()> {
        configure_logging(&self.config);
        self.reclaim_returned_session();

        if let Some(loaded) = &self.loaded
            && loaded.model_path == model_path
            && loaded.session.is_some()
        {
            return Ok(());
        }

        self.unload();

        let model = load_model_raw(model_path, &self.config)?;
        let raw_caps = model.capabilities().map_err(|err| {
            InflectError::Stt(format!("failed querying model capabilities: {err}"))
        })?;
        let session = open_session_raw(&model, &self.config)?;

        let supports_vocabulary = model.supports(Feature::Vocabulary);
        let supports_context_prompt = model.supports(Feature::ContextPrompt);
        let supports_transcript_style = model.supports(Feature::TranscriptStyle);
        let supports_parakeet_buffered = model.accepts_ext(
            ExtSlot::Stream,
            TRANSCRIBE_EXT_KIND_PARAKEET_BUFFERED_STREAM,
        );
        let arch = model.arch();
        let variant = model.variant();
        let backend = model.backend();
        let word_timings = matches!(
            raw_caps.max_timestamp_kind,
            TimestampKind::Word | TimestampKind::Token
        );

        let capabilities = ModelCapabilities {
            vocabulary_hints: supports_vocabulary,
            word_timings,
            streaming: raw_caps.supports_streaming,
        };
        let is_whisper = arch == "whisper";
        // Parakeet leaves its streaming decoder for a list, and Whisper reads one as text said
        // before. Both get what the user taught Onset and nothing of the window.
        let hears_names = supports_vocabulary && arch == "cohere_v2";

        self.loaded = Some(LoadedNative {
            model_path: model_path.to_path_buf(),
            _model: model,
            session: Some(session),
            info: LoadedInfo {
                capabilities,
                arch,
                variant,
                backend,
            },
            profile: ModelProfile {
                supports_vocabulary,
                hears_names,
                supports_context_prompt,
                supports_parakeet_buffered,
                supports_transcript_style,
                is_whisper,
            },
            languages: raw_caps.languages,
            active_cancel: None,
            stream_return_rx: None,
            alive: Arc::new(AtomicBool::new(true)),
        });
        self.load_voice_model();

        Ok(())
    }

    fn unload(&mut self) {
        self.cancel_handle.set(None);
        if let Some(loaded) = self.loaded.take() {
            loaded.alive.store(false, Ordering::SeqCst);
            if let Some(token) = &loaded.active_cancel {
                token.cancel();
            }
            drop(loaded);
        }
        self.voice_model = LoadedVoiceModel::default();
    }

    fn set_own_voice(&mut self, model: Option<&Path>) {
        if self.config.own_voice.as_deref() != model {
            self.config.own_voice = model.map(Path::to_path_buf);
            self.load_voice_model();
            if model.is_none() {
                self.known_voice.set(Vec::new());
            }
        }
    }

    fn is_loaded(&self) -> bool {
        self.loaded.is_some()
    }

    fn capabilities(&self) -> ModelCapabilities {
        self.loaded
            .as_ref()
            .map(|l| l.info.capabilities)
            .unwrap_or_default()
    }

    fn transcribe(&mut self, audio: &[f32], opts: &SttOptions) -> Result<Transcript> {
        self.transcribe_cancellable(audio, opts, &CancelToken::new())
    }

    fn start_stream(&mut self, opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        self.reclaim_returned_session();
        let Some(loaded) = self.loaded.as_mut() else {
            return Err(InflectError::NoModel);
        };
        if !loaded.info.streams_while_recording() {
            return Err(InflectError::not_implemented("a stream for this model"));
        }
        let Some(mut session) = loaded.session.take() else {
            return Err(InflectError::Stt(
                "a stream is already active on this engine".to_owned(),
            ));
        };

        let cancel = CancelToken::new();
        session.set_cancel_token(&cancel);
        self.cancel_handle.set(Some(cancel.clone()));

        // Parakeet's native buffered streaming ignores vocabulary hints in transcribe-cpp 0.6.0,
        // so fall back to pause-chunked `session.run` whenever the caller passes vocabulary hints.
        // So does a model of several languages: a native stream cannot decode its audio again
        // when the text comes out in another language than the one spoken.
        let use_native_stream = loaded.info.capabilities.streaming
            && opts.hints.is_empty()
            && loaded.languages.len() <= 1;
        let strategy = if use_native_stream {
            StreamStrategy::Native {
                parakeet_buffered: loaded.profile.supports_parakeet_buffered,
            }
        } else {
            // A clause decoded on its own comes back as a full sentence. Without a context
            // prompt the next clause cannot continue it, so committing clauses early would
            // put sentence breaks at every pause.
            let chunk_cfg =
                if !self.config.pause_chunking || !loaded.profile.supports_context_prompt {
                    PauseChunkConfig::disabled()
                } else {
                    PauseChunkConfig::for_linear_model()
                };
            // Models without a context prompt cannot commit blind energy-pause chunks without
            // putting false sentence breaks at pauses. Instead, once uncommitted audio exceeds
            // 11.5 s, decode-ahead requests word timestamps and commits earlier sentences only
            // after subsequent words confirm the boundary in the same full-context pass.
            let sentence_commit_min_ms = if self.config.pause_chunking
                && self.config.decode_ahead
                && self.config.trim_silence
                && !loaded.profile.supports_context_prompt
                && loaded.info.capabilities.word_timings
            {
                Some(11_500)
            } else {
                None
            };
            StreamStrategy::PauseChunked(ClausePlan {
                chunk_cfg,
                trim: self.config.trim_silence.then_some(self.config.trim_config),
                decode_ahead: self.config.decode_ahead,
                // A model with its own streaming decoder lands here only with vocabulary, and
                // that is Parakeet, whose passes cost about ten times the CPU of Cohere's.
                // Previewing it took a 30 s dictation from 4 s to 24 s of CPU and made the
                // release wait, so it shows only what it decodes at pauses.
                live_preview: opts.live_preview
                    && self.config.live_preview
                    && self.config.decode_ahead
                    && self.config.trim_silence
                    && !loaded.info.capabilities.streaming,
                sentence_commit_min_ms,
            })
        };
        let speech_end = match &strategy {
            StreamStrategy::PauseChunked(ClausePlan { trim: Some(_), .. }) => {
                Some(SpeechEndTracker::new())
            }
            _ => None,
        };

        let (cmd_tx, cmd_rx) = mpsc::channel::<StreamCmd>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        let (session_return_tx, session_return_rx) = mpsc::channel::<Session>();
        let shared = Arc::new(Mutex::new(StreamSharedState {
            listener: self.live_listener.clone(),
            ..StreamSharedState::default()
        }));
        let shared_worker = Arc::clone(&shared);
        let alive = Arc::clone(&loaded.alive);
        let opts_owned = opts.clone();
        let language = PassLanguage::new(opts, &loaded.languages);
        let profile = loaded.profile;
        let gate = Arc::new(RunGate::default());
        let runs = RunControl {
            gate: Arc::clone(&gate),
            cancel: cancel.clone(),
            alive: Arc::clone(&alive),
        };

        let own_voice = match &strategy {
            StreamStrategy::PauseChunked(_) if self.config.own_voice.is_some() => {
                let model = Arc::clone(&self.voice_model);
                Some(OwnVoice::new(model, self.known_voice.clone()))
            }
            _ => None,
        };

        let handle = thread::Builder::new()
            .name("inflect-stt-stream".to_owned())
            .spawn(move || {
                let mut session = session;
                match strategy {
                    StreamStrategy::Native { parakeet_buffered } => {
                        run_native_stream_loop(
                            &mut session,
                            &opts_owned,
                            &language,
                            profile,
                            parakeet_buffered,
                            cmd_rx,
                            ready_tx,
                            &shared_worker,
                        );
                    }
                    StreamStrategy::PauseChunked(plan) => {
                        let _ = ready_tx.send(Ok(()));
                        let clauses = ClauseDecoder {
                            session: &mut session,
                            opts: opts_owned,
                            language: &language,
                            profile,
                            trim: plan.trim,
                            runs,
                            own_voice,
                            text: String::new(),
                            segments: Vec::new(),
                            heard_language: None,
                        };
                        run_pause_chunked_loop(clauses, plan, cmd_rx, &shared_worker);
                    }
                }
                session.clear_cancel_token();
                let _ = session_return_tx.send(session);
            })
            .map_err(|err| {
                InflectError::Stt(format!("failed to spawn STT stream thread: {err}"))
            })?;

        match ready_rx.recv() {
            Ok(Ok(())) => {
                loaded.active_cancel = Some(cancel.clone());
                loaded.stream_return_rx = Some(session_return_rx);
                Ok(Box::new(NativeSttStream {
                    cmd_tx: Some(cmd_tx),
                    shared,
                    alive,
                    cancel,
                    gate,
                    speech_end,
                    handle: Some(handle),
                    finished: false,
                }))
            }
            Ok(Err(err)) => {
                let _ = handle.join();
                self.cancel_handle.set(None);
                if let Ok(mut returned) = session_return_rx.try_recv() {
                    returned.clear_cancel_token();
                    loaded.session = Some(returned);
                }
                Err(err)
            }
            Err(_) => {
                let _ = handle.join();
                self.cancel_handle.set(None);
                if let Ok(mut returned) = session_return_rx.try_recv() {
                    returned.clear_cancel_token();
                    loaded.session = Some(returned);
                }
                Err(InflectError::Stt(
                    "STT stream thread exited before initialization".to_owned(),
                ))
            }
        }
    }

    fn warm_up(&mut self, model_path: &Path) -> Result<()> {
        warm_up_in_process(model_path, &self.config)
    }
}

fn build_run_options(
    opts: &SttOptions,
    language: &PassLanguage,
    profile: ModelProfile,
    context_prompt: Option<String>,
    force_word_timings: bool,
) -> RunOptions {
    RunOptions {
        language: language.asked.clone(),
        // Whisper decodes natively with segment timestamp tokens (disabling them via
        // `<|notimestamps|>` saves ~0 ms on its fixed 30 s encoder and slightly alters decoding);
        // linear-time models like Cohere Nano save ~5.7 ms with `TimestampKind::None`.
        timestamps: if opts.word_timings || force_word_timings || profile.is_whisper {
            TimestampKind::Auto
        } else {
            TimestampKind::None
        },
        vocabulary: vocabulary(opts, profile),
        prompt: if profile.supports_context_prompt {
            context_prompt
        } else {
            None
        },
        transcript_style: if opts.without_slips && profile.supports_transcript_style {
            TranscriptStyle::Clean
        } else {
            TranscriptStyle::Default
        },
        ..Default::default()
    }
}

/// The words the model listens for.
fn vocabulary(opts: &SttOptions, profile: ModelProfile) -> Vec<String> {
    let words = if profile.hears_names {
        &opts.names
    } else if profile.supports_vocabulary {
        &opts.hints
    } else {
        return Vec::new();
    };
    let mut words: Vec<String> = words.iter().filter(|w| can_be_listed(w)).cloned().collect();
    if profile.hears_names && !words.is_empty() {
        words.push(HEARD_RIGHT.clone());
    }
    words
}

/// The library refuses the whole pass for one word with a null character, and with some models for
/// one that holds a mark of theirs like `<|en|>`. What was said would be lost.
fn can_be_listed(word: &str) -> bool {
    !word.contains(|c: char| c.is_control() || matches!(c, '<' | '['))
}

/// Words the model writes only when they were said, for `names.h` of the vendored library: "Aaron"
/// does not become the "Erin" of the window, nor "him" a "Tim". The rules after the recognizer
/// still write a name as the window or the user does where both sound the same.
static HEARD_RIGHT: LazyLock<String> = LazyLock::new(|| {
    let lists = [
        LITTLE_WORDS,
        include_str!("../../inflect-text/data/known_names.txt"),
        include_str!("../../inflect-text/data/peoples_names.txt"),
    ];
    let words = lists.iter().flat_map(|list| list.split_whitespace());
    words.fold("\n".to_owned(), |all, word| all + word + "\n")
});

const LITTLE_WORDS: &str = "a about after all am an and any are as at be been before but by can \
    could did do does down each for from get go got had has have he her here him his how i if im in \
    into is it its just me more most much must my no not now of off on one or our out over own she \
    should so some than that the their them then there these they this those to too two under until \
    up us was we were what when where which who why will with would yes yet you your";

fn convert_transcript(
    raw: transcribe_cpp::Transcript,
    opts: &SttOptions,
    language: &PassLanguage,
    offset_ms: u32,
    audio_ms: u32,
    infer_ms: u32,
) -> Transcript {
    let segments = if opts.word_timings && !raw.words.is_empty() {
        raw.words
            .into_iter()
            .map(|w| Segment {
                text: w.text,
                start_ms: clamp_ms(w.t0_ms).saturating_add(offset_ms),
                end_ms: clamp_ms(w.t1_ms).saturating_add(offset_ms),
                confidence: None,
            })
            .collect()
    } else if opts.word_timings {
        raw.segments
            .into_iter()
            .map(|s| Segment {
                text: s.text,
                start_ms: clamp_ms(s.t0_ms).saturating_add(offset_ms),
                end_ms: clamp_ms(s.t1_ms).saturating_add(offset_ms),
                confidence: None,
            })
            .collect()
    } else {
        Vec::new()
    };

    Transcript {
        text: raw.text.trim().to_owned(),
        segments,
        language: raw.language.or_else(|| language.expected.clone()),
        audio_ms,
        infer_ms,
    }
}

fn clamp_ms(ms: i64) -> u32 {
    ms.clamp(0, i64::from(u32::MAX)) as u32
}

fn elapsed_ms(t0: Instant) -> u32 {
    t0.elapsed().as_millis().min(u128::from(u32::MAX)) as u32
}
