use inflect_audio::write_wav_16k_mono;
use inflect_core::{
    AppContext, AppliedStyle, AudioDevice, AudioLevel, AudioSource, ComputerMemory, DataPaths,
    DeliveryOutcome, DownloadPhase, DownloadProgress, EngineObserver, EngineStatus, FieldNews,
    FieldRead, FieldText, FrontApp, HistoryEntry, HistoryPolicy, HistoryStatus, HotkeyBinding,
    HotkeyEvent, HotkeyEventKind, HotkeyListener, InflectError, InstalledModel, LearnedWord,
    LiveText, LlmProvider, LlmRequest, LlmResponse, Made, MemoryPressure, Microphone,
    MicrophoneKind, Mode, ModeId, ModeKind, ModePick, ModelCapabilities, ModelId, ModelKind,
    ModelSource, ModelSpec, NotPastedReason, PasteBehavior, PastedField, PermissionKind,
    PermissionState, Permissions, PolishBackend, ProviderConfig, ProviderId, ProviderKind,
    RecordingTrigger, Result, Rewrite, RewriteOutcome, ScreenText, SecretRef, SecretStore,
    SttEngine, SttInterrupt, SttOptions, SttStream, Style, StyleChoice, TextInjector, Transcript,
    VocabEntry, VocabId, VocabSource, WarmPolicy, WebPage, copy,
};
use inflect_core::{InputHolder, SecretField, SecretWhy};
use inflect_engine::{AgendaOffset, AgendaZone, HelperDesk, HelperScreen, TalkDone, TalkOrder};
use inflect_engine::{
    ClassificationKind, ConnectionVerdict, DiskUsage, DownloadCancel, Engine, EngineAdapters,
    GgufInspection, HelperPids, HistoryQuery, HistoryStore, HuggingFaceCandidate, HuggingFaceRepo,
    HuggingFaceSearchResult, LlmProviderFactory, LogMode, ModelRepository, NoAnswer,
};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn temp_paths(label: &str) -> DataPaths {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("inflect-engine-{label}-{pid}-{}-{seq}", now_ms()));
    fs::create_dir_all(&dir).expect("create temp dir");
    DataPaths::from_root(dir)
}

fn speech_samples(count: usize) -> Vec<f32> {
    (0..count)
        .map(|i| ((i as f32 / 16_000.0) * 440.0 * std::f32::consts::TAU).sin() * 0.2)
        .collect()
}

fn silence_samples(count: usize) -> Vec<f32> {
    vec![0.0; count]
}

/// Speech at a given loudness. The fake recognizer tells dictations apart by it.
fn voice(count: usize, amplitude: f32) -> Vec<f32> {
    (0..count)
        .map(|i| ((i as f32 / 16_000.0) * 440.0 * std::f32::consts::TAU).sin() * amplitude)
        .collect()
}

fn peak(audio: &[f32]) -> f32 {
    audio.iter().fold(0.0, |max, s| max.max(s.abs()))
}

fn sample_model_spec(id: &str) -> ModelSpec {
    ModelSpec {
        id: ModelId::new(id),
        kind: ModelKind::Speech,
        name: format!("Model {id}"),
        source: ModelSource::LocalFile {
            path: PathBuf::from(format!("/fake/{id}.gguf")),
        },
        sha256: None,
        size_bytes: 1_024,
        license: "MIT".to_owned(),
        languages: vec!["en".to_owned()],
        capabilities: ModelCapabilities {
            vocabulary_hints: true,
            word_timings: false,
            streaming: true,
        },
        description: None,
        recommended: false,
        benchmarks: None,
    }
}

#[derive(Clone)]
struct FakeAudioControl {
    chunks: Arc<Mutex<VecDeque<Vec<f32>>>>,
    tail: Arc<Mutex<Vec<f32>>>,
    level: Arc<Mutex<AudioLevel>>,
    devices: Arc<Mutex<Vec<AudioDevice>>>,
    start_count: Arc<AtomicUsize>,
    stop_count: Arc<AtomicUsize>,
    is_capturing: Arc<AtomicBool>,
    /// The microphone goes away once the queued audio is read.
    lost: Arc<AtomicBool>,
    microphone: Arc<Mutex<Option<Microphone>>>,
}

impl FakeAudioControl {
    fn new() -> Self {
        Self {
            chunks: Arc::new(Mutex::new(VecDeque::new())),
            tail: Arc::new(Mutex::new(Vec::new())),
            level: Arc::new(Mutex::new(AudioLevel {
                rms: 0.2,
                peak: 0.4,
            })),
            devices: Arc::new(Mutex::new(vec![AudioDevice {
                id: "mic-1".to_owned(),
                name: "Built-in Mic".to_owned(),
                is_default: true,
            }])),
            start_count: Arc::new(AtomicUsize::new(0)),
            stop_count: Arc::new(AtomicUsize::new(0)),
            is_capturing: Arc::new(AtomicBool::new(false)),
            lost: Arc::new(AtomicBool::new(false)),
            microphone: Arc::default(),
        }
    }

    fn push_chunk(&self, samples: Vec<f32>) {
        self.chunks.lock().unwrap().push_back(samples);
    }

    fn build(&self) -> Box<dyn AudioSource> {
        Box::new(FakeAudioSource { ctrl: self.clone() })
    }
}

struct FakeAudioSource {
    ctrl: FakeAudioControl,
}

impl AudioSource for FakeAudioSource {
    fn microphone(&self) -> Option<Microphone> {
        *self.ctrl.microphone.lock().unwrap()
    }

    fn start(&mut self, _device: Option<&str>) -> Result<()> {
        self.ctrl.start_count.fetch_add(1, Ordering::SeqCst);
        self.ctrl.is_capturing.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        if let Some(chunk) = self.ctrl.chunks.lock().unwrap().pop_front() {
            let n = chunk.len();
            out.extend(chunk);
            Ok(n)
        } else if self.ctrl.lost.swap(false, Ordering::SeqCst) {
            Err(InflectError::Audio(copy::MIC_DISCONNECTED.to_owned()))
        } else {
            Ok(0)
        }
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        self.ctrl.stop_count.fetch_add(1, Ordering::SeqCst);
        self.ctrl.is_capturing.store(false, Ordering::SeqCst);
        Ok(std::mem::take(&mut *self.ctrl.tail.lock().unwrap()))
    }

    fn level(&self) -> AudioLevel {
        *self.ctrl.level.lock().unwrap()
    }

    fn list_devices(&self) -> Result<Vec<AudioDevice>> {
        Ok(self.ctrl.devices.lock().unwrap().clone())
    }
}

#[derive(Clone)]
struct Gate {
    inner: Arc<(Mutex<bool>, Condvar)>,
}

impl Gate {
    fn closed() -> Self {
        Self {
            inner: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    fn open(&self) {
        let (lock, cvar) = &*self.inner;
        *lock.lock().unwrap() = true;
        cvar.notify_all();
    }

    fn wait(&self) {
        let (lock, cvar) = &*self.inner;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = cvar.wait(open).unwrap();
        }
    }
}

#[derive(Clone)]
struct FakeSttControl {
    loaded: Arc<AtomicBool>,
    load_count: Arc<AtomicUsize>,
    unload_count: Arc<AtomicUsize>,
    load_gate: Arc<Mutex<Option<Gate>>>,
    load_started: Arc<Mutex<Option<mpsc::Sender<()>>>>,
    finish_gate: Arc<Mutex<Option<Gate>>>,
    finish_started: Arc<Mutex<Option<mpsc::Sender<()>>>>,
    live: Arc<Mutex<LiveText>>,
    transcript_text: Arc<Mutex<String>>,
    language: Arc<Mutex<String>>,
    fed_sample_counts: Arc<Mutex<Vec<usize>>>,
    live_fed_samples: Arc<AtomicUsize>,
    seen_opts: Arc<Mutex<Vec<SttOptions>>>,
    /// The names streams were told to listen for.
    told: Arc<Mutex<Vec<Vec<String>>>>,
    warm_up_paths: Arc<Mutex<Vec<PathBuf>>>,
    streaming: Arc<AtomicBool>,
    vocabulary_hints: Arc<AtomicBool>,
    word_timings: Arc<AtomicBool>,
    fake_pid: Arc<Mutex<Option<u32>>>,
    /// What was said at each loudness. Other audio reads as `transcript_text`.
    spoken: Arc<Mutex<Vec<(f32, String)>>>,
    /// The loudness of every recording turned into text, in order.
    transcribed: Arc<Mutex<Vec<f32>>>,
    /// Streams dropped without being finished.
    abandoned_streams: Arc<AtomicUsize>,
    /// Whether the model is sent audio while the key is held. Whisper is not.
    streams: Arc<AtomicBool>,
    load_error: Arc<Mutex<Option<InflectError>>>,
    /// Loads started, those that failed included.
    load_attempts: Arc<AtomicUsize>,
    /// How many of the next loads fail.
    failing_loads: Arc<AtomicUsize>,
    /// How many of the next passes and stream ends fail, and whether the helper outlives that.
    failing_passes: Arc<AtomicUsize>,
    survives: Arc<AtomicBool>,
    /// A pass that is interrupted ends its helper, as one that hangs does.
    dies_interrupted: Arc<AtomicBool>,
    /// Whoever asks a recognizer without a model whether it has one keeps it for a moment.
    slow_to_miss_its_model: Arc<AtomicBool>,
    /// The next audio sent to a stream finds the helper dead.
    dies_while_fed: Arc<AtomicBool>,
    unloaded: Arc<Mutex<Option<mpsc::Sender<()>>>>,
    /// The model file loaded, and the one each pass ran on.
    loaded_path: Arc<Mutex<Option<PathBuf>>>,
    pass_paths: Arc<Mutex<Vec<PathBuf>>>,
    /// Held while a stream finishes, like the helper's pipe: asking whether a model is loaded
    /// waits for it.
    slot: Arc<Mutex<()>>,
    turns: Arc<FakeTurns>,
    /// Every speaker model it was given, `None` for none.
    own_voices: Arc<Mutex<Vec<Option<PathBuf>>>>,
}

/// Turns of the recognizer that work which can wait is given, and passes held in them.
#[derive(Default)]
struct FakeTurns {
    state: Mutex<TurnState>,
    changed: Condvar,
}

#[derive(Default)]
struct TurnState {
    turn: u64,
    /// Passes wait until they are let go or interrupted.
    held: bool,
    /// The fake helper stopped: every pass ends.
    stopped: bool,
    /// Passes that do not end when interrupted, like a helper that hangs.
    deaf: bool,
    passes: usize,
    interrupted: usize,
    stops: usize,
}

impl SttInterrupt for FakeTurns {
    fn turn(&self) -> u64 {
        self.state.lock().unwrap().turn
    }

    fn interrupt(&self) {
        self.state.lock().unwrap().turn += 1;
        self.changed.notify_all();
    }

    fn stop(&self) {
        let mut state = self.state.lock().unwrap();
        state.stopped = true;
        state.stops += 1;
        self.changed.notify_all();
    }
}

impl FakeTurns {
    fn hold(&self) {
        self.state.lock().unwrap().held = true;
    }

    fn let_go(&self) {
        self.state.lock().unwrap().held = false;
        self.changed.notify_all();
    }

    /// Runs a pass started in `turn`. `false` when it was interrupted.
    fn pass(&self, turn: u64) -> bool {
        let mut state = self.state.lock().unwrap();
        state.passes += 1;
        self.changed.notify_all();
        loop {
            if state.stopped || (state.turn != turn && !state.deaf) {
                state.interrupted += 1;
                self.changed.notify_all();
                return false;
            }
            if !state.held {
                return true;
            }
            state = self.changed.wait(state).unwrap();
        }
    }

    /// Waits until `pred` holds. `false` if it does not within a few seconds, which means the
    /// engine is stuck.
    fn wait_until(&self, pred: impl Fn(&TurnState) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut state = self.state.lock().unwrap();
        while !pred(&state) {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            state = self.changed.wait_timeout(state, deadline - now).unwrap().0;
        }
        true
    }

    fn passes(&self) -> usize {
        self.state.lock().unwrap().passes
    }
}

impl FakeSttControl {
    fn new(transcript: &str) -> Self {
        Self {
            own_voices: Arc::default(),
            loaded: Arc::new(AtomicBool::new(false)),
            load_count: Arc::new(AtomicUsize::new(0)),
            unload_count: Arc::new(AtomicUsize::new(0)),
            load_gate: Arc::new(Mutex::new(None)),
            load_started: Arc::new(Mutex::new(None)),
            finish_gate: Arc::new(Mutex::new(None)),
            finish_started: Arc::new(Mutex::new(None)),
            live: Arc::new(Mutex::new(LiveText::default())),
            transcript_text: Arc::new(Mutex::new(transcript.to_owned())),
            language: Arc::new(Mutex::new("en".to_owned())),
            fed_sample_counts: Arc::new(Mutex::new(Vec::new())),
            live_fed_samples: Arc::new(AtomicUsize::new(0)),
            seen_opts: Arc::new(Mutex::new(Vec::new())),
            told: Arc::default(),
            warm_up_paths: Arc::new(Mutex::new(Vec::new())),
            streaming: Arc::new(AtomicBool::new(true)),
            vocabulary_hints: Arc::new(AtomicBool::new(true)),
            word_timings: Arc::new(AtomicBool::new(false)),
            fake_pid: Arc::new(Mutex::new(None)),
            spoken: Arc::new(Mutex::new(Vec::new())),
            transcribed: Arc::new(Mutex::new(Vec::new())),
            abandoned_streams: Arc::new(AtomicUsize::new(0)),
            streams: Arc::new(AtomicBool::new(true)),
            load_error: Arc::new(Mutex::new(None)),
            load_attempts: Arc::new(AtomicUsize::new(0)),
            failing_loads: Arc::new(AtomicUsize::new(0)),
            failing_passes: Arc::new(AtomicUsize::new(0)),
            survives: Arc::new(AtomicBool::new(false)),
            dies_interrupted: Arc::new(AtomicBool::new(false)),
            slow_to_miss_its_model: Arc::new(AtomicBool::new(false)),
            dies_while_fed: Arc::new(AtomicBool::new(false)),
            unloaded: Arc::new(Mutex::new(None)),
            loaded_path: Arc::new(Mutex::new(None)),
            pass_paths: Arc::new(Mutex::new(Vec::new())),
            slot: Arc::new(Mutex::new(())),
            turns: Arc::new(FakeTurns::default()),
        }
    }

    /// Audio at `amplitude` reads as `text`.
    fn say(&self, amplitude: f32, text: &str) {
        self.spoken
            .lock()
            .unwrap()
            .push((amplitude, text.to_owned()));
    }

    fn text_heard(&self, loudness: f32) -> String {
        self.transcribed.lock().unwrap().push(loudness);
        self.spoken
            .lock()
            .unwrap()
            .iter()
            .find(|(amplitude, _)| (amplitude - loudness).abs() < 0.01)
            .map_or_else(
                || self.transcript_text.lock().unwrap().clone(),
                |(_, text)| text.clone(),
            )
    }

    /// A helper that times out or dies is gone after it, as the real one is.
    fn fail_if_asked(&self) -> Result<()> {
        if !take_one(&self.failing_passes) {
            return Ok(());
        }
        if !self.survives.load(Ordering::SeqCst) {
            self.loaded.store(false, Ordering::SeqCst);
        }
        Err(InflectError::Stt(HELPER_TIMED_OUT.to_owned()))
    }

    fn build(&self) -> Box<dyn SttEngine> {
        Box::new(FakeSttEngine { ctrl: self.clone() })
    }

    /// A preview of the speech so far.
    fn show(&self, text: &str) {
        let mut live = self.live.lock().unwrap();
        live.shown = Some(text.to_owned());
        live.revision += 1;
    }

    /// A decode made once the speaker went quiet. It is shown too.
    fn settle(&self, text: &str) {
        let mut live = self.live.lock().unwrap();
        live.shown = Some(text.to_owned());
        live.settled = Some(text.to_owned());
        live.revision += 1;
    }

    /// The speaker goes on after a pause, so nothing is settled now.
    fn go_on(&self, text: &str) {
        let mut live = self.live.lock().unwrap();
        live.shown = Some(text.to_owned());
        live.settled = None;
        live.revision += 1;
    }

    /// Unloads the model, so the next key press loads it again.
    fn unload_models_for_test(&self, engine: &Engine) {
        engine.unload_models().unwrap();
        assert!(!self.loaded.load(Ordering::SeqCst));
    }
}

const HELPER_TIMED_OUT: &str = "STT worker timed out after 30000 ms during stream_finish";

/// Counts one off `left`. `false` when none was left.
fn take_one(left: &AtomicUsize) -> bool {
    left.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
        .is_ok()
}

struct FakeSttEngine {
    ctrl: FakeSttControl,
}

struct FakeSttStream {
    ctrl: FakeSttControl,
    fed: usize,
    loudness: f32,
    finished: bool,
}

impl Drop for FakeSttStream {
    fn drop(&mut self) {
        if !self.finished {
            self.ctrl.abandoned_streams.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl SttStream for FakeSttStream {
    fn feed(&mut self, audio: &[f32]) -> Result<()> {
        if self.ctrl.dies_while_fed.swap(false, Ordering::SeqCst) {
            self.ctrl.loaded.store(false, Ordering::SeqCst);
            return Err(InflectError::Stt("STT worker exited".to_owned()));
        }
        self.fed += audio.len();
        self.loudness = self.loudness.max(peak(audio));
        self.ctrl
            .live_fed_samples
            .fetch_add(audio.len(), Ordering::SeqCst);
        Ok(())
    }

    fn listen_for(&mut self, names: &[String]) -> Result<()> {
        self.ctrl.told.lock().unwrap().push(names.to_vec());
        Ok(())
    }

    fn live(&self) -> LiveText {
        // A recognizer shows words only once it has heard audio, so a test that waits for them
        // knows the audio before them reached the stream.
        if self.fed == 0 {
            return LiveText::default();
        }
        self.ctrl.live.lock().unwrap().clone()
    }

    fn finish(mut self: Box<Self>) -> Result<Transcript> {
        self.finished = true;
        let slot = self.ctrl.slot.clone();
        let _slot = slot.lock().unwrap();
        if let Some(tx) = self.ctrl.finish_started.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(gate) = self.ctrl.finish_gate.lock().unwrap().clone() {
            gate.wait();
        }
        self.ctrl.fail_if_asked()?;
        self.ctrl.fed_sample_counts.lock().unwrap().push(self.fed);
        let text = self.ctrl.text_heard(self.loudness);
        Ok(Transcript {
            text,
            segments: Vec::new(),
            language: Some(self.ctrl.language.lock().unwrap().clone()),
            audio_ms: ((self.fed as u64 * 1_000) / 16_000) as u32,
            infer_ms: 25,
        })
    }
}

impl SttEngine for FakeSttEngine {
    fn load(&mut self, model_path: &Path) -> Result<()> {
        self.ctrl.load_attempts.fetch_add(1, Ordering::SeqCst);
        if let Some(tx) = self.ctrl.load_started.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(gate) = self.ctrl.load_gate.lock().unwrap().clone() {
            gate.wait();
        }
        if let Some(err) = self.ctrl.load_error.lock().unwrap().clone() {
            self.ctrl.loaded.store(false, Ordering::SeqCst);
            return Err(err);
        }
        if take_one(&self.ctrl.failing_loads) {
            self.ctrl.loaded.store(false, Ordering::SeqCst);
            return Err(InflectError::Stt(
                "STT worker timed out during load".to_owned(),
            ));
        }
        self.ctrl.load_count.fetch_add(1, Ordering::SeqCst);
        *self.ctrl.loaded_path.lock().unwrap() = Some(model_path.to_path_buf());
        self.ctrl.loaded.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn unload(&mut self) {
        self.ctrl.unload_count.fetch_add(1, Ordering::SeqCst);
        self.ctrl.loaded.store(false, Ordering::SeqCst);
        if let Some(tx) = self.ctrl.unloaded.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }

    fn set_own_voice(&mut self, model: Option<&Path>) {
        let model = model.map(Path::to_path_buf);
        let mut given = self.ctrl.own_voices.lock().unwrap();
        if given.last().unwrap_or(&None) != &model {
            given.push(model);
        }
    }

    fn is_loaded(&self) -> bool {
        let _slot = self.ctrl.slot.lock().unwrap();
        let loaded = self.ctrl.loaded.load(Ordering::SeqCst);
        if !loaded && self.ctrl.slow_to_miss_its_model.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(200));
        }
        loaded
    }

    fn capabilities(&self) -> ModelCapabilities {
        ModelCapabilities {
            vocabulary_hints: self.ctrl.vocabulary_hints.load(Ordering::SeqCst),
            word_timings: self.ctrl.word_timings.load(Ordering::SeqCst),
            streaming: self.ctrl.streaming.load(Ordering::SeqCst),
        }
    }

    fn transcribe(&mut self, audio: &[f32], opts: &SttOptions) -> Result<Transcript> {
        self.ctrl.seen_opts.lock().unwrap().push(opts.clone());
        if let Some(tx) = self.ctrl.finish_started.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(gate) = self.ctrl.finish_gate.lock().unwrap().clone() {
            gate.wait();
        }
        self.ctrl.fail_if_asked()?;
        self.ctrl
            .fed_sample_counts
            .lock()
            .unwrap()
            .push(audio.len());
        let text = self.ctrl.text_heard(peak(audio));
        Ok(Transcript {
            text,
            segments: Vec::new(),
            language: Some(self.ctrl.language.lock().unwrap().clone()),
            audio_ms: ((audio.len() as u64 * 1_000) / 16_000) as u32,
            infer_ms: 30,
        })
    }

    fn start_stream(&mut self, opts: &SttOptions) -> Result<Box<dyn SttStream>> {
        if !self.ctrl.streams.load(Ordering::SeqCst) {
            return Err(InflectError::not_implemented("a stream for this model"));
        }
        self.ctrl.seen_opts.lock().unwrap().push(opts.clone());
        Ok(Box::new(FakeSttStream {
            ctrl: self.ctrl.clone(),
            fed: 0,
            loudness: 0.0,
            finished: false,
        }))
    }

    fn warm_up(&mut self, model_path: &Path) -> Result<()> {
        self.ctrl
            .warm_up_paths
            .lock()
            .unwrap()
            .push(model_path.to_path_buf());
        Ok(())
    }

    fn worker_pid(&self) -> Option<u32> {
        if self.ctrl.loaded.load(Ordering::SeqCst) {
            *self.ctrl.fake_pid.lock().unwrap()
        } else {
            None
        }
    }

    fn interrupter(&self) -> Option<Arc<dyn SttInterrupt>> {
        Some(self.ctrl.turns.clone())
    }

    fn transcribe_unless_interrupted(
        &mut self,
        audio: &[f32],
        opts: &SttOptions,
        turn: u64,
    ) -> Result<Option<Transcript>> {
        if self.ctrl.turns.turn() != turn {
            return Ok(None);
        }
        if let Some(path) = self.ctrl.loaded_path.lock().unwrap().clone() {
            self.ctrl.pass_paths.lock().unwrap().push(path);
        }
        if !self.ctrl.turns.pass(turn) {
            if self.ctrl.dies_interrupted.load(Ordering::SeqCst) {
                self.ctrl.loaded.store(false, Ordering::SeqCst);
                return Err(InflectError::Stt("STT worker did not end".to_owned()));
            }
            return Ok(None);
        }
        self.transcribe(audio, opts).map(Some)
    }
}

type HotkeyCallback = Box<dyn Fn(HotkeyEvent) + Send + Sync>;

#[derive(Clone)]
struct FakeHotkeyControl {
    callback: Arc<Mutex<Option<HotkeyCallback>>>,
    started: Arc<AtomicBool>,
    bindings: Arc<Mutex<Vec<HotkeyBinding>>>,
    paste_last: Arc<Mutex<Option<HotkeyBinding>>>,
    talk: Arc<Mutex<Option<HotkeyBinding>>>,
}

impl FakeHotkeyControl {
    fn new() -> Self {
        Self {
            callback: Arc::new(Mutex::new(None)),
            started: Arc::new(AtomicBool::new(false)),
            bindings: Arc::new(Mutex::new(Vec::new())),
            paste_last: Arc::default(),
            talk: Arc::default(),
        }
    }

    fn emit(&self, kind: HotkeyEventKind, at_ms: u64) {
        if let Some(cb) = self.callback.lock().unwrap().as_ref() {
            cb(HotkeyEvent { kind, at_ms });
        }
    }

    fn build(&self) -> Box<dyn HotkeyListener> {
        Box::new(FakeHotkeyListener { ctrl: self.clone() })
    }
}

struct FakeHotkeyListener {
    ctrl: FakeHotkeyControl,
}

impl HotkeyListener for FakeHotkeyListener {
    fn start(
        &mut self,
        binding: &HotkeyBinding,
        callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        self.ctrl.bindings.lock().unwrap().push(binding.clone());
        *self.ctrl.callback.lock().unwrap() = Some(callback);
        self.ctrl.started.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn update_binding(&mut self, binding: &HotkeyBinding) -> Result<()> {
        self.ctrl.bindings.lock().unwrap().push(binding.clone());
        Ok(())
    }

    fn set_paste_last(&mut self, binding: Option<&HotkeyBinding>) -> Result<()> {
        *self.ctrl.paste_last.lock().unwrap() = binding.cloned();
        Ok(())
    }

    fn set_talk(&mut self, binding: Option<&HotkeyBinding>) -> Result<()> {
        *self.ctrl.talk.lock().unwrap() = binding.cloned();
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        self.ctrl.started.store(false, Ordering::SeqCst);
        *self.ctrl.callback.lock().unwrap() = None;
        Ok(())
    }
}

#[derive(Clone)]
struct FakeInjectorControl {
    pasted: Arc<Mutex<Vec<String>>>,
    /// The pastes among them that put the clipboard back whatever happens.
    pasted_again: Arc<Mutex<Vec<String>>>,
    clipboard: Arc<Mutex<Option<String>>>,
    fail_paste: Arc<AtomicBool>,
    fail_clipboard: Arc<AtomicBool>,
    /// macOS turned secure input on after the engine looked at the field, so the paste is
    /// refused there.
    secure_input: Arc<AtomicBool>,
    /// The app in front changed before the paste keys, so the words stay on the clipboard.
    app_changed: Arc<AtomicBool>,
    deliver_gate: Arc<Mutex<Option<Gate>>>,
    deliver_started: Arc<Mutex<Option<mpsc::Sender<()>>>>,
}

impl FakeInjectorControl {
    fn new() -> Self {
        Self {
            pasted: Arc::new(Mutex::new(Vec::new())),
            pasted_again: Arc::default(),
            clipboard: Arc::new(Mutex::new(None)),
            fail_paste: Arc::new(AtomicBool::new(false)),
            fail_clipboard: Arc::new(AtomicBool::new(false)),
            secure_input: Arc::new(AtomicBool::new(false)),
            app_changed: Arc::new(AtomicBool::new(false)),
            deliver_gate: Arc::new(Mutex::new(None)),
            deliver_started: Arc::new(Mutex::new(None)),
        }
    }

    fn build(&self) -> Box<dyn TextInjector> {
        Box::new(FakeInjector { ctrl: self.clone() })
    }
}

struct FakeInjector {
    ctrl: FakeInjectorControl,
}

impl TextInjector for FakeInjector {
    fn paste_and_put_back(&self, text: &str) -> Result<DeliveryOutcome> {
        let outcome = self.deliver(text, &PasteBehavior::default())?;
        if outcome == DeliveryOutcome::Pasted {
            self.ctrl.pasted_again.lock().unwrap().push(text.to_owned());
        }
        Ok(outcome)
    }

    fn deliver(&self, text: &str, behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        if let Some(tx) = self.ctrl.deliver_started.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(gate) = self.ctrl.deliver_gate.lock().unwrap().clone() {
            gate.wait();
        }
        if behavior.paste_at_cursor {
            // As the macOS injector refuses.
            if self.ctrl.secure_input.load(Ordering::SeqCst) {
                return Ok(DeliveryOutcome::RefusedSecureInput);
            }
            if self.ctrl.fail_paste.load(Ordering::SeqCst) {
                return Err(InflectError::Deliver("paste rejected by target app".into()));
            }
            // As the Windows injector leaves them.
            if self.ctrl.app_changed.load(Ordering::SeqCst) {
                *self.ctrl.clipboard.lock().unwrap() = Some(text.to_owned());
                return Ok(DeliveryOutcome::CopiedToClipboard);
            }
            self.ctrl.pasted.lock().unwrap().push(text.to_owned());
            Ok(DeliveryOutcome::Pasted)
        } else {
            if self.ctrl.fail_clipboard.load(Ordering::SeqCst) {
                return Err(InflectError::Deliver("pasteboard unavailable".into()));
            }
            *self.ctrl.clipboard.lock().unwrap() = Some(text.to_owned());
            Ok(DeliveryOutcome::CopiedToClipboard)
        }
    }
}

#[derive(Clone)]
struct FakePermissions {
    /// How often the microphone was asked about.
    asked: Arc<AtomicUsize>,
    /// Every answer waits for it while there is one.
    slow: Arc<Mutex<Option<Gate>>>,
    states: Arc<Mutex<HashMap<PermissionKind, PermissionState>>>,
    opened_settings: Arc<Mutex<Vec<PermissionKind>>>,
}

impl FakePermissions {
    fn granted_all() -> Self {
        let mut map = HashMap::new();
        map.insert(PermissionKind::Microphone, PermissionState::Granted);
        map.insert(PermissionKind::Accessibility, PermissionState::Granted);
        map.insert(PermissionKind::InputMonitoring, PermissionState::Granted);
        Self {
            asked: Arc::default(),
            slow: Arc::default(),
            states: Arc::new(Mutex::new(map)),
            opened_settings: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn set(&self, kind: PermissionKind, state: PermissionState) {
        self.states.lock().unwrap().insert(kind, state);
    }
}

impl Permissions for FakePermissions {
    fn check(&self, kind: PermissionKind) -> PermissionState {
        if kind == PermissionKind::Microphone {
            self.asked.fetch_add(1, Ordering::SeqCst);
        }
        let slow = self.slow.lock().unwrap().clone();
        if let Some(gate) = slow {
            gate.wait();
        }
        *self
            .states
            .lock()
            .unwrap()
            .get(&kind)
            .unwrap_or(&PermissionState::NotDetermined)
    }

    fn request(&self, kind: PermissionKind) -> Result<PermissionState> {
        self.set(kind, PermissionState::Granted);
        Ok(PermissionState::Granted)
    }

    fn open_settings(&self, kind: PermissionKind) -> Result<()> {
        self.opened_settings.lock().unwrap().push(kind);
        Ok(())
    }
}

type LaterPage = (mpsc::Receiver<()>, Option<WebPage>);

#[derive(Clone)]
struct FakeFrontApp {
    ctx: Arc<Mutex<Option<AppContext>>>,
    /// What the browser tells when it is asked for its page again: once the sender is dropped, or
    /// at once without one.
    page_told_later: Arc<Mutex<Option<LaterPage>>>,
    lookup_gate: Arc<Mutex<Option<Gate>>>,
    lookup_started: Arc<Mutex<Option<mpsc::Sender<()>>>>,
    /// A lookup found a password field.
    saw_secure: Arc<AtomicBool>,
    /// Lookups that have ended.
    lookups: Arc<AtomicUsize>,
    /// The character right before the cursor, when the app tells.
    before_cursor: Arc<Mutex<Option<char>>>,
    /// Times that character was read.
    cursor_reads: Arc<AtomicUsize>,
    /// The apps that run.
    running: Arc<Mutex<Vec<String>>>,
    field: Arc<FakeField>,
    /// What the window in front shows, and how often it was read.
    screen: Arc<Mutex<Option<ScreenText>>>,
    screen_reads: Arc<AtomicUsize>,
}

/// The text field a dictation goes into, when it can be read at all.
#[derive(Default)]
struct FakeField {
    state: Mutex<FieldState>,
    changed: Condvar,
    /// Times the engine asked for the field, and times it read text in it.
    asked: AtomicUsize,
    reads: AtomicUsize,
    /// Every read waits here, as in an app that hangs.
    hang: Mutex<Option<Gate>>,
}

#[derive(Default)]
struct FieldState {
    text: Option<String>,
    cursor: usize,
    revision: u64,
    left: bool,
}

impl FakeField {
    /// The field holds `text`, with the cursor where `|` stands.
    fn holds(&self, text: &str) {
        let mut state = self.state.lock().unwrap();
        state.cursor = text.find('|').expect("a cursor");
        state.text = Some(text.replace('|', ""));
        state.revision += 1;
        state.left = false;
        self.changed.notify_all();
    }

    fn leave(&self) {
        self.state.lock().unwrap().left = true;
        self.changed.notify_all();
    }

    /// Waits until the engine has read the field `more` times from now on.
    fn wait_for_reads(&self, more: usize) {
        self.wait_for_reads_in_all(self.reads.load(Ordering::SeqCst) + more);
    }

    fn wait_for_reads_in_all(&self, wanted: usize) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.reads.load(Ordering::SeqCst) < wanted {
            assert!(Instant::now() < deadline, "the field was not read");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

struct OpenField {
    field: Arc<FakeField>,
    seen: u64,
}

impl PastedField for OpenField {
    fn cursor(&mut self) -> Option<usize> {
        Some(self.field.state.lock().unwrap().cursor)
    }

    fn read(&mut self, range: std::ops::Range<usize>) -> FieldRead {
        self.field.reads.fetch_add(1, Ordering::SeqCst);
        let hang = self.field.hang.lock().unwrap().clone();
        if let Some(gate) = hang {
            gate.wait();
        }
        let state = self.field.state.lock().unwrap();
        if state.left {
            return FieldRead::Left;
        }
        // Only plain letters are used here, so a byte is a unit.
        let text = state.text.clone().unwrap_or_default();
        let end = range.end.min(text.len());
        let start = range.start.min(end);
        FieldRead::Text(FieldText {
            text: text[start..end].to_owned(),
            start,
            at_end: end == text.len(),
            cursor: Some(state.cursor),
        })
    }

    fn is_back(&mut self) -> bool {
        !self.field.state.lock().unwrap().left
    }

    fn wait(&mut self, at_most: Duration) -> FieldNews {
        let deadline = Instant::now() + at_most;
        let mut state = self.field.state.lock().unwrap();
        loop {
            if state.left {
                return FieldNews::Left;
            }
            if state.revision != self.seen {
                self.seen = state.revision;
                return FieldNews::Changed;
            }
            let now = Instant::now();
            if now >= deadline {
                return FieldNews::Nothing;
            }
            let waited = self.field.changed.wait_timeout(state, deadline - now);
            state = waited.unwrap().0;
        }
    }
}

impl FakeFrontApp {
    fn normal() -> Self {
        Self {
            ctx: Arc::new(Mutex::new(Some(AppContext {
                bundle_id: Some("com.apple.Notes".to_owned()),
                app_name: "Notes".to_owned(),
                window_title: Some("Draft".to_owned()),
                is_secure_field: false,
                secret: None,
                page: None,
            }))),
            page_told_later: Arc::default(),
            lookup_gate: Arc::new(Mutex::new(None)),
            lookup_started: Arc::new(Mutex::new(None)),
            saw_secure: Arc::new(AtomicBool::new(false)),
            lookups: Arc::new(AtomicUsize::new(0)),
            before_cursor: Arc::new(Mutex::new(None)),
            cursor_reads: Arc::new(AtomicUsize::new(0)),
            running: Arc::default(),
            field: Arc::default(),
            screen: Arc::default(),
            screen_reads: Arc::default(),
        }
    }

    /// Puts `app_name` in front, with a window title for a browser.
    fn set_app(&self, bundle_id: &str, app_name: &str, window_title: Option<&str>) {
        *self.ctx.lock().unwrap() = Some(AppContext {
            bundle_id: Some(bundle_id.to_owned()),
            app_name: app_name.to_owned(),
            window_title: window_title.map(str::to_owned),
            is_secure_field: false,
            secret: None,
            page: None,
        });
    }

    /// Puts a browser in front that no list knows, on the page at `address`.
    fn set_page(&self, title: &str, address: Option<&str>) {
        *self.ctx.lock().unwrap() = Some(AppContext {
            bundle_id: Some("org.unknown.Surf".to_owned()),
            app_name: "Surf".to_owned(),
            window_title: Some(title.to_owned()),
            is_secure_field: false,
            secret: None,
            page: Some(WebPage::from_addresses(true, address)),
        });
    }

    fn set_secure(&self, secure: bool) {
        if let Some(ctx) = self.ctx.lock().unwrap().as_mut() {
            ctx.is_secure_field = secure;
            ctx.secret = None;
        }
    }

    /// The looks cannot tell whether the field takes passwords, because some app keeps typing
    /// private and macOS does not say which.
    fn set_in_doubt(&self) {
        if let Some(ctx) = self.ctx.lock().unwrap().as_mut() {
            ctx.is_secure_field = true;
            ctx.secret = Some(SecretField {
                certain: false,
                why: SecretWhy::ElementUnknown,
                holder: InputHolder::Unknown,
                role: Some("AXScrollArea".to_owned()),
                blocked_by: Some(copy::BLOCKED_BY_UNKNOWN.to_owned()),
            });
        }
    }

    /// A panel of 1Password has the keyboard.
    fn set_under_a_panel(&self) {
        if let Some(ctx) = self.ctx.lock().unwrap().as_mut() {
            ctx.is_secure_field = true;
            ctx.secret = Some(SecretField {
                certain: true,
                why: SecretWhy::OtherWindow,
                holder: InputHolder::OtherApp,
                role: Some("AXTextField".to_owned()),
                blocked_by: Some("1Password".to_owned()),
            });
        }
    }

    /// Waits for `more` lookups to end, counted from `before`.
    fn wait_for_lookups(&self, before: usize, more: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.lookups.load(Ordering::SeqCst) < before + more {
            assert!(Instant::now() < deadline, "the field was not looked at");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Waits for the two lookups at the first key down: the one that only warms up, and the one
    /// that counts. A late one would be taken for the look at release.
    fn wait_for_the_lookups_at_key_down(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.lookups.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline, "no lookups at key down");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Waits until a lookup has found a password field, for at most `wait`.
    fn wait_for_a_secure_lookup(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        while !self.saw_secure.load(Ordering::SeqCst) {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    }
}

impl FrontApp for FakeFrontApp {
    fn account_name(&self) -> Option<String> {
        Some("Robin Hale".to_owned())
    }

    fn current(&self) -> Result<Option<AppContext>> {
        if let Some(tx) = self.lookup_started.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(gate) = self.lookup_gate.lock().unwrap().clone() {
            gate.wait();
        }
        let ctx = self.ctx.lock().unwrap().clone();
        if ctx.as_ref().is_some_and(|ctx| ctx.is_secure_field) {
            self.saw_secure.store(true, Ordering::SeqCst);
        }
        self.lookups.fetch_add(1, Ordering::SeqCst);
        Ok(ctx)
    }

    fn current_and_char_before_cursor(&self) -> Result<(Option<AppContext>, Option<char>)> {
        self.cursor_reads.fetch_add(1, Ordering::SeqCst);
        Ok((self.current()?, *self.before_cursor.lock().unwrap()))
    }

    fn web_page(&self, _app: &AppContext) -> Option<WebPage> {
        let (told, page) = self.page_told_later.lock().unwrap().take()?;
        let _ = told.recv();
        page
    }

    fn app_names(&self) -> Vec<String> {
        self.running.lock().unwrap().clone()
    }

    fn screen_text(&self, _budget: Duration) -> Option<ScreenText> {
        let screen = self.screen.lock().unwrap().clone();
        self.screen_reads.fetch_add(1, Ordering::SeqCst);
        let mut screen = screen?;
        // The window is one of the app in front, unless the test says otherwise.
        if screen.app_name.is_empty() {
            let front = self.ctx.lock().unwrap();
            screen.app_name = front.as_ref().map(|app| app.app_name.clone())?;
        }
        Some(screen)
    }

    fn pasted_field(&self, _app: &AppContext) -> Option<Box<dyn PastedField>> {
        self.field.asked.fetch_add(1, Ordering::SeqCst);
        let state = self.field.state.lock().unwrap();
        state.text.is_some().then(|| {
            Box::new(OpenField {
                field: self.field.clone(),
                seen: state.revision,
            }) as Box<dyn PastedField>
        })
    }
}

#[derive(Clone, Default)]
struct FakeSecretStore {
    values: Arc<Mutex<HashMap<SecretRef, String>>>,
}

impl SecretStore for FakeSecretStore {
    fn get(&self, key: &SecretRef) -> Result<Option<String>> {
        Ok(self.values.lock().unwrap().get(key).cloned())
    }

    fn set(&self, key: &SecretRef, secret: &str) -> Result<()> {
        self.values
            .lock()
            .unwrap()
            .insert(key.clone(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, key: &SecretRef) -> Result<()> {
        self.values.lock().unwrap().remove(key);
        Ok(())
    }
}

type Edit = fn(&str) -> String;

#[derive(Clone)]
struct FakeLlmBehavior {
    response: Arc<Mutex<Result<String>>>,
    /// Edits the text of the request, in place of `response`.
    edit: Arc<Mutex<Option<Edit>>>,
    verdict: Arc<Mutex<ConnectionVerdict>>,
    delay: Arc<Mutex<Duration>>,
    gate: Arc<Mutex<Option<Gate>>>,
    /// Loading waits here.
    warm_gate: Arc<Mutex<Option<Gate>>>,
    started: Arc<Mutex<Option<mpsc::Sender<()>>>>,
    warm_count: Arc<AtomicUsize>,
    unload_count: Arc<AtomicUsize>,
    cancel_count: Arc<AtomicUsize>,
    build_count: Arc<AtomicUsize>,
    built: Arc<Mutex<Vec<ProviderConfig>>>,
    ready_now: Arc<AtomicBool>,
    seen_user_prompts: Arc<Mutex<Vec<String>>>,
    seen_system_prompts: Arc<Mutex<Vec<String>>>,
    primed_with: Arc<Mutex<Vec<LlmRequest>>>,
    fake_pid: Arc<Mutex<Option<u32>>>,
    alive: Arc<AtomicBool>,
    /// Loading fails with this.
    warm_error: Arc<Mutex<Option<String>>>,
    /// Apple's on-device model, on a Mac whose app has the helper for it.
    apple: Arc<Mutex<Option<FakeLlmBehavior>>>,
    /// Services are asked over HTTP, as the app does it. The address is a [`Service`].
    over_http: Arc<AtomicBool>,
}

impl FakeLlmBehavior {
    fn immediate(text: &str) -> Self {
        Self {
            response: Arc::new(Mutex::new(Ok(text.to_owned()))),
            edit: Arc::new(Mutex::new(None)),
            warm_gate: Arc::default(),
            verdict: Arc::new(Mutex::new(ConnectionVerdict::Works)),
            delay: Arc::new(Mutex::new(Duration::ZERO)),
            gate: Arc::new(Mutex::new(None)),
            started: Arc::new(Mutex::new(None)),
            warm_count: Arc::new(AtomicUsize::new(0)),
            unload_count: Arc::new(AtomicUsize::new(0)),
            cancel_count: Arc::new(AtomicUsize::new(0)),
            build_count: Arc::new(AtomicUsize::new(0)),
            built: Arc::default(),
            ready_now: Arc::new(AtomicBool::new(true)),
            seen_user_prompts: Arc::new(Mutex::new(Vec::new())),
            seen_system_prompts: Arc::new(Mutex::new(Vec::new())),
            primed_with: Arc::new(Mutex::new(Vec::new())),
            fake_pid: Arc::new(Mutex::new(None)),
            alive: Arc::new(AtomicBool::new(false)),
            warm_error: Arc::default(),
            apple: Arc::default(),
            over_http: Arc::default(),
        }
    }
}

/// The text a request holds, without what stands around it.
fn asked_about(prompt: &str) -> &str {
    let from = prompt.rfind("<transcript>\n").map_or(0, |at| at + 13);
    prompt[from..].trim_end_matches("</transcript>").trim()
}

struct FakeLlmProvider {
    id: ProviderId,
    made_for_dictation: bool,
    behavior: FakeLlmBehavior,
}

impl LlmProvider for FakeLlmProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn warm(&self, _deadline: Instant) -> Result<()> {
        self.behavior.warm_count.fetch_add(1, Ordering::SeqCst);
        let gate = self.behavior.warm_gate.lock().unwrap().clone();
        if let Some(gate) = gate {
            gate.wait();
        }
        if let Some(error) = self.behavior.warm_error.lock().unwrap().clone() {
            return Err(InflectError::Llm(error));
        }
        self.behavior.alive.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn unload(&self) {
        self.behavior.unload_count.fetch_add(1, Ordering::SeqCst);
        self.behavior.alive.store(false, Ordering::SeqCst);
    }

    fn worker_pid(&self) -> Option<u32> {
        if self.behavior.alive.load(Ordering::SeqCst) {
            *self.behavior.fake_pid.lock().unwrap()
        } else {
            None
        }
    }

    fn is_ready_now(&self) -> bool {
        self.behavior.ready_now.load(Ordering::SeqCst)
    }

    fn is_made_for_dictation(&self) -> bool {
        self.made_for_dictation
    }

    fn cancel_in_flight(&self) {
        self.behavior.cancel_count.fetch_add(1, Ordering::SeqCst);
    }

    fn prime(&self, req: &LlmRequest) -> Result<()> {
        self.behavior.primed_with.lock().unwrap().push(req.clone());
        Ok(())
    }

    fn complete(&self, req: &LlmRequest, _on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        self.behavior
            .seen_user_prompts
            .lock()
            .unwrap()
            .push(req.user_prompt.clone());
        self.behavior
            .seen_system_prompts
            .lock()
            .unwrap()
            .push(req.system_prompt.clone());
        if let Some(tx) = self.behavior.started.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(gate) = self.behavior.gate.lock().unwrap().clone() {
            gate.wait();
        }
        let delay = *self.behavior.delay.lock().unwrap();
        if !delay.is_zero() {
            std::thread::sleep(delay);
        }
        let edit = *self.behavior.edit.lock().unwrap();
        let resp = match edit {
            Some(edit) => edit(asked_about(&req.user_prompt)),
            None => self.behavior.response.lock().unwrap().clone()?,
        };
        Ok(LlmResponse {
            text: resp,
            infer_ms: 15,
            prompt_tokens: Some(12),
            completion_tokens: Some(6),
        })
    }
}

impl LlmProviderFactory for FakeLlmBehavior {
    fn build(
        &self,
        config: &ProviderConfig,
        secrets: &dyn SecretStore,
        _warm: WarmPolicy,
    ) -> Result<Arc<dyn LlmProvider>> {
        self.build_count.fetch_add(1, Ordering::SeqCst);
        self.built.lock().unwrap().push(config.clone());
        if self.over_http.load(Ordering::SeqCst) {
            return Ok(Arc::from(inflect_llm::build_provider(config, secrets)?));
        }
        Ok(Arc::new(FakeLlmProvider {
            id: config.id.clone(),
            made_for_dictation: matches!(&config.kind, ProviderKind::LocalLlama { model }
                if inflect_core::is_made_for_dictation(Path::new(model.as_str()))),
            behavior: self.clone(),
        }))
    }

    fn build_apple(&self) -> Option<Arc<dyn LlmProvider>> {
        let behavior = self.apple.lock().unwrap().clone()?;
        let id = ProviderId::local();
        Some(Arc::new(FakeLlmProvider {
            id,
            made_for_dictation: false,
            behavior,
        }))
    }

    fn test_connection(
        &self,
        _config: &ProviderConfig,
        _secrets: &dyn SecretStore,
        _timeout: Duration,
    ) -> ConnectionVerdict {
        self.verdict.lock().unwrap().clone()
    }
}

#[derive(Clone)]
struct FakeModelRepo {
    catalog: Arc<Mutex<Vec<ModelSpec>>>,
    installed: Arc<Mutex<Vec<InstalledModel>>>,
    pull_gate: Arc<Mutex<Option<Gate>>>,
    pull_started: Arc<Mutex<Option<mpsc::Sender<()>>>>,
    offline: Arc<AtomicBool>,
    /// This many downloads find no network. The one after them does.
    offline_pulls: Arc<AtomicUsize>,
    /// What comes is not the file that was asked for.
    damaged: Arc<AtomicBool>,
    /// Downloads that were begun.
    pulls: Arc<AtomicUsize>,
    /// Between the tries of a download that lost its network.
    retry_delays: Vec<Duration>,
}

impl FakeModelRepo {
    fn with_installed(id: &str) -> Self {
        let spec = sample_model_spec(id);
        let installed = InstalledModel {
            spec: spec.clone(),
            path: PathBuf::from(format!("/fake/{id}.gguf")),
            size_bytes: 1_024,
            sha256: None,
            installed_at: 1_000,
        };
        Self {
            catalog: Arc::new(Mutex::new(vec![spec])),
            installed: Arc::new(Mutex::new(vec![installed])),
            pull_gate: Arc::new(Mutex::new(None)),
            pull_started: Arc::new(Mutex::new(None)),
            offline: Arc::default(),
            offline_pulls: Arc::default(),
            damaged: Arc::default(),
            pulls: Arc::default(),
            retry_delays: vec![Duration::from_millis(20); 3],
        }
    }

    fn empty() -> Self {
        Self {
            catalog: Arc::new(Mutex::new(vec![sample_model_spec("cohere-nano")])),
            installed: Arc::new(Mutex::new(Vec::new())),
            pull_gate: Arc::new(Mutex::new(None)),
            pull_started: Arc::new(Mutex::new(None)),
            offline: Arc::default(),
            offline_pulls: Arc::default(),
            damaged: Arc::default(),
            pulls: Arc::default(),
            retry_delays: vec![Duration::from_millis(20); 3],
        }
    }

    fn add_installed_speech(&self, id: &str) {
        let spec = sample_model_spec(id);
        let item = InstalledModel {
            spec: spec.clone(),
            path: PathBuf::from(format!("/fake/{id}.gguf")),
            size_bytes: 1_024,
            sha256: None,
            installed_at: 1_200,
        };
        self.catalog.lock().unwrap().push(spec);
        self.installed.lock().unwrap().push(item);
    }

    fn add_installed_llm(&self, id: &str, recommended: bool) {
        let mut spec = sample_model_spec(id);
        spec.kind = ModelKind::Llm;
        spec.recommended = recommended;
        let item = InstalledModel {
            spec: spec.clone(),
            path: PathBuf::from(format!("/fake/{id}.gguf")),
            size_bytes: 4_096,
            sha256: None,
            installed_at: 1_500,
        };
        self.catalog.lock().unwrap().push(spec);
        self.installed.lock().unwrap().push(item);
    }
}

impl ModelRepository for FakeModelRepo {
    fn catalog(&self) -> Result<Vec<ModelSpec>> {
        Ok(self.catalog.lock().unwrap().clone())
    }

    fn list_installed(&self) -> Result<Vec<InstalledModel>> {
        Ok(self.installed.lock().unwrap().clone())
    }

    fn find_installed(&self, id: &ModelId) -> Result<Option<InstalledModel>> {
        Ok(self
            .installed
            .lock()
            .unwrap()
            .iter()
            .find(|m| &m.spec.id == id)
            .cloned())
    }

    fn pull_cancellable(
        &self,
        id: &ModelId,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        let spec = self
            .catalog
            .lock()
            .unwrap()
            .iter()
            .find(|s| &s.id == id)
            .cloned()
            .ok_or(InflectError::NoModel)?;
        self.pull_spec(&spec, cancel, on_progress)
    }

    fn pull_spec(
        &self,
        spec: &ModelSpec,
        cancel: &DownloadCancel,
        on_progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<InstalledModel> {
        let before = self.pulls.fetch_add(1, Ordering::SeqCst);
        on_progress(DownloadProgress {
            model_id: spec.id.clone(),
            downloaded_bytes: 0,
            total_bytes: Some(spec.size_bytes),
            phase: DownloadPhase::Downloading,
        });
        if let Some(tx) = self.pull_started.lock().unwrap().take() {
            let _ = tx.send(());
        }
        if let Some(gate) = self.pull_gate.lock().unwrap().clone() {
            gate.wait();
        }
        if cancel.is_cancelled() {
            return Err(InflectError::Network("download cancelled".into()));
        }
        if self.offline.load(Ordering::SeqCst) || before < self.offline_pulls.load(Ordering::SeqCst)
        {
            return Err(InflectError::Network("no network".into()));
        }
        if self.damaged.load(Ordering::SeqCst) {
            on_progress(DownloadProgress {
                model_id: spec.id.clone(),
                downloaded_bytes: spec.size_bytes,
                total_bytes: Some(spec.size_bytes),
                phase: DownloadPhase::Verifying,
            });
            return Err(InflectError::Network("SHA-256 mismatch".into()));
        }
        on_progress(DownloadProgress {
            model_id: spec.id.clone(),
            downloaded_bytes: spec.size_bytes,
            total_bytes: Some(spec.size_bytes),
            phase: DownloadPhase::Completed,
        });
        let item = InstalledModel {
            spec: spec.clone(),
            path: PathBuf::from(format!("/fake/{}.gguf", spec.id)),
            size_bytes: spec.size_bytes,
            sha256: None,
            installed_at: 2_000,
        };
        let mut installed = self.installed.lock().unwrap();
        installed.retain(|m| m.spec.id != spec.id);
        installed.push(item.clone());
        Ok(item)
    }

    fn retry_delays(&self) -> &[Duration] {
        &self.retry_delays
    }

    fn import_local(&self, path: &Path, kind: Option<ModelKind>) -> Result<InstalledModel> {
        let mut spec = sample_model_spec("local-imported");
        spec.kind = kind.unwrap_or(ModelKind::Speech);
        spec.source = ModelSource::LocalFile {
            path: path.to_path_buf(),
        };
        let item = InstalledModel {
            spec,
            path: path.to_path_buf(),
            size_bytes: 1_024,
            sha256: None,
            installed_at: 3_000,
        };
        self.installed.lock().unwrap().push(item.clone());
        Ok(item)
    }

    fn remove(&self, id: &ModelId) -> Result<bool> {
        let mut installed = self.installed.lock().unwrap();
        let before = installed.len();
        installed.retain(|m| &m.spec.id != id);
        Ok(installed.len() != before)
    }

    fn disk_usage(&self) -> Result<DiskUsage> {
        let managed_bytes = self
            .installed
            .lock()
            .unwrap()
            .iter()
            .map(|m| m.size_bytes)
            .sum();
        Ok(DiskUsage {
            managed_bytes,
            partial_bytes: 0,
            external_bytes: 0,
            models_dir_bytes: managed_bytes,
            total_bytes: managed_bytes,
        })
    }

    fn lookup_huggingface(&self, _url_or_ref: &str) -> Result<HuggingFaceRepo> {
        let candidate = HuggingFaceCandidate {
            repo: "example/tiny-whisper-gguf".to_owned(),
            revision: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            filename: "tiny.gguf".to_owned(),
            size_bytes: 2_048,
            sha256: None,
            download_url: "https://huggingface.co/example/tiny-whisper-gguf/resolve/main/tiny.gguf"
                .to_owned(),
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
        };
        Ok(HuggingFaceRepo {
            repo: candidate.repo.clone(),
            pinned_revision: candidate.revision.clone(),
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            pipeline_tag: Some("automatic-speech-recognition".to_owned()),
            library_name: Some("gguf".to_owned()),
            candidates: vec![candidate.clone()],
            selected: Some(candidate),
        })
    }

    fn search_huggingface(
        &self,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<HuggingFaceSearchResult>> {
        Ok(vec![HuggingFaceSearchResult {
            repo: "example/tiny-whisper-gguf".to_owned(),
            downloads: 1_000,
            likes: 10,
            pipeline_tag: Some("automatic-speech-recognition".to_owned()),
            license: Some("MIT".to_owned()),
            gated: false,
        }])
    }

    fn inspect_huggingface(&self, _candidate: &HuggingFaceCandidate) -> Result<GgufInspection> {
        Ok(GgufInspection {
            version: 3,
            tensor_count: 10,
            kv_count: 4,
            kv_read: 4,
            truncated: false,
            architecture: Some("whisper".to_owned()),
            name: Some("Tiny Whisper".to_owned()),
            general_type: Some("model".to_owned()),
            file_type: None,
            license: Some("MIT".to_owned()),
            languages: vec!["en".to_owned()],
            word_timestamps: Some(true),
            streaming: Some(false),
            kind: ClassificationKind::Speech,
            reason: "fake whisper inspection".to_owned(),
        })
    }
}

#[derive(Debug, Clone)]
enum ObservedEvent {
    Status(EngineStatus),
    Level(AudioLevel),
    Partial(String),
    Finished(HistoryEntry),
    Saved(HistoryEntry),
    Unsaved(HistoryEntry),
    Download(DownloadProgress),
    Error(InflectError),
    Style(StyleChoice),
    Learned(LearnedWord),
    TalkStarted,
    Talk(String),
    Escape,
}

struct RecordingObserver {
    events: Mutex<Vec<ObservedEvent>>,
    notify: Condvar,
    shows_live_text: AtomicBool,
}

impl RecordingObserver {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::new(Vec::new()),
            notify: Condvar::new(),
            shows_live_text: AtomicBool::new(false),
        })
    }

    fn push(&self, ev: ObservedEvent) {
        self.events.lock().unwrap().push(ev);
        self.notify.notify_all();
    }

    fn wait_for<F>(&self, timeout: Duration, mut pred: F) -> bool
    where
        F: FnMut(&[ObservedEvent]) -> bool,
    {
        let deadline = Instant::now() + timeout;
        let mut events = self.events.lock().unwrap();
        loop {
            if pred(&events) {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (guard, _) = self.notify.wait_timeout(events, deadline - now).unwrap();
            events = guard;
        }
    }
}

impl EngineObserver for RecordingObserver {
    fn on_status_changed(&self, status: EngineStatus) {
        self.push(ObservedEvent::Status(status));
    }

    fn on_audio_level(&self, level: AudioLevel) {
        self.push(ObservedEvent::Level(level));
    }

    fn on_partial_text(&self, text: String) {
        self.push(ObservedEvent::Partial(text));
    }

    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.push(ObservedEvent::Finished(entry));
    }

    fn on_dictation_saved(&self, entry: HistoryEntry) {
        self.push(ObservedEvent::Saved(entry));
    }

    fn on_dictation_unsaved(&self, entry: HistoryEntry) {
        self.push(ObservedEvent::Unsaved(entry));
    }

    fn on_word_learned(&self, word: LearnedWord) {
        self.push(ObservedEvent::Learned(word));
    }

    fn on_talk_started(&self) {
        self.push(ObservedEvent::TalkStarted);
    }

    fn on_talk(&self, words: String) {
        self.push(ObservedEvent::Talk(words));
    }

    fn on_escape(&self) {
        self.push(ObservedEvent::Escape);
    }

    fn on_download_progress(&self, progress: DownloadProgress) {
        self.push(ObservedEvent::Download(progress));
    }

    fn on_error(&self, error: InflectError) {
        self.push(ObservedEvent::Error(error));
    }

    fn shows_live_text(&self) -> bool {
        self.shows_live_text.load(Ordering::SeqCst)
    }

    fn on_style_chosen(&self, choice: StyleChoice) {
        self.push(ObservedEvent::Style(choice));
    }
}

struct Rig {
    paths: DataPaths,
    engine: Engine,
    audio: FakeAudioControl,
    stt: FakeSttControl,
    hotkey: FakeHotkeyControl,
    injector: FakeInjectorControl,
    permissions: FakePermissions,
    front_app: FakeFrontApp,
    secrets: FakeSecretStore,
    llm: FakeLlmBehavior,
    models: FakeModelRepo,
    memory: FakeMemory,
    observer: Arc<RecordingObserver>,
}

type OnPressure = Box<dyn Fn(MemoryPressure) + Send + Sync>;

/// A computer with a set amount of memory, which says when it is short.
#[derive(Clone, Default)]
struct FakeMemory {
    gigabytes: Option<u64>,
    on_pressure: Arc<Mutex<Option<OnPressure>>>,
}

impl FakeMemory {
    fn of(gigabytes: u64) -> Self {
        Self {
            gigabytes: Some(gigabytes),
            ..Self::default()
        }
    }

    fn says(&self, pressure: MemoryPressure) {
        self.on_pressure.lock().unwrap().as_ref().unwrap()(pressure);
    }
}

impl ComputerMemory for FakeMemory {
    fn total_bytes(&self) -> Option<u64> {
        self.gigabytes.map(|gb| gb << 30)
    }

    fn watch(&self, changed: OnPressure) -> Option<Box<dyn Send>> {
        *self.on_pressure.lock().unwrap() = Some(changed);
        None
    }
}

impl Rig {
    fn new(label: &str, transcript: &str) -> Self {
        Self::with_models(
            label,
            transcript,
            FakeModelRepo::with_installed("cohere-nano"),
            true,
        )
    }

    /// An engine on a data folder the test has already written to.
    fn at(paths: DataPaths, transcript: &str) -> Self {
        Self::build(
            paths,
            transcript,
            FakeModelRepo::with_installed("cohere-nano"),
            true,
            LogMode::Disabled,
        )
    }

    /// An engine that writes its log, as the app's does.
    fn logged(label: &str, transcript: &str) -> Self {
        Self::build(
            temp_paths(label),
            transcript,
            FakeModelRepo::with_installed("cohere-nano"),
            true,
            LogMode::File,
        )
    }

    fn log(&self) -> String {
        fs::read_to_string(self.paths.log_path()).unwrap_or_default()
    }

    fn with_models(
        label: &str,
        transcript: &str,
        models: FakeModelRepo,
        select_default: bool,
    ) -> Self {
        Self::build(
            temp_paths(label),
            transcript,
            models,
            select_default,
            LogMode::Disabled,
        )
    }

    fn build(
        paths: DataPaths,
        transcript: &str,
        models: FakeModelRepo,
        select_default: bool,
        log_mode: LogMode,
    ) -> Self {
        let memory = FakeMemory::default();
        Self::on_a_computer_with(memory, paths, transcript, models, select_default, log_mode)
    }

    fn on_a_computer_with(
        memory: FakeMemory,
        paths: DataPaths,
        transcript: &str,
        models: FakeModelRepo,
        select_default: bool,
        log_mode: LogMode,
    ) -> Self {
        let audio = FakeAudioControl::new();
        let stt = FakeSttControl::new(transcript);
        let hotkey = FakeHotkeyControl::new();
        let injector = FakeInjectorControl::new();
        let permissions = FakePermissions::granted_all();
        let front_app = FakeFrontApp::normal();
        let secrets = FakeSecretStore::default();
        // An edit the acceptance check lets through, and one the rules alone would not make.
        let llm = FakeLlmBehavior::immediate("A single session.");
        let observer = RecordingObserver::new();

        let adapters = EngineAdapters {
            audio: audio.build(),
            stt: stt.build(),
            hotkey: hotkey.build(),
            injector: injector.build(),
            permissions: Box::new(permissions.clone()),
            front_app: Box::new(front_app.clone()),
            secrets: Box::new(secrets.clone()),
            llm_factory: Arc::new(llm.clone()),
            models: Arc::new(models.clone()),
            memory: Box::new(memory.clone()),
        };

        let engine = Engine::with_adapters_and_log_mode(paths.clone(), adapters, log_mode)
            .expect("create engine");
        if select_default {
            engine
                .select_model(&ModelId::new("cohere-nano"))
                .expect("select default model");
        }
        engine.set_observer(Some(observer.clone()));
        engine.start().expect("start engine");

        Self {
            paths,
            engine,
            audio,
            stt,
            hotkey,
            injector,
            permissions,
            front_app,
            secrets,
            llm,
            models,
            memory,
            observer,
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.engine.shutdown();
        let _ = fs::remove_dir_all(self.paths.root());
    }
}

#[test]
fn full_hold_dictation_delivers_text_streams_partials_trims_silence_and_records_timings() {
    let rig = Rig::new("hold-happy", "um hello world");
    rig.stt.show("hello...");
    // Leading silence, real speech, trailing silence.
    rig.audio.push_chunk(silence_samples(8_000));
    rig.audio.push_chunk(speech_samples(4_800));
    rig.audio.push_chunk(silence_samples(8_000));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Level(l) if l.peak > 0.0))
            && evs
                .iter()
                .any(|e| matches!(e, ObservedEvent::Partial(t) if t == "hello..."))
    }));

    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Finished(h) if h.final_text == "Hello world"))
    }));

    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Hello world"]
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1);
    let entry = &history[0];
    assert_eq!(entry.raw_text, "um hello world");
    assert_eq!(entry.final_text, "Hello world");
    assert_eq!(entry.status, HistoryStatus::Delivered);
    assert!(
        !entry.sensitive,
        "the words of an ordinary field are kept out of the menu"
    );
    assert_eq!(entry.app.as_ref().unwrap().app_name, "Notes");
    let t = entry.timings;
    assert!(t.key_down_to_first_sample_ms.is_some_and(|ms| ms < 5_000));
    assert_eq!(t.stt_ms, Some(25));
    assert!(t.polish_ms.is_some() && t.deliver_ms.is_some());
    assert!(t.release_to_insert_ms.is_some_and(|ms| ms < 5_000));

    // Silence outside the speech + padding should have been trimmed before STT.
    let fed = *rig.stt.fed_sample_counts.lock().unwrap().last().unwrap();
    assert!(
        (4_800..20_800).contains(&fed),
        "expected leading/trailing silence trimmed, got {fed} samples"
    );
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
}

#[test]
fn live_text_reaches_observers_while_speaking_and_never_becomes_the_delivered_text() {
    // The default mode has no rewrite, so nothing but the live text consumes a preview.
    let rig = Rig::new("live-preview", "send the notes before lunch");
    rig.audio.push_chunk(speech_samples(4_800));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));

    for (text, settled) in [
        ("send the", false),
        ("send the notes", false),
        ("send the notes before", true),
    ] {
        if settled {
            rig.stt.settle(text);
        } else {
            rig.stt.show(text);
        }
        assert!(
            rig.observer.wait_for(Duration::from_secs(2), |evs| {
                evs.iter()
                    .any(|e| matches!(e, ObservedEvent::Partial(t) if t == text))
            }),
            "live text {text:?} must reach the bar while the key is held"
        );
    }

    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Send the notes before lunch"]
    );
    let events = rig.observer.events.lock().unwrap();
    let partials: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            ObservedEvent::Partial(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        partials,
        ["send the", "send the notes", "send the notes before"],
        "each change is shown once, in order"
    );
    let released = events
        .iter()
        .position(|e| matches!(e, ObservedEvent::Status(EngineStatus::Transcribing)))
        .expect("the release was observed");
    assert!(
        events[released..]
            .iter()
            .all(|e| !matches!(e, ObservedEvent::Partial(_))),
        "no live text after the release"
    );
}

#[test]
fn model_without_native_streaming_receives_audio_while_the_key_is_held() {
    let rig = Rig::new("stream-every-model", "hello world");
    rig.stt.streaming.store(false, Ordering::SeqCst);
    rig.audio.push_chunk(speech_samples(4_800));

    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    let deadline = Instant::now() + Duration::from_secs(2);
    while rig.stt.live_fed_samples.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        rig.stt.live_fed_samples.load(Ordering::SeqCst) > 0,
        "the recognizer received no audio before the key was released"
    );

    rig.hotkey.emit(HotkeyEventKind::Up, 400);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    // Audio already at the recognizer is not sent again at release.
    assert_eq!(
        rig.stt.fed_sample_counts.lock().unwrap().as_slice(),
        [rig.stt.live_fed_samples.load(Ordering::SeqCst)]
    );
}

#[test]
fn words_spoken_softly_reach_the_recognizer() {
    let rig = Rig::new("soft-voice", "bring the ladder back");
    // An ordinary voice that drops by 30 dB, and after a pause goes on as softly.
    for (count, amplitude) in [(8_000, 0.1), (4_800, 0.003), (24_000, 0.0), (4_800, 0.003)] {
        rig.audio.push_chunk(voice(count, amplitude));
    }
    rig.audio.push_chunk(silence_samples(8_000));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    wait_until("all sound read", || {
        rig.audio.chunks.lock().unwrap().is_empty()
    });
    rig.hotkey.emit(HotkeyEventKind::Up, 2_100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    let fed = *rig.stt.fed_sample_counts.lock().unwrap().last().unwrap();
    assert!(
        fed >= 8_000 + 4_800 + 4_800,
        "only {fed} samples were heard"
    );
}

#[test]
fn the_bar_shows_a_soft_voice_and_not_the_room() {
    let soft = AudioLevel {
        rms: 0.002,
        peak: 0.004,
    };
    let shown = |label: &str, sound: Vec<f32>| {
        let rig = Rig::new(label, "soft");
        *rig.audio.level.lock().unwrap() = soft;
        rig.audio.push_chunk(sound);
        rig.hotkey.emit(HotkeyEventKind::Down, 100);
        assert!(wait_count(&rig, 1, is_level));
        let events = rig.observer.events.lock().unwrap();
        events.iter().find_map(|e| match e {
            ObservedEvent::Level(level) => Some(level.rms),
            _ => None,
        })
    };
    let talking = [
        voice(3_200, 0.003),
        silence_samples(1_600),
        voice(1_600, 0.003),
    ]
    .concat();
    assert_eq!(
        shown("level-soft", talking),
        Some(soft.shown_while_talking().rms)
    );
    assert_eq!(shown("level-room", silence_samples(6_400)), Some(soft.rms));
}

/// Holds the key through `before`, lets go, and goes on sending `after` in pieces of 10 ms at
/// speaking pace, `late` after the release. Returns how many samples the recognizer heard, and how long after the release
/// the microphone closed.
fn release_into(
    label: &str,
    before: Vec<f32>,
    after: Vec<f32>,
    late: Duration,
) -> (usize, Duration) {
    let rig = Rig::new(label, "the whole sentence");
    rig.audio.push_chunk(before);
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    wait_until("all sound read", || {
        rig.audio.chunks.lock().unwrap().is_empty()
    });
    let released = Instant::now();
    rig.hotkey.emit(HotkeyEventKind::Up, 2_100);
    std::thread::sleep(late);
    for (n, piece) in after.chunks(160).enumerate() {
        rig.audio.push_chunk(piece.to_vec());
        while released.elapsed() < late + Duration::from_millis(10 * (n as u64 + 1)) {
            std::thread::sleep(Duration::from_millis(1));
        }
        if rig.audio.stop_count.load(Ordering::SeqCst) > 0 {
            break;
        }
    }
    wait_until("the microphone closed", || {
        rig.audio.stop_count.load(Ordering::SeqCst) > 0
    });
    let open = released.elapsed();
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    let fed = *rig.stt.fed_sample_counts.lock().unwrap().last().unwrap();
    (fed, open)
}

#[test]
fn a_word_under_way_at_the_release_is_heard_to_its_end() {
    let before = [silence_samples(3_200), voice(8_000, 0.1)].concat();
    let after = [voice(2_400, 0.1), silence_samples(16_000)].concat();
    let (fed, _) = release_into("tail-word", before, after, Duration::ZERO);
    assert!(fed >= 8_000 + 2_400, "only {fed} samples were heard");
}

#[test]
fn the_microphone_closes_soon_after_the_release_even_when_the_talking_goes_on() {
    let before = [silence_samples(3_200), voice(8_000, 0.1)].concat();
    let on = voice(32_000, 0.1);
    let (_, open) = release_into("tail-limit", before, on, Duration::ZERO);
    assert!(open < Duration::from_millis(900), "open for {open:?}");
}

#[test]
fn the_microphone_closes_at_the_release_when_the_talking_was_over() {
    let before = [voice(8_000, 0.1), silence_samples(3_200)].concat();
    let after = voice(16_000, 0.1);
    let (fed, _) = release_into("no-tail", before, after, Duration::from_millis(40));
    assert!(fed <= 8_000 + 3_200, "{fed} samples: it stayed open");
}

#[test]
fn a_breath_at_the_release_does_not_keep_the_microphone_open() {
    let mut noise = 1u32;
    let mut hiss = |count: usize, peak: f32| -> Vec<f32> {
        (0..count)
            .map(|_| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (noise as f32 / u32::MAX as f32 - 0.5) * 2.0 * peak
            })
            .collect()
    };
    let before = [hiss(3_200, 0.000_1), voice(8_000, 0.1), hiss(3_200, 0.001)].concat();
    let later = hiss(16_000, 0.001);
    let heard_before = before.len();
    let late = Duration::from_millis(40);
    let (fed, _) = release_into("breath", before, later, late);
    // A busy machine can let a few pieces in before it handles the release. The tail is 4,800.
    assert!(fed < heard_before + 2_400, "{fed} samples: it stayed open");
}

#[test]
fn release_before_any_audio_discards_without_transcribing() {
    let rig = Rig::new("no-audio", "should not transcribe");
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| {
            matches!(
                e,
                ObservedEvent::Status(EngineStatus::Recording {
                    trigger: RecordingTrigger::Hold
                })
            )
        })
    }));

    rig.hotkey.emit(HotkeyEventKind::Up, 120);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.last()
            .is_some_and(|e| matches!(e, ObservedEvent::Status(EngineStatus::Ready)))
    }));

    assert!(rig.injector.pasted.lock().unwrap().is_empty());
    assert!(rig.stt.fed_sample_counts.lock().unwrap().is_empty());
    assert!(rig.engine.history().unwrap().is_empty());
}

fn count(rig: &Rig, pred: impl Fn(&ObservedEvent) -> bool) -> usize {
    rig.observer
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| pred(e))
        .count()
}

/// Waits until `n` observed events match `pred`.
fn wait_count(rig: &Rig, n: usize, pred: impl Fn(&ObservedEvent) -> bool) -> bool {
    // Only a failing test waits this long. A busy machine needs more than 3 seconds now and then.
    rig.observer.wait_for(Duration::from_secs(30), |evs| {
        evs.iter().filter(|e| pred(e)).count() >= n
    })
}

fn is_level(e: &ObservedEvent) -> bool {
    matches!(e, ObservedEvent::Level(_))
}

/// Presses the key and says `audio`, which is heard before this returns.
fn press(rig: &Rig, audio: Vec<f32>) {
    let levels = count(rig, is_level);
    rig.audio.push_chunk(audio);
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(wait_count(rig, levels + 1, is_level));
}

fn is_partial(e: &ObservedEvent) -> bool {
    matches!(e, ObservedEvent::Partial(_))
}

fn is_saved(e: &ObservedEvent) -> bool {
    matches!(e, ObservedEvent::Saved(_))
}

fn saved_cancelled(rig: &Rig, final_text: &str) -> bool {
    wait_count(rig, 1, |e| {
        matches!(e, ObservedEvent::Saved(h)
            if h.status == HistoryStatus::Cancelled && h.final_text == final_text)
    })
}

/// Holds the key while `audio` is captured, then releases it and waits for the delivery.
fn dictate(rig: &Rig, audio: Vec<f32>, delivered: &str) {
    press(rig, audio);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(
        wait_count(rig, 1, |e| {
            matches!(e, ObservedEvent::Finished(h) if h.final_text == delivered)
        }),
        "expected {delivered:?} to be delivered"
    );
}

fn use_remote_rewrite(rig: &Rig) {
    rig.engine
        .create_provider(ProviderConfig {
            id: ProviderId::new("fake"),
            name: "Fake".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: "http://127.0.0.1:1234/v1".to_owned(),
                model: "test".to_owned(),
                key: None,
            },
        })
        .unwrap();
    rig.engine
        .create_mode(Mode {
            id: ModeId::new("llm-mode"),
            name: "LLM".to_owned(),
            kind: ModeKind::Professional,
            polish: PolishBackend::Llm(ProviderId::new("fake")),
        })
        .unwrap();
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::new("llm-mode");
    rig.engine.update_settings(settings).unwrap();
}

#[test]
fn cancel_while_recording_keeps_the_words_and_the_next_dictation_never_waits_for_them() {
    let rig = Rig::new("cancel-recording-keeps", "unheard");
    rig.stt.show("hearing");
    rig.stt.say(0.3, "um send the draft");
    rig.stt.say(0.4, "um hello again");
    // The cancelled audio is held in the recognizer until the test lets it go.
    rig.stt.turns.hold();

    rig.audio.push_chunk(voice(3_200, 0.3));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(wait_count(&rig, 1, is_partial));
    rig.engine.cancel_dictation().unwrap();
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
    // With nothing else to do, the recognizer takes the cancelled audio.
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    // The next dictation takes the recognizer back at key-down. Its live text comes while the
    // cancelled audio is still held, so it waits for nothing.
    rig.audio.push_chunk(voice(4_800, 0.4));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(rig.stt.turns.wait_until(|t| t.interrupted == 1));
    assert!(wait_count(&rig, 2, is_partial));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Finished(h) if h.final_text == "Hello again")
    }));

    // Idle again, the cancelled audio goes back to the recognizer, and is kept.
    assert!(rig.stt.turns.wait_until(|t| t.passes == 2));
    rig.stt.turns.let_go();
    assert!(saved_cancelled(&rig, "Send the draft"));
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Hello again"]
    );
    assert!(rig.injector.clipboard.lock().unwrap().is_none());
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 2);
    let cancelled = history
        .iter()
        .find(|e| e.status == HistoryStatus::Cancelled)
        .expect("the cancelled dictation is in History");
    assert_eq!(cancelled.raw_text, "um send the draft");
    assert_eq!(cancelled.final_text, "Send the draft");
    assert!(cancelled.audio_ms > 0);
    assert_eq!(cancelled.timings.release_to_insert_ms, None);
    assert_eq!(count(&rig, is_saved), 1);
}

#[test]
fn escape_while_a_model_that_does_not_stream_transcribes_frees_it_at_once() {
    let rig = Rig::new("escape-batch-frees", "unheard");
    rig.stt.streams.store(false, Ordering::SeqCst);
    rig.stt.streaming.store(false, Ordering::SeqCst);
    rig.stt.say(0.3, "um the long note");
    rig.stt.turns.hold();

    press(&rig, voice(3_200, 0.3));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));
    rig.hotkey.emit(HotkeyEventKind::Cancel, now_ms());
    assert!(
        rig.stt.turns.wait_until(|t| t.interrupted == 1),
        "Escape left the pass on the whole recording running"
    );
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
    rig.stt.turns.let_go();
    rig.engine.shutdown().unwrap();
}

#[test]
fn cancel_while_a_model_that_does_not_stream_transcribes_frees_it_at_once() {
    let rig = Rig::new("cancel-batch-frees", "unheard");
    rig.stt.streams.store(false, Ordering::SeqCst);
    rig.stt.streaming.store(false, Ordering::SeqCst);
    rig.stt.say(0.3, "um the long note");
    rig.stt.say(0.4, "um the short note");
    rig.stt.turns.hold();

    press(&rig, voice(3_200, 0.3));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    // Whisper reads the whole recording after release. The cancel ends that pass.
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.interrupted == 1));
    assert_eq!(rig.engine.status(), EngineStatus::Ready);

    // Idle, the cancelled recording goes back for History, and the next key press takes the
    // recognizer from it.
    assert!(rig.stt.turns.wait_until(|t| t.passes == 2));
    rig.audio.push_chunk(voice(3_200, 0.4));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(rig.stt.turns.wait_until(|t| t.interrupted == 2));
    assert!(wait_count(&rig, 2, is_level));
    rig.stt.turns.let_go();
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Finished(h) if h.final_text == "The short note")
    }));
    assert!(saved_cancelled(&rig, "The long note"));
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["The short note"]
    );
}

#[test]
fn a_key_press_while_a_cancelled_dictation_finishes_its_stream_is_not_held_up() {
    let rig = Rig::new("cancel-finish-key", "um late words");
    let finish_gate = Gate::closed();
    let (started_tx, started_rx) = mpsc::channel();
    *rig.stt.finish_gate.lock().unwrap() = Some(finish_gate.clone());
    *rig.stt.finish_started.lock().unwrap() = Some(started_tx);
    press(&rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("the stream is finishing");
    rig.engine.cancel_dictation().unwrap();

    // The recognizer is still finishing the cancelled stream when the key goes down again.
    let levels = count(&rig, is_level);
    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    let heard = wait_count(&rig, levels + 1, is_level);
    finish_gate.open();
    assert!(
        heard,
        "the key did nothing while the cancelled stream finished"
    );
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert!(saved_cancelled(&rig, "Late words"));
}

/// Records cancelled while the model loads, which keeps each one waiting.
fn cancel_while_loading(rig: &Rig, recordings: &[(f32, usize)]) {
    for (amplitude, samples) in recordings {
        rig.audio.push_chunk(voice(*samples, *amplitude));
        let levels = count(rig, is_level);
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(rig, levels + 1, is_level));
        rig.engine.cancel_dictation().unwrap();
    }
}

fn saved_texts(rig: &Rig) -> Vec<String> {
    let mut texts: Vec<_> = rig
        .engine
        .history()
        .unwrap()
        .into_iter()
        .map(|e| e.final_text)
        .collect();
    texts.sort();
    texts
}

#[test]
fn cancelled_audio_waiting_for_the_recognizer_is_bounded_and_the_oldest_goes_first() {
    let rig = Rig::logged("kept-bound-count", "unheard");
    let load_gate = Gate::closed();
    *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
    rig.stt.unload_models_for_test(&rig.engine);
    let recordings: Vec<_> = (0..10)
        .map(|i| {
            let amplitude = 0.2 + 0.05 * i as f32;
            rig.stt.say(amplitude, &format!("um note {i}"));
            (amplitude, 3_200)
        })
        .collect();
    cancel_while_loading(&rig, &recordings);

    load_gate.open();
    assert!(wait_count(&rig, 8, is_saved));
    let expected: Vec<_> = (2..10).map(|i| format!("Note {i}")).collect();
    assert_eq!(saved_texts(&rig), expected);
    rig.engine.shutdown().unwrap();
    let log = rig.log();
    assert_eq!(
        log.matches("event=history.kept_audio_dropped").count(),
        2,
        "{log}"
    );
    assert!(log.contains("reason=queue_full"));
    assert!(!log.contains("note 0") && !log.contains("note 1"));
}

#[test]
fn cancelled_audio_waiting_for_the_recognizer_is_bounded_in_minutes() {
    let rig = Rig::logged("kept-bound-minutes", "unheard");
    let load_gate = Gate::closed();
    *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
    rig.stt.unload_models_for_test(&rig.engine);
    rig.stt.say(0.3, "um the first long one");
    rig.stt.say(0.4, "um the second long one");
    // Two recordings of two minutes and forty seconds each: five minutes and twenty seconds.
    let long = 160 * 16_000;
    cancel_while_loading(&rig, &[(0.3, long), (0.4, long)]);

    load_gate.open();
    assert!(wait_count(&rig, 1, is_saved));
    assert_eq!(saved_texts(&rig), ["The second long one"]);
    rig.engine.shutdown().unwrap();
    assert_eq!(rig.log().matches("reason=queue_full").count(), 1);
}

#[test]
fn a_kept_entry_names_the_model_that_transcribed_it() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_speech("whisper-small");
    let rig = Rig::with_models("kept-model-name", "unheard", models, true);
    rig.stt.say(0.3, "um the kept words");
    rig.stt.say(0.4, "um the next words");
    let load_gate = Gate::closed();
    *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
    rig.stt.unload_models_for_test(&rig.engine);
    cancel_while_loading(&rig, &[(0.3, 3_200)]);

    // The user picks another model while the first is still loading.
    let mut settings = rig.engine.settings();
    settings.speech_model = Some(ModelId::new("whisper-small"));
    rig.engine.update_settings(settings).unwrap();
    load_gate.open();
    assert!(saved_cancelled(&rig, "The kept words"));
    let kept = rig.engine.history().unwrap();
    let ran_on = rig.stt.pass_paths.lock().unwrap().clone();
    assert_eq!(ran_on.len(), 1);
    let named = format!("/fake/{}.gguf", kept[0].model);
    assert_eq!(ran_on[0], PathBuf::from(named));

    dictate(&rig, voice(3_200, 0.4), "The next words");
    let next = &rig.engine.history().unwrap()[0];
    assert_eq!(next.model.as_str(), "whisper-small");
}

#[test]
fn cancelled_audio_waiting_when_the_model_is_switched_is_heard_by_the_new_one() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_speech("whisper-small");
    let rig = Rig::with_models("kept-model-switch", "unheard", models, true);
    rig.stt.say(0.3, "um the kept words");
    // The pass on the cancelled audio does not end on its own.
    rig.stt.turns.hold();
    press(&rig, voice(3_200, 0.3));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    // The user picks another model while the engine is idle.
    let mut settings = rig.engine.settings();
    settings.speech_model = Some(ModelId::new("whisper-small"));
    rig.engine.update_settings(settings).unwrap();
    assert!(
        rig.stt.turns.wait_until(|t| t.interrupted == 1),
        "the pass kept the old model's recognizer"
    );
    rig.stt.turns.let_go();

    assert!(
        saved_cancelled(&rig, "The kept words"),
        "the audio was left waiting"
    );
    let kept = rig.engine.history().unwrap();
    assert_eq!(kept[0].model.as_str(), "whisper-small");
    assert_eq!(
        rig.stt.pass_paths.lock().unwrap().last(),
        Some(&PathBuf::from("/fake/whisper-small.gguf"))
    );
}

#[test]
fn cancelled_audio_waits_through_a_failed_model_load_for_the_next_one() {
    let rig = Rig::logged("kept-load-fails", "unheard");
    rig.stt.say(0.3, "um words with no model");
    let load_gate = Gate::closed();
    *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
    rig.stt.unload_models_for_test(&rig.engine);
    cancel_while_loading(&rig, &[(0.3, 3_200)]);
    *rig.stt.load_error.lock().unwrap() = Some(InflectError::Stt("model broken".to_owned()));
    load_gate.open();
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Error(_)
    )));
    // The engine tries the load once more on its own, and not again after that.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(rig.stt.load_attempts.load(Ordering::SeqCst), 2);
    assert_eq!(rig.stt.load_count.load(Ordering::SeqCst), 0);
    assert_eq!(count(&rig, |e| matches!(e, ObservedEvent::Error(_))), 1);

    // The next dictation loads the model, and the cancelled audio is kept after it.
    *rig.stt.load_error.lock().unwrap() = None;
    rig.stt.say(0.4, "um words after");
    dictate(&rig, voice(3_200, 0.4), "Words after");
    assert!(
        saved_cancelled(&rig, "Words with no model"),
        "the cancelled audio was given up"
    );
    assert_eq!(saved_texts(&rig), ["Words after", "Words with no model"]);
    rig.engine.shutdown().unwrap();
    let log = rig.log();
    assert!(!log.contains("event=history.kept_audio_dropped"), "{log}");
    assert!(!log.contains("words with no model"));
}

// A dictation that fails keeps its recording. Failure modes covered:
// 1. The helper times out, dies or answers with an error at the end: the words are gone.
// 2. The saved words are pasted later, into whatever is focused then.
// 3. A load fails, or the microphone goes away, and what was said is gone.
// 4. The helper dies while the key is held, and the rest of the sentence is not recorded.
// 5. A recording that always fails is tried for ever, or holds up the next dictation.
// 6. The message shows the helper's own words.

fn saved_unpasted(rig: &Rig, final_text: &str) -> bool {
    wait_count(rig, 1, |e| {
        matches!(e, ObservedEvent::Saved(h) if h.final_text == final_text
            && h.status == HistoryStatus::NotPasted(NotPastedReason::DeliveryFailed))
    })
}

fn errors(rig: &Rig) -> Vec<InflectError> {
    let events = rig.observer.events.lock().unwrap();
    events
        .iter()
        .filter_map(|e| match e {
            ObservedEvent::Error(error) => Some(error.clone()),
            _ => None,
        })
        .collect()
}

fn wait_error(rig: &Rig) -> InflectError {
    assert!(
        wait_count(rig, 1, |e| matches!(e, ObservedEvent::Error(_))),
        "no error was shown"
    );
    errors(rig).remove(0)
}

fn nothing_was_pasted_or_copied(rig: &Rig) -> bool {
    rig.injector.pasted.lock().unwrap().is_empty()
        && rig.injector.clipboard.lock().unwrap().is_none()
}

/// Holds the key while `audio` is captured and releases it.
fn speak(rig: &Rig, audio: Vec<f32>) {
    press(rig, audio);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
}

#[test]
fn a_helper_that_fails_at_the_end_loses_no_words_and_pastes_none_later() {
    for (streams, survives) in [(true, false), (true, true), (false, false)] {
        let rig = Rig::logged("fails-at-end", "unheard");
        rig.stt.streams.store(streams, Ordering::SeqCst);
        rig.stt.streaming.store(streams, Ordering::SeqCst);
        rig.stt.survives.store(survives, Ordering::SeqCst);
        rig.stt.say(0.3, "um call the bank");
        rig.stt.say(0.4, "um the next one");
        rig.stt.failing_passes.store(1, Ordering::SeqCst);

        speak(&rig, voice(3_200, 0.3));
        assert_eq!(
            wait_error(&rig),
            InflectError::Stt(copy::DICTATION_KEPT.to_owned())
        );
        assert!(
            saved_unpasted(&rig, "Call the bank"),
            "streams {streams}, survives {survives}: the words were lost"
        );
        assert!(nothing_was_pasted_or_copied(&rig));

        dictate(&rig, voice(3_200, 0.4), "The next one");
        assert_eq!(
            rig.injector.pasted.lock().unwrap().as_slice(),
            ["The next one"]
        );
        assert_eq!(errors(&rig).len(), 1);
        rig.engine.shutdown().unwrap();
        // The log has the reason, and none of the words.
        let log = rig.log();
        assert!(log.contains("timed out after 30000 ms"), "{log}");
        assert!(!log.contains("call the bank"));
    }
}

#[test]
fn words_said_while_the_model_did_not_load_are_saved_once_it_does() {
    // Released before the load ended, and still held.
    for released in [true, false] {
        let rig = Rig::new("load-fails-once", "unheard");
        rig.stt.say(0.3, "um remember the milk");
        let load_gate = Gate::closed();
        *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
        rig.stt.unload_models_for_test(&rig.engine);
        rig.stt.failing_loads.store(1, Ordering::SeqCst);

        rig.audio.push_chunk(voice(3_200, 0.3));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, 1, is_level));
        if released {
            rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
            assert!(wait_count(&rig, 1, |e| matches!(
                e,
                ObservedEvent::Status(EngineStatus::Transcribing)
            )));
        }
        load_gate.open();
        assert_eq!(
            wait_error(&rig),
            InflectError::Stt(copy::SPEECH_MODEL_NOT_LOADED_KEPT.to_owned())
        );
        assert!(saved_unpasted(&rig, "Remember the milk"), "{released}");
        assert!(nothing_was_pasted_or_copied(&rig));
        assert_eq!(errors(&rig).len(), 1);
    }
}

// A model that is there but does not load. Failure modes covered:
// 1. Nobody is told, so nothing offers to get the file again.
// 2. It counts as broken after it loaded, or after another model was picked.
// 3. A try to load it reports before the load ended, or shows its error twice.
#[test]
fn a_model_that_did_not_load_is_known_until_a_try_loads_it() {
    let rig = Rig::new("model-broken", "unheard");
    assert!(!rig.engine.speech_model_failed_to_load());
    rig.stt.unload_models_for_test(&rig.engine);
    rig.stt.failing_loads.store(2, Ordering::SeqCst);
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    wait_error(&rig);
    assert!(rig.engine.speech_model_failed_to_load());

    assert!(rig.engine.load_speech_model().is_err());
    assert!(rig.engine.speech_model_failed_to_load());
    assert_eq!(errors(&rig).len(), 1);

    rig.engine.load_speech_model().unwrap();
    assert!(rig.engine.is_model_loaded());
    assert!(!rig.engine.speech_model_failed_to_load());
    // One that is loaded is not loaded again.
    let loads = rig.stt.load_attempts.load(Ordering::SeqCst);
    rig.engine.load_speech_model().unwrap();
    assert_eq!(rig.stt.load_attempts.load(Ordering::SeqCst), loads);
}

#[test]
fn another_model_is_not_blamed_for_one_that_did_not_load() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_speech("whisper-small");
    let rig = Rig::with_models("model-broken-other", "unheard", models, true);
    rig.stt.failing_loads.store(1, Ordering::SeqCst);
    assert!(rig.engine.load_speech_model().is_err());
    assert!(rig.engine.speech_model_failed_to_load());
    let mut settings = rig.engine.settings();
    settings.speech_model = Some(ModelId::new("whisper-small"));
    rig.engine.update_settings(settings).unwrap();
    assert!(!rig.engine.speech_model_failed_to_load());
}

#[test]
fn words_said_before_the_microphone_went_away_are_saved() {
    let rig = Rig::new("mic-lost", "unheard");
    rig.stt.say(0.3, "um half a sentence");
    press(&rig, voice(3_200, 0.3));
    rig.audio.lost.store(true, Ordering::SeqCst);

    let InflectError::Audio(shown) = wait_error(&rig) else {
        panic!("{:?}", errors(&rig));
    };
    assert_eq!(
        shown,
        format!("{} {}", copy::MIC_DISCONNECTED, copy::MIC_WORDS_KEPT)
    );
    assert!(saved_unpasted(&rig, "Half a sentence"));
    assert!(nothing_was_pasted_or_copied(&rig));
}

#[test]
fn a_microphone_that_went_away_before_anything_was_said_keeps_nothing() {
    let rig = Rig::new("mic-lost-silent", "unheard");
    press(&rig, silence_samples(3_200));
    rig.audio.lost.store(true, Ordering::SeqCst);
    assert_eq!(
        wait_error(&rig),
        InflectError::Audio(copy::MIC_DISCONNECTED.to_owned())
    );
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(count(&rig, is_saved), 0);
}

#[test]
fn a_recording_that_always_fails_is_given_up_after_two_more_tries() {
    let rig = Rig::logged("fails-always", "unheard");
    rig.stt.say(0.4, "um still fine");
    rig.stt.failing_passes.store(3, Ordering::SeqCst);
    speak(&rig, voice(3_200, 0.3));
    wait_error(&rig);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !rig.log().contains("reason=transcription_failed") {
        assert!(Instant::now() < deadline, "{}", rig.log());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(rig.stt.failing_passes.load(Ordering::SeqCst), 0);

    dictate(&rig, voice(3_200, 0.4), "Still fine");
    assert_eq!(rig.stt.transcribed.lock().unwrap().len(), 1);
    assert_eq!(count(&rig, is_saved), 0);
    assert_eq!(errors(&rig).len(), 1);
}

#[test]
fn a_helper_that_dies_while_the_key_is_held_does_not_cut_the_recording_short() {
    let rig = Rig::new("dies-while-held", "um the whole sentence");
    let recorded = 3_200 + 6_400;
    press(&rig, voice(3_200, 0.3));
    rig.stt.dies_while_fed.store(true, Ordering::SeqCst);
    rig.audio.push_chunk(voice(6_400, 0.3));
    // Only a failing test waits this long. A busy machine needs more than 3 seconds now and then.
    let deadline = Instant::now() + Duration::from_secs(30);
    while rig.stt.load_count.load(Ordering::SeqCst) < 2 {
        assert!(
            Instant::now() < deadline,
            "the helper was not started again"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Finished(h) if h.final_text == "The whole sentence")
    }));
    assert!(errors(&rig).is_empty());
    assert_eq!(
        rig.stt.fed_sample_counts.lock().unwrap().as_slice(),
        [recorded]
    );
}

#[test]
fn a_helper_that_dies_just_before_the_release_costs_time_and_no_paste() {
    let rig = Rig::new("dies-before-release", "um the whole sentence");
    // The new helper takes a moment, so the release comes first.
    let load_gate = Gate::closed();
    press(&rig, voice(3_200, 0.3));
    let deadline = Instant::now() + Duration::from_secs(3);
    while rig.stt.live_fed_samples.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline, "no stream");
        std::thread::sleep(Duration::from_millis(2));
    }
    *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
    // What the microphone still held at the release finds the helper dead.
    rig.stt.dies_while_fed.store(true, Ordering::SeqCst);
    *rig.audio.tail.lock().unwrap() = voice(1_600, 0.3);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Status(EngineStatus::Transcribing)
    )));
    load_gate.open();
    assert!(
        wait_count(&rig, 1, |e| {
            matches!(e, ObservedEvent::Finished(h) if h.final_text == "The whole sentence")
        }),
        "{:?}",
        errors(&rig)
    );
    assert!(errors(&rig).is_empty());
    assert_eq!(
        rig.stt.fed_sample_counts.lock().unwrap().as_slice(),
        [4_800]
    );
}

#[test]
fn a_dictation_gets_a_new_helper_when_the_old_one_hung_on_words_kept_earlier() {
    new_helper_after_one_hung_on_kept_words("hung-on-kept", false);
}

/// The engine asks about the helper while the new dictation has it to open its stream.
#[test]
fn a_dictation_gets_a_new_helper_when_its_stream_finds_the_old_one_dead() {
    new_helper_after_one_hung_on_kept_words("stream-finds-dead", true);
}

fn new_helper_after_one_hung_on_kept_words(label: &str, busy: bool) {
    let rig = Rig::new(label, "unheard");
    rig.stt.slow_to_miss_its_model.store(busy, Ordering::SeqCst);
    rig.stt.say(0.3, "um the kept words");
    rig.stt.say(0.4, "um the new words");
    rig.stt.turns.hold();
    rig.stt.dies_interrupted.store(true, Ordering::SeqCst);
    press(&rig, voice(3_200, 0.3));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    if busy {
        // The engine waits for the list of models until the thread that opens the stream has the
        // recognizer, and only then hears that the words kept earlier found no model.
        let models = rig.models.installed.lock().unwrap();
        rig.audio.push_chunk(voice(3_200, 0.4));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        while rig.stt.loaded.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(50));
        drop(models);
    } else {
        press(&rig, voice(3_200, 0.4));
    }
    // Only a failing test waits this long. A busy machine needs more than 3 seconds now and then.
    let deadline = Instant::now() + Duration::from_secs(30);
    while rig.stt.load_count.load(Ordering::SeqCst) < 2 {
        assert!(
            Instant::now() < deadline,
            "the helper was not started again"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Finished(h) if h.final_text == "The new words")
    }));
    rig.stt.turns.let_go();
    assert!(saved_cancelled(&rig, "The kept words"));
    assert!(errors(&rig).is_empty());
}

#[test]
fn a_failed_dictation_with_history_off_keeps_nothing_and_says_so() {
    let rig = Rig::new("fails-history-off", "unheard");
    let mut settings = rig.engine.settings();
    settings.history.enabled = false;
    rig.engine.update_settings(settings).unwrap();
    rig.stt.failing_passes.store(1, Ordering::SeqCst);
    speak(&rig, voice(3_200, 0.3));
    assert_eq!(
        wait_error(&rig),
        InflectError::Stt(copy::DICTATION_LOST_HISTORY_OFF.to_owned())
    );
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(count(&rig, is_saved), 0);
    assert!(nothing_was_pasted_or_copied(&rig));
}

#[test]
fn a_failed_dictation_into_a_password_field_is_saved_as_one() {
    // The helper fails after release, and the microphone goes away before it.
    for at_the_end in [true, false] {
        let rig = Rig::new("fails-password", "unheard");
        rig.stt.say(0.3, "um the secret words");
        rig.front_app.set_secure(true);
        if at_the_end {
            rig.stt.failing_passes.store(1, Ordering::SeqCst);
            speak(&rig, voice(3_200, 0.3));
        } else {
            rig.audio.push_chunk(voice(3_200, 0.3));
            rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
            assert!(wait_count(&rig, 1, is_level));
            rig.audio.lost.store(true, Ordering::SeqCst);
        }
        assert!(saved_unpasted(&rig, "The secret words"));
        assert!(rig.engine.history().unwrap()[0].sensitive);
        assert!(nothing_was_pasted_or_copied(&rig));
    }
}

#[test]
fn the_model_stays_loaded_for_cancelled_audio_and_unloads_once_it_is_kept() {
    let rig = Rig::new("kept-idle-unload", "um kept before unloading");
    let (unloaded_tx, unloaded_rx) = mpsc::channel();
    *rig.stt.unloaded.lock().unwrap() = Some(unloaded_tx);
    let mut settings = rig.engine.settings();
    settings.warm.unload_after_idle_secs = Some(0);
    rig.engine.update_settings(settings).unwrap();
    rig.stt.turns.hold();

    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));
    assert!(rig.engine.is_model_loaded());
    assert!(unloaded_rx.try_recv().is_err());

    rig.stt.turns.let_go();
    assert!(saved_cancelled(&rig, "Kept before unloading"));
    unloaded_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("the model unloads once nothing waits for it");
    assert!(!rig.engine.is_model_loaded());
}

// `stop_if_nothing_waits` lets an update close the app. Failure modes covered:
// 1. It stops the shortcut, or cancels, during a dictation.
// 2. It says nothing waits while cancelled audio is with the recognizer.
// 3. It says nothing waits while a dictation History could not save is held in memory only.
// 4. With nothing waiting it leaves the shortcut on, so a dictation can start behind it.

#[test]
fn stopping_only_when_nothing_waits_leaves_a_dictation_alone() {
    let rig = Rig::new("stop-idle-recording", "um still recording");
    press(&rig, speech_samples(3_200));

    assert!(!rig.engine.stop_if_nothing_waits().unwrap());
    assert!(rig.hotkey.started.load(Ordering::SeqCst));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Finished(h) if h.final_text == "Still recording")
    }));
    assert_eq!(count(&rig, is_saved), 0, "the dictation was cancelled");
}

#[test]
fn stopping_only_when_nothing_waits_waits_for_cancelled_audio_to_be_saved() {
    let rig = Rig::new("stop-idle-kept", "um kept first");
    rig.stt.turns.hold();
    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    assert!(!rig.engine.stop_if_nothing_waits().unwrap());
    assert!(rig.hotkey.started.load(Ordering::SeqCst));

    // Asked over and over, it agrees only once the words are on the disk.
    rig.stt.turns.let_go();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !rig.engine.stop_if_nothing_waits().unwrap() {
        assert!(Instant::now() < deadline, "it never agreed to stop");
        std::thread::yield_now();
    }
    let on_disk = fs::read_to_string(rig.engine.paths().history_path()).unwrap();
    assert!(on_disk.contains("Kept first"), "{on_disk}");
    assert!(!rig.hotkey.started.load(Ordering::SeqCst));
}

#[cfg(unix)]
#[test]
fn stopping_only_when_nothing_waits_counts_a_dictation_history_could_not_save() {
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new("stop-idle-unsaved", "unheard");
    rig.stt.say(0.3, "um first");
    rig.stt.say(0.4, "um second");
    rig.stt.say(0.5, "um third");
    dictate(&rig, voice(3_200, 0.3), "First");
    assert_eq!(saved_texts(&rig), ["First"]);
    let file = rig.engine.paths().history_path();
    let writable = |on: bool| {
        let mode = if on { 0o600 } else { 0o400 };
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
    };
    writable(false);
    dictate(&rig, voice(3_200, 0.4), "Second");
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Error(_)
    )));

    assert!(!rig.engine.stop_if_nothing_waits().unwrap());
    assert!(rig.hotkey.started.load(Ordering::SeqCst));

    // The next save brings the earlier one along.
    writable(true);
    dictate(&rig, voice(3_200, 0.5), "Third");
    assert_eq!(saved_texts(&rig), ["First", "Second", "Third"]);
    assert!(rig.engine.stop_if_nothing_waits().unwrap());
}

#[test]
fn turning_history_off_stops_the_work_on_cancelled_audio() {
    let rig = Rig::new("kept-history-off", "um never kept");
    rig.stt.turns.hold();
    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    let mut settings = rig.engine.settings();
    settings.history.enabled = false;
    rig.engine.update_settings(settings.clone()).unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.interrupted == 1));
    rig.stt.turns.let_go();

    // Back on, History has nothing from before, and the audio was never tried again.
    settings.history.enabled = true;
    rig.engine.update_settings(settings).unwrap();
    rig.stt.say(0.4, "um kept words");
    dictate(&rig, voice(3_200, 0.4), "Kept words");
    assert_eq!(saved_texts(&rig), ["Kept words"]);
    assert_eq!(rig.stt.turns.passes(), 1);
    assert_eq!(count(&rig, is_saved), 0);
}

#[test]
fn a_cancel_before_the_first_audio_arrives_keeps_the_speech_the_microphone_still_held() {
    let rig = Rig::new("cancel-before-drain", "um the last words");
    // The speech is only in what the microphone hands over when it stops.
    *rig.audio.tail.lock().unwrap() = speech_samples(3_200);
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Status(EngineStatus::Recording { .. })))
    }));
    rig.engine.cancel_dictation().unwrap();
    assert!(
        saved_cancelled(&rig, "The last words"),
        "the speech the microphone still held was thrown away"
    );
    rig.engine.shutdown().unwrap();
}

#[test]
fn quitting_with_cancelled_audio_in_the_recognizer_does_not_hang() {
    let rig = Rig::new("kept-quit", "um still working");
    rig.stt.turns.hold();
    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    let engine = rig.engine.clone();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || done_tx.send(engine.shutdown()));
    done_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("quit returned")
        .unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.interrupted == 1));
    assert!(!rig.stt.loaded.load(Ordering::SeqCst));
}

#[test]
fn quitting_right_after_a_cancel_saves_the_recording_before_it_returns() {
    let rig = Rig::new("kept-quit-saves", "um still working");
    rig.stt.turns.hold();
    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    // Quit while the pass on the cancelled recording runs. The pass ends a moment later.
    let engine = rig.engine.clone();
    let (done_tx, done_rx) = mpsc::channel();
    let quit_at = Instant::now();
    std::thread::spawn(move || done_tx.send(engine.shutdown()));
    std::thread::sleep(Duration::from_millis(300));
    rig.stt.turns.let_go();
    done_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("quit returned")
        .unwrap();
    assert!(
        quit_at.elapsed() < Duration::from_millis(1_500),
        "quit waited {:?} after the work was done",
        quit_at.elapsed()
    );

    let kept = HistoryStore::new(rig.paths.history_path())
        .list(&HistoryPolicy {
            enabled: true,
            max_entries: None,
            retention_days: None,
        })
        .unwrap();
    assert_eq!(kept.len(), 1, "quitting lost the cancelled recording");
    assert_eq!(kept[0].status, HistoryStatus::Cancelled);
    assert_eq!(kept[0].final_text, "Still working");
}

#[test]
fn quitting_tries_a_cancelled_recording_again_when_the_helper_died_on_it() {
    let rig = Rig::new("kept-quit-retry", "um still working");
    rig.stt.turns.hold();
    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));
    rig.stt.failing_passes.store(1, Ordering::SeqCst);

    let engine = rig.engine.clone();
    let quit = std::thread::spawn(move || engine.shutdown());
    std::thread::sleep(Duration::from_millis(100));
    rig.stt.turns.let_go();
    quit.join().unwrap().unwrap();
    assert_eq!(rig.stt.failing_passes.load(Ordering::SeqCst), 0);

    let kept = HistoryStore::new(rig.paths.history_path())
        .list(&HistoryPolicy {
            enabled: true,
            max_entries: None,
            retention_days: None,
        })
        .unwrap();
    assert_eq!(kept.len(), 1, "quitting gave the recording up");
    assert_eq!(kept[0].final_text, "Still working");
}

// Quitting during a dictation. Failure modes covered:
// 1. The words are lost: while the key is held, while they are transcribed, or while they are
//    pasted.
// 2. They are pasted into whatever is in front as the app closes.
// 3. What the recognizer already did is thrown away and done again.
// 4. A long recording gets no more time than one that was cancelled before the quit.
// 5. With History off, the words are kept, or hold up the quit.

/// Quits and returns what is in History on disk.
fn history_after_quitting(rig: &Rig) -> Vec<HistoryEntry> {
    let engine = rig.engine.clone();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || done_tx.send(engine.shutdown()));
    done_rx
        .recv_timeout(Duration::from_secs(15))
        .expect("quit returned")
        .unwrap();
    HistoryStore::new(rig.paths.history_path())
        .list(&HistoryPolicy {
            enabled: true,
            max_entries: None,
            retention_days: None,
        })
        .unwrap()
}

#[test]
fn quitting_while_recording_keeps_the_words_the_recognizer_already_heard() {
    let rig = Rig::new("quit-recording", "um the whole thought");
    rig.stt.show("the whole");
    rig.audio.push_chunk(speech_samples(3_200));
    rig.engine
        .begin_dictation(RecordingTrigger::HandsFree)
        .unwrap();
    assert!(wait_count(&rig, 1, is_partial));

    let kept = history_after_quitting(&rig);
    assert_eq!(kept.len(), 1, "quitting lost the words");
    assert_eq!(kept[0].final_text, "The whole thought");
    assert_eq!(kept[0].status, HistoryStatus::Cancelled);
    assert!(rig.injector.pasted.lock().unwrap().is_empty());
    assert!(rig.injector.clipboard.lock().unwrap().is_none());
    // The stream was finished. Nothing was transcribed from the start again.
    assert_eq!(rig.stt.abandoned_streams.load(Ordering::SeqCst), 0);
    assert_eq!(rig.stt.turns.passes(), 0);
}

#[test]
fn quitting_while_transcribing_waits_for_the_words_longer_than_for_a_cancelled_dictation() {
    let rig = Rig::new("quit-transcribing", "unheard");
    rig.stt.streams.store(false, Ordering::SeqCst);
    rig.stt.streaming.store(false, Ordering::SeqCst);
    rig.stt.say(0.3, "um a long note");
    rig.stt.turns.hold();
    press(&rig, voice(3_200, 0.3));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    let turns = rig.stt.turns.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(2_300));
        turns.let_go();
    });
    let kept = history_after_quitting(&rig);
    assert_eq!(kept.len(), 1, "quitting lost the words");
    assert_eq!(kept[0].final_text, "A long note");
    assert!(rig.injector.pasted.lock().unwrap().is_empty());
    assert_eq!(rig.stt.turns.passes(), 1, "the recording was heard twice");
}

#[test]
fn quitting_while_the_words_are_pasted_still_records_them() {
    let rig = Rig::new("quit-pasting", "um going out");
    let gate = Gate::closed();
    let (started_tx, started_rx) = mpsc::channel();
    *rig.injector.deliver_gate.lock().unwrap() = Some(gate.clone());
    *rig.injector.deliver_started.lock().unwrap() = Some(started_tx);
    press(&rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    started_rx
        .recv_timeout(Duration::from_secs(3))
        .expect("paste started");

    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        gate.open();
    });
    let kept = history_after_quitting(&rig);
    assert_eq!(kept.len(), 1, "quitting lost the record of the paste");
    assert_eq!(kept[0].status, HistoryStatus::Delivered);
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Going out"]
    );
}

#[test]
fn quitting_while_recording_with_history_off_keeps_nothing_and_does_not_wait() {
    let rig = Rig::new("quit-history-off", "um never kept");
    let mut settings = rig.engine.settings();
    settings.history.enabled = false;
    rig.engine.update_settings(settings).unwrap();
    press(&rig, speech_samples(3_200));

    assert!(history_after_quitting(&rig).is_empty());
    assert!(rig.stt.transcribed.lock().unwrap().is_empty());
    assert!(rig.injector.pasted.lock().unwrap().is_empty());
}

#[test]
fn quitting_while_the_recognizer_ignores_the_interruption_stops_it_and_returns() {
    let rig = Rig::new("kept-quit-deaf", "um still working");
    rig.stt.turns.hold();
    rig.stt.turns.state.lock().unwrap().deaf = true;
    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    let engine = rig.engine.clone();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || done_tx.send(engine.shutdown()));
    done_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("quit returned")
        .unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.stops == 1));
}

#[test]
fn cancel_while_transcribing_keeps_the_transcript_and_never_pastes_it() {
    let rig = Rig::new("cancel-transcribing-keeps", "um late transcript");
    let stt_gate = Gate::closed();
    let (started_tx, started_rx) = mpsc::channel();
    *rig.stt.finish_gate.lock().unwrap() = Some(stt_gate.clone());
    *rig.stt.finish_started.lock().unwrap() = Some(started_tx);
    press(&rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("transcription started");

    rig.engine.cancel_dictation().unwrap();
    let status = rig.engine.status();
    stt_gate.open();
    assert_eq!(status, EngineStatus::Ready);

    assert!(saved_cancelled(&rig, "Late transcript"));
    assert!(rig.injector.pasted.lock().unwrap().is_empty());
    assert!(rig.injector.clipboard.lock().unwrap().is_none());
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].raw_text, "um late transcript");
    assert_eq!(history[0].status, HistoryStatus::Cancelled);
}

#[test]
fn cancel_while_rewriting_keeps_the_clean_up_and_starts_no_rewrite() {
    let rig = Rig::new("cancel-rewriting-keeps", "unheard");
    use_remote_rewrite(&rig);
    rig.stt.say(0.3, "um draft text");
    rig.stt.say(0.4, "please keep this exact");
    *rig.llm.response.lock().unwrap() = Ok("Please keep this exact.".to_owned());
    let llm_gate = Gate::closed();
    let (llm_tx, llm_rx) = mpsc::channel();
    *rig.llm.gate.lock().unwrap() = Some(llm_gate.clone());
    *rig.llm.started.lock().unwrap() = Some(llm_tx);

    press(&rig, voice(3_200, 0.3));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    llm_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("rewrite started");

    rig.engine.cancel_dictation().unwrap();
    let status = rig.engine.status();
    llm_gate.open();
    assert_eq!(status, EngineStatus::Ready);
    // The built-in clean-up had already run. Its text is kept, and the late rewrite changes
    // nothing.
    assert!(saved_cancelled(&rig, "Draft text."));

    dictate(&rig, voice(3_200, 0.4), "Please keep this exact.");
    assert_eq!(
        rig.llm.seen_user_prompts.lock().unwrap().len(),
        2,
        "the cancelled dictation is rewritten no further"
    );
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Please keep this exact."]
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(count(&rig, is_saved), 1);
}

#[test]
fn cancel_while_delivering_keeps_the_text_and_never_pastes_it() {
    let rig = Rig::new("cancel-delivering-keeps", "unheard");
    rig.stt.say(0.3, "um deliver text");
    rig.stt.say(0.4, "um next one");
    let lookup_gate = Gate::closed();
    *rig.front_app.lookup_gate.lock().unwrap() = Some(lookup_gate.clone());

    press(&rig, voice(3_200, 0.3));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Status(EngineStatus::Delivering))
    }));

    rig.engine.cancel_dictation().unwrap();
    let status = rig.engine.status();
    lookup_gate.open();
    assert_eq!(status, EngineStatus::Ready);
    assert!(saved_cancelled(&rig, "Deliver text"));

    dictate(&rig, voice(3_200, 0.4), "Next one");
    assert_eq!(rig.injector.pasted.lock().unwrap().as_slice(), ["Next one"]);
    assert!(rig.injector.clipboard.lock().unwrap().is_none());
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(count(&rig, is_saved), 1);
}

#[test]
fn with_history_off_a_cancelled_dictation_is_neither_transcribed_nor_kept() {
    let rig = Rig::new("cancel-history-off", "unheard");
    let mut settings = rig.engine.settings();
    settings.history.enabled = false;
    rig.engine.update_settings(settings).unwrap();
    rig.stt.show("hearing");
    rig.stt.say(0.3, "um private words");
    rig.stt.say(0.4, "um next words");

    rig.audio.push_chunk(voice(3_200, 0.3));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(wait_count(&rig, 1, is_partial));
    rig.engine.cancel_dictation().unwrap();
    assert_eq!(rig.stt.abandoned_streams.load(Ordering::SeqCst), 1);
    assert!(rig.stt.transcribed.lock().unwrap().is_empty());

    dictate(&rig, voice(3_200, 0.4), "Next words");
    let transcribed = rig.stt.transcribed.lock().unwrap().clone();
    assert_eq!(
        transcribed.len(),
        1,
        "only the delivered dictation: {transcribed:?}"
    );
    assert!((transcribed[0] - 0.4).abs() < 0.01);
    assert!(rig.engine.history().unwrap().is_empty());
    assert_eq!(count(&rig, is_saved), 0);
}

#[test]
fn a_cancelled_dictation_without_words_is_not_kept() {
    let rig = Rig::new("cancel-empty", "unheard");
    rig.stt.say(0.3, "");
    rig.stt.say(0.4, "um real words");
    let cancel_after_audio = |audio: Vec<f32>| {
        let levels = count(&rig, is_level);
        rig.audio.push_chunk(audio);
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, levels + 1, is_level));
        rig.engine.cancel_dictation().unwrap();
    };

    // Silence, then speech the recognizer makes nothing of, then words.
    cancel_after_audio(silence_samples(3_200));
    cancel_after_audio(voice(3_200, 0.3));
    cancel_after_audio(voice(3_200, 0.4));

    // Cancelled dictations are kept in the order they were spoken, so the first two were
    // already dealt with when the third arrives.
    assert!(saved_cancelled(&rig, "Real words"));
    assert_eq!(count(&rig, is_saved), 1);
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].final_text, "Real words");
}

#[test]
fn history_saved_by_the_previous_build_is_still_there_and_grows() {
    let rig = Rig::new("legacy-history", "um newer words");
    // The previous build kept History as one document, newest first, without a status.
    fs::write(
        rig.paths.legacy_history_path(),
        r#"{
  "schema_version": 1,
  "entries": [
    { "id": "old-2", "created_at": 2000, "raw_text": "second", "final_text": "Second.",
      "mode": "clean", "model": "cohere-nano", "app": null, "audio_ms": 900, "timings": {} },
    { "id": "old-1", "created_at": 1000, "raw_text": "first", "final_text": "First.",
      "mode": "clean", "model": "cohere-nano", "app": null, "audio_ms": 800, "timings": {} }
  ]
}"#,
    )
    .unwrap();

    let history = rig.engine.history().unwrap();
    assert_eq!(
        history.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["old-2", "old-1"]
    );
    assert!(history.iter().all(|e| e.status == HistoryStatus::Delivered));

    dictate(&rig, speech_samples(3_200), "Newer words");
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 3);
    assert_eq!(history[0].final_text, "Newer words");
    assert_eq!(history[2].id.as_str(), "old-1");
}

#[test]
fn cancel_after_the_paste_has_started_cannot_unsay_it() {
    // The target app already holds the text. Reporting a cancel and keeping no record of it
    // would leave words on the page that Inflect denies having written.
    let rig = Rig::new("cancel-mid-paste", "deliver text");
    let deliver_gate = Gate::closed();
    let (del_tx, del_rx) = mpsc::channel();
    *rig.injector.deliver_gate.lock().unwrap() = Some(deliver_gate.clone());
    *rig.injector.deliver_started.lock().unwrap() = Some(del_tx);
    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    del_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("paste started");

    rig.hotkey.emit(HotkeyEventKind::Cancel, 250);
    rig.engine.cancel_dictation().unwrap();
    deliver_gate.open();

    assert!(
        rig.observer.wait_for(Duration::from_secs(2), |evs| {
            evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
        }),
        "a dictation whose text reached the app must be reported as finished"
    );
    assert_eq!(rig.injector.pasted.lock().unwrap().len(), 1);
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(
        rig.injector.pasted.lock().unwrap()[0],
        history[0].final_text
    );
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
}

#[test]
fn hands_free_double_tap_ignores_key_up_and_finishes_on_next_key_down() {
    let rig = Rig::new("hands-free", "hands free dictation");
    rig.audio.push_chunk(speech_samples(4_000));

    rig.hotkey.emit(HotkeyEventKind::DoubleTap, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| {
            matches!(
                e,
                ObservedEvent::Status(EngineStatus::Recording {
                    trigger: RecordingTrigger::HandsFree
                })
            )
        }) && evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));

    // Key up must NOT stop hands-free recording.
    rig.hotkey.emit(HotkeyEventKind::Up, 140);
    assert_eq!(
        rig.engine.status(),
        EngineStatus::Recording {
            trigger: RecordingTrigger::HandsFree
        }
    );

    // Next key down stops and transcribes.
    rig.hotkey.emit(HotkeyEventKind::Down, 600);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Hands free dictation"]
    );
}

#[test]
fn missing_model_reports_no_model_and_notifies_error_on_hotkey() {
    let rig = Rig::with_models("missing-model", "unused", FakeModelRepo::empty(), false);
    assert_eq!(rig.engine.status(), EngineStatus::NoModel);

    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Error(InflectError::NoModel)))
    }));
    assert_eq!(rig.audio.start_count.load(Ordering::SeqCst), 0);
    assert_eq!(rig.engine.status(), EngineStatus::NoModel);
}

/// The helper died and the model file is gone, which the key press does not know.
#[test]
fn a_dictation_that_ends_before_it_records_opens_no_microphone() {
    let rig = Rig::new("no-model-no-mic", "one two");
    dictate(&rig, speech_samples(3_200), "One two");
    rig.stt.loaded.store(false, Ordering::SeqCst);
    rig.models.installed.lock().unwrap().clear();

    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Error(InflectError::NoModel)
    )));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(rig.audio.start_count.load(Ordering::SeqCst), 1);
    assert!(!rig.audio.is_capturing.load(Ordering::SeqCst));
}

#[test]
fn a_double_tap_records_hands_free_while_the_model_still_loads() {
    let rig = Rig::new("tap-tap-loading", "hands free dictation");
    let load_gate = Gate::closed();
    *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
    rig.audio.push_chunk(silence_samples(1_600));
    let at = now_ms();
    rig.hotkey.emit(HotkeyEventKind::Down, at);
    assert!(wait_count(&rig, 1, is_level));
    rig.hotkey.emit(HotkeyEventKind::Up, at + 100);
    // The first tap would take these words while its microphone is still open.
    wait_until("the first tap's microphone stayed open", || {
        rig.audio.stop_count.load(Ordering::SeqCst) == 1
    });
    rig.audio.push_chunk(speech_samples(4_000));
    rig.hotkey.emit(HotkeyEventKind::DoubleTap, at + 250);
    rig.hotkey.emit(HotkeyEventKind::Up, at + 350);
    assert_eq!(
        rig.engine.status(),
        EngineStatus::Recording {
            trigger: RecordingTrigger::HandsFree
        }
    );
    assert!(wait_count(&rig, 2, is_level));
    load_gate.open();
    rig.hotkey.emit(HotkeyEventKind::Down, at + 3_000);
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert_eq!(pasted(&rig), ["Hands free dictation"]);
}

#[test]
fn the_late_end_of_another_model_s_load_leaves_a_dictation_alone() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_speech("whisper-small");
    let rig = Rig::with_models("late-load", "the words", models, true);
    let load_gate = Gate::closed();
    *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
    rig.stt.unload_models_for_test(&rig.engine);
    cancel_while_loading(&rig, &[(0.0, 1_600)]);
    // The first model does not load, and by then the user has picked another.
    rig.stt.failing_loads.store(1, Ordering::SeqCst);
    with_settings(&rig, |s| {
        s.speech_model = Some(ModelId::new("whisper-small"));
    });
    press(&rig, speech_samples(3_200));
    load_gate.open();
    wait_until("the second model did not load", || {
        rig.engine.is_model_loaded()
    });
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert_eq!(pasted(&rig), ["The words"]);
    assert!(errors(&rig).is_empty());
}

#[test]
fn deleting_a_model_does_not_wait_for_a_pass_that_hangs() {
    let rig = Rig::new("delete-busy", "um still working");
    rig.stt.turns.hold();
    rig.stt.turns.state.lock().unwrap().deaf = true;
    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(rig.stt.turns.wait_until(|t| t.passes == 1));

    let engine = rig.engine.clone();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = engine.delete_model(&ModelId::new("cohere-nano"));
        let _ = done_tx.send(());
    });
    let done = done_rx.recv_timeout(Duration::from_secs(2));
    rig.stt.turns.let_go();
    done.expect("the engine waited for the pass");
}

#[test]
fn model_still_loading_at_key_up_completes_once_loaded() {
    let rig = Rig::new("loading-at-keyup", "overlapped load works");
    let load_gate = Gate::closed();
    let (load_tx, load_rx) = mpsc::channel();
    *rig.stt.load_gate.lock().unwrap() = Some(load_gate.clone());
    *rig.stt.load_started.lock().unwrap() = Some(load_tx);

    rig.audio.push_chunk(speech_samples(4_800));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    load_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("model load started");
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));

    // Release while model is STILL loading.
    rig.hotkey.emit(HotkeyEventKind::Up, 300);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Status(EngineStatus::Transcribing)))
    }));
    assert!(!rig.engine.is_model_loaded());

    // Finish model load -> pending transcribe executes automatically.
    load_gate.open();
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    assert!(rig.engine.is_model_loaded());
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Overlapped load works"]
    );
}

#[test]
fn a_connected_service_that_is_late_gives_way_to_the_rules_and_one_in_time_is_pasted() {
    let rig = Rig::new("llm-fallback", "um keep this exact");
    rig.engine
        .create_provider(ProviderConfig {
            id: ProviderId::new("slow"),
            name: "Slow".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: "http://127.0.0.1:1234/v1".to_owned(),
                model: "test".to_owned(),
                key: None,
            },
        })
        .unwrap();
    rig.engine
        .create_mode(Mode {
            id: ModeId::new("pro-llm"),
            name: "Pro LLM".to_owned(),
            kind: ModeKind::Professional,
            polish: PolishBackend::Llm(ProviderId::new("slow")),
        })
        .unwrap();
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::new("pro-llm");
    settings.llm_timeout_ms = 60;
    rig.engine.update_settings(settings).unwrap();

    // Case 1: LLM misses hard deadline -> rules output delivered promptly.
    *rig.llm.delay.lock().unwrap() = Duration::from_millis(500);
    rig.audio.push_chunk(speech_samples(3_200));
    let started = Instant::now();
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    assert!(
        started.elapsed() < Duration::from_millis(400),
        "deadline fallback waited too long: {:?}",
        started.elapsed()
    );
    assert_eq!(
        rig.injector
            .pasted
            .lock()
            .unwrap()
            .last()
            .map(String::as_str),
        Some("Keep this exact.")
    );

    // Case 2: LLM accepted output -> LLM text is delivered.
    *rig.llm.delay.lock().unwrap() = Duration::ZERO;
    *rig.llm.response.lock().unwrap() = Ok("Please keep this exact.".to_owned());
    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 2_000);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .filter(|e| matches!(e, ObservedEvent::Level(_)))
            .count()
            >= 2
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 2_100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .filter(|e| matches!(e, ObservedEvent::Finished(_)))
            .count()
            >= 2
    }));
    assert_eq!(
        rig.injector
            .pasted
            .lock()
            .unwrap()
            .last()
            .map(String::as_str),
        Some("Please keep this exact.")
    );
}

#[test]
fn injector_failure_leaves_text_on_clipboard_and_notifies_observer() {
    let rig = Rig::new("inject-fail", "fallback clipboard text");
    rig.injector.fail_paste.store(true, Ordering::SeqCst);
    rig.audio.push_chunk(speech_samples(3_200));

    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Error(InflectError::Deliver(_))))
            && evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));

    assert!(rig.injector.pasted.lock().unwrap().is_empty());
    assert_eq!(
        rig.injector.clipboard.lock().unwrap().as_deref(),
        Some("Fallback clipboard text")
    );
}

/// Holds back the words of one dictation until the engine has looked for a password field at key
/// down and at release. It leaves the field alone when a look is still under way at the paste. A
/// real transcription takes longer than the looks, and the fake one ends at once.
struct LooksFirst {
    words: Gate,
    lookups: usize,
}

impl LooksFirst {
    /// Before the key goes down, with the dictation before it delivered.
    fn new(rig: &Rig) -> Self {
        let words = Gate::closed();
        *rig.stt.finish_gate.lock().unwrap() = Some(words.clone());
        let before = rig.front_app.lookups.load(Ordering::SeqCst);
        // The first key down of all has one lookup more, which only warms up.
        let warm_up = usize::from(before == 0);
        // Nothing looks at the field when the words only go to the clipboard.
        let looks = if rig.engine.settings().paste.paste_at_cursor {
            2
        } else {
            0
        };
        Self {
            words,
            lookups: before + warm_up + looks,
        }
    }

    /// After the key went up.
    fn then_the_words(self, rig: &Rig) {
        rig.front_app.wait_for_lookups(self.lookups, 0);
        // The engine takes down what a lookup found right after it ended.
        std::thread::sleep(Duration::from_millis(20));
        self.words.open();
        *rig.stt.finish_gate.lock().unwrap() = None;
    }
}

/// Dictates once and waits until `count` dictations have been delivered.
fn dictate_again(rig: &Rig, count: usize) {
    let looks = LooksFirst::new(rig);
    press(rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    looks.then_the_words(rig);
    assert!(wait_count(rig, count, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
}

/// "Rockbot" is also the name of something else, so only the running app explains it.
#[test]
fn a_name_heard_as_another_is_the_app_that_runs() {
    for (running, written) in [
        ("Grok Bot", "Ask Grok Bot about the rent."),
        ("Notes", "Ask rockbot about the rent."),
    ] {
        let rig = Rig::logged("app-misheard", "Ask rockbot about the rent.");
        *rig.front_app.running.lock().unwrap() = vec![running.to_owned()];
        press(&rig, speech_samples(3_200));
        std::thread::sleep(Duration::from_millis(200));
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert!(wait_count(&rig, 1, is_finished));
        assert_eq!(pasted(&rig), [written], "{running}");
    }
}

#[test]
fn a_running_app_is_written_by_its_name_and_the_log_does_not_name_it() {
    let rig = Rig::logged(
        "app-names",
        "Please open ghost fox and look at T three code.",
    );
    *rig.front_app.running.lock().unwrap() = ["Notes", "Ghostfox Nightly", "T3 Code (Nightly)"]
        .map(str::to_owned)
        .into();
    press(&rig, speech_samples(3_200));
    // The names are read on a thread of their own.
    std::thread::sleep(Duration::from_millis(200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));

    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Please open Ghostfox and look at T3 Code."]
    );
    let log = rig.log().to_lowercase();
    assert!(!log.is_empty());
    assert!(!log.contains("ghost") && !log.contains("t3"), "{log}");
}

#[test]
fn a_second_dictation_in_a_row_is_pasted_with_a_space_that_history_does_not_keep() {
    let rig = Rig::new("space-between", "the lamp is on.");
    dictate_again(&rig, 1);
    // The cursor now stands behind the first dictation.
    *rig.front_app.before_cursor.lock().unwrap() = Some('.');
    dictate_again(&rig, 2);

    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["The lamp is on.", " The lamp is on."]
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 2);
    for entry in &history {
        assert_eq!(entry.final_text, "The lamp is on.");
    }
    let events = rig.observer.events.lock().unwrap();
    assert!(
        events
            .iter()
            .all(|e| !matches!(e, ObservedEvent::Finished(h) if h.final_text != "The lamp is on.")),
        "the app is told the words without the space"
    );
}

/// "Quinn" is a name that recognizers write for Qwen, but not where a Quinn is on the screen.
#[test]
fn a_name_on_the_screen_is_not_taken_for_one_onset_knows() {
    let rig = Rig::new("screen-quinn", "pull the quinn model.");
    dictate_over(&rig, "Notes", 1);
    dictate_over(&rig, "From: Quinn Quillfeather", 2);
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Pull the Qwen model.", "Pull the Quinn model."]
    );
}

fn press_over(rig: &Rig, text: &str) {
    *rig.front_app.screen.lock().unwrap() = Some(ScreenText {
        pieces: vec![text.to_owned()],
        ..ScreenText::default()
    });
    press(rig, speech_samples(3_200));
}

fn dictate_over(rig: &Rig, text: &str, count: usize) {
    let settings = rig.engine.settings();
    let before = rig.front_app.screen_reads.load(Ordering::SeqCst);
    press_over(rig, text);
    if settings.read_screen && settings.paste.paste_at_cursor {
        wait_until("the window was read while the key was held", || {
            rig.front_app.screen_reads.load(Ordering::SeqCst) > before
        });
    }
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(rig, count, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
}

/// The names come first, so a restart and a correction are read with the names in them.
#[test]
fn a_restart_and_a_correction_with_names_from_the_screen_leave_one_name() {
    let window = "From: Siobhan Quillfeather\nTo: Tomasz Brzezny";
    for (label, said, want) in [
        (
            "screen-restart",
            "shivon will, shivon will bring the ladder.",
            "Siobhan will bring the ladder.",
        ),
        (
            "screen-correction",
            "send the keys to dana, no wait, to shivon.",
            "Send the keys to Siobhan.",
        ),
        (
            "screen-taken-back",
            "ask shivon for the keys, no, ask Dana for the keys.",
            "Ask Dana for the keys.",
        ),
    ] {
        let rig = Rig::new(label, said);
        dictate_over(&rig, window, 1);
        let pasted = rig.injector.pasted.lock().unwrap().clone();
        assert_eq!(pasted, [want], "{said}");
    }
}

const A_WINDOW: &str = "From: Siobhan Quillfeather\nAssistant   Opus 5.6   High effort";

#[test]
fn names_on_the_screen_are_spelled_as_they_are_there_and_kept_nowhere() {
    let rig = Rig::logged("screen-names", "ask shivon to use opus 5.6 for it.");
    dictate_over(&rig, A_WINDOW, 1);
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Ask Siobhan to use Opus 5.6 for it."]
    );
    // History keeps what was heard as it was heard.
    let entry = &rig.engine.history().unwrap()[0];
    assert_eq!(entry.raw_text, "ask shivon to use opus 5.6 for it.");

    // The next window knows nothing of the last one.
    dictate_over(&rig, "Notes", 2);
    assert_eq!(
        rig.injector.pasted.lock().unwrap()[1],
        "Ask shivon to use Opus 5.6 for it."
    );

    // What was on the screen and not said is in no file, the log included.
    assert!(rig.log().contains("dictation"));
    let mut folders = vec![rig.paths.root().to_path_buf()];
    let mut files = 0;
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            // Windows lets nobody read a lock file while it is locked, and there is no text in it.
            } else if path.extension().is_none_or(|it| it != "lock") {
                files += 1;
                let bytes = fs::read(&path).unwrap();
                let text = String::from_utf8_lossy(&bytes).to_lowercase();
                assert!(!text.contains("quillfeather"), "{}", path.display());
            }
        }
    }
    assert!(files > 0);
}

#[test]
fn a_dictation_inside_a_sentence_goes_on_with_it() {
    let rig = Rig::new("screen-goes-on", "the lamp is on.");
    let show = |before: &str, after: &str, now: char| {
        *rig.front_app.screen.lock().unwrap() = Some(ScreenText {
            before_cursor: before.to_owned(),
            after_cursor: after.to_owned(),
            ..ScreenText::default()
        });
        *rig.front_app.before_cursor.lock().unwrap() = Some(now);
    };
    let dictate = |count: usize| {
        let levels = self::count(&rig, is_level);
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, levels + 1, is_level));
        std::thread::sleep(Duration::from_millis(50));
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert!(wait_count(&rig, count, |e| matches!(
            e,
            ObservedEvent::Finished(_)
        )));
        rig.injector.pasted.lock().unwrap()[count - 1].clone()
    };
    show("I can see that", " and the door too", 't');
    assert_eq!(dictate(1), " the lamp is on");
    assert_eq!(
        rig.engine.history().unwrap()[0].final_text,
        "The lamp is on."
    );
    // The cursor is somewhere else by now.
    show("I can see that", " and the door too", '.');
    assert_eq!(dictate(2), " The lamp is on.");
    // And so is the user, in another app whose text ends in the same letter.
    show("I can see that", " and the door too", 't');
    rig.front_app
        .screen
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .app_name = "Letters".to_owned();
    assert_eq!(dictate(3), " The lamp is on.");
}

/// "Thanks" can be all breath. A loud sound without a voice goes to the recognizer once the key is
/// up, and what it writes for a noise does not come out.
#[test]
fn a_word_without_a_voice_is_written_and_a_noise_is_not() {
    let mut state = 7_u32;
    let mut hiss = |count: usize, amplitude: f32| -> Vec<f32> {
        (0..count)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 16) as f32 / 32_768.0 * amplitude - amplitude
            })
            .collect()
    };
    let word = [
        hiss(8_000, 0.000_3),
        hiss(3_200, 0.05),
        hiss(6_400, 0.000_3),
    ]
    .concat();
    let quiet = hiss(16_000, 0.000_3);
    for (label, sound, heard, written) in [
        ("breath-word", &word, "thanks.", Some("Thanks.")),
        ("breath-noise", &word, "Yeah.", None),
        ("breath-none", &quiet, "Thanks.", None),
    ] {
        let rig = Rig::new(label, heard);
        rig.audio.push_chunk(sound.clone());
        rig.hotkey.emit(HotkeyEventKind::Down, 100);
        wait_until("all sound read", || {
            rig.audio.chunks.lock().unwrap().is_empty()
        });
        rig.hotkey.emit(HotkeyEventKind::Up, 2_100);
        assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
            evs.last()
                .is_some_and(|e| matches!(e, ObservedEvent::Status(EngineStatus::Ready)))
        }));
        let pasted = rig.injector.pasted.lock().unwrap().clone();
        assert_eq!(pasted.first().map(String::as_str), written, "{label}");
        assert!(errors(&rig).is_empty());
    }
}

#[test]
fn the_recognizer_listens_for_the_names_on_the_screen() {
    let names = [
        "Siobhan Quillfeather",
        "Siobhan",
        "Quillfeather",
        "Opus 5.6",
    ];
    let holds_them = |told: &[String]| names.iter().all(|name| told.iter().any(|t| t == name));

    // A stream opens before the window was read, and is told once.
    let rig = Rig::new("names-stream", "ask Siobhan.");
    press_over(&rig, A_WINDOW);
    wait_until("the stream received the window names", || {
        !rig.stt.told.lock().unwrap().is_empty()
    });
    release(&rig);
    let told = rig.stt.told.lock().unwrap().clone();
    assert!(told.len() == 1 && holds_them(&told[0]), "{told:?}");
    assert!(rig.stt.seen_opts.lock().unwrap()[0].names.is_empty());

    // A recognizer without a stream gets them with the recording.
    rig.stt.streams.store(false, Ordering::SeqCst);
    dictate_over(&rig, A_WINDOW, 2);
    let opts = rig.stt.seen_opts.lock().unwrap().last().cloned().unwrap();
    assert!(holds_them(&opts.names), "{opts:?}");

    // Nothing of a window over a password field reaches the helper.
    let rig = Rig::new("names-secret", "ask Siobhan.");
    rig.front_app.set_secure(true);
    *rig.front_app.screen.lock().unwrap() = Some(ScreenText {
        pieces: vec![A_WINDOW.to_owned()],
        ..ScreenText::default()
    });
    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(wait_count(&rig, 1, is_level));
    std::thread::sleep(Duration::from_millis(50));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Error(_)))
    }));
    assert!(rig.stt.told.lock().unwrap().is_empty());
    let opts = rig.stt.seen_opts.lock().unwrap();
    assert!(opts.iter().all(|opts| opts.names.is_empty()), "{opts:?}");
}

#[test]
fn the_screen_is_not_read_when_it_may_not_be() {
    let rig = Rig::new("screen-off", "ask shivon to use opus 5.6 for it.");
    with_settings(&rig, |settings| settings.read_screen = false);
    dictate_over(&rig, A_WINDOW, 1);
    assert_eq!(rig.front_app.screen_reads.load(Ordering::SeqCst), 0);

    // Words for the clipboard can go anywhere.
    with_settings(&rig, |settings| {
        settings.read_screen = true;
        settings.paste.paste_at_cursor = false;
    });
    dictate_over(&rig, A_WINDOW, 2);
    assert_eq!(rig.front_app.screen_reads.load(Ordering::SeqCst), 0);
    for entry in rig.engine.history().unwrap() {
        assert_eq!(entry.final_text, "Ask shivon to use Opus 5.6 for it.");
    }
}

#[test]
fn text_that_ends_up_on_the_clipboard_gets_no_space() {
    // The paste fails, so the words are left on the clipboard instead.
    let rig = Rig::new("space-paste-fails", "the lamp is on.");
    *rig.front_app.before_cursor.lock().unwrap() = Some('.');
    rig.injector.fail_paste.store(true, Ordering::SeqCst);
    dictate_again(&rig, 1);
    assert_eq!(
        rig.injector.clipboard.lock().unwrap().as_deref(),
        Some("The lamp is on.")
    );

    // The paste itself ends as a copy, with the space already in front of the words.
    rig.injector.fail_paste.store(false, Ordering::SeqCst);
    rig.injector.app_changed.store(true, Ordering::SeqCst);
    *rig.injector.clipboard.lock().unwrap() = None;
    dictate_again(&rig, 2);
    assert_eq!(
        rig.injector.clipboard.lock().unwrap().as_deref(),
        Some("The lamp is on.")
    );

    // Pasting is off. The field is not even read.
    let reads = rig.front_app.cursor_reads.load(Ordering::SeqCst);
    let mut settings = rig.engine.settings();
    settings.paste.paste_at_cursor = false;
    rig.engine.update_settings(settings).unwrap();
    dictate_again(&rig, 3);
    assert_eq!(
        rig.injector.clipboard.lock().unwrap().as_deref(),
        Some("The lamp is on.")
    );
    assert_eq!(rig.front_app.cursor_reads.load(Ordering::SeqCst), reads);
}

#[test]
fn text_that_could_not_be_pasted_or_copied_stays_in_history() {
    let rig = Rig::new("inject-and-copy-fail", "keep these words");
    rig.injector.fail_paste.store(true, Ordering::SeqCst);
    rig.injector.fail_clipboard.store(true, Ordering::SeqCst);
    rig.audio.push_chunk(speech_samples(3_200));

    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Error(InflectError::Deliver(_))))
    }));

    assert!(rig.injector.pasted.lock().unwrap().is_empty());
    assert!(rig.injector.clipboard.lock().unwrap().is_none());
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1, "the words must not be lost");
    assert_eq!(history[0].raw_text, "keep these words");
    assert_eq!(history[0].final_text, "Keep these words");
    assert_eq!(
        history[0].status,
        HistoryStatus::NotPasted(NotPastedReason::DeliveryFailed)
    );
    assert_eq!(history[0].timings.release_to_insert_ms, None);
    assert_saved_once_and_never_reported_delivered(&rig, &history[0]);
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
}

/// The app is told about the kept entry, after the error, and never that it was delivered.
fn assert_saved_once_and_never_reported_delivered(rig: &Rig, entry: &HistoryEntry) {
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Saved(saved) if saved == entry))
    }));
    let events = rig.observer.events.lock().unwrap();
    let error_at = events
        .iter()
        .position(|e| matches!(e, ObservedEvent::Error(_)));
    let saved_at = events
        .iter()
        .position(|e| matches!(e, ObservedEvent::Saved(_)));
    assert!(error_at < saved_at, "the error comes first");
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, ObservedEvent::Saved(_)))
            .count(),
        1
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, ObservedEvent::Finished(_)))
    );
}

#[test]
fn secure_field_refuses_delivery_and_keeps_the_text_in_history() {
    let rig = Rig::new("secure-field", "my secret password");
    rig.front_app.set_secure(true);
    rig.audio.push_chunk(speech_samples(3_200));

    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Error(InflectError::Deliver(_))))
    }));

    assert!(rig.injector.pasted.lock().unwrap().is_empty());
    assert!(rig.injector.clipboard.lock().unwrap().is_none());
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1, "the words must not be lost");
    assert_eq!(history[0].final_text, "My secret password");
    assert_eq!(
        history[0].status,
        HistoryStatus::NotPasted(NotPastedReason::SecureField)
    );
    assert_saved_once_and_never_reported_delivered(&rig, &history[0]);
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
}

#[test]
fn a_paste_refused_for_secure_input_leaves_the_clipboard_alone_and_keeps_the_words() {
    // The field looked ordinary to the engine. The injector then found secure input on.
    let rig = Rig::new("secure-refusal", "my secret password");
    rig.injector.secure_input.store(true, Ordering::SeqCst);
    rig.audio.push_chunk(speech_samples(3_200));

    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(wait_count(&rig, 1, is_level));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Saved(_) | ObservedEvent::Finished(_)
    )));

    assert!(rig.injector.pasted.lock().unwrap().is_empty());
    assert_eq!(
        *rig.injector.clipboard.lock().unwrap(),
        None,
        "words meant for a secure field went to the clipboard"
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1, "the words must not be lost");
    assert_eq!(history[0].final_text, "My secret password");
    assert_eq!(
        history[0].status,
        HistoryStatus::NotPasted(NotPastedReason::SecureField)
    );
    assert_saved_once_and_never_reported_delivered(&rig, &history[0]);
}

#[test]
fn words_for_a_password_field_reach_no_language_model_and_no_log_line() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::build(
        temp_paths("secure-llm"),
        "um my hunter two secret",
        models,
        true,
        LogMode::File,
    );
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::professional();
    rig.engine.update_settings(settings).unwrap();
    rig.front_app.set_secure(true);

    press(&rig, speech_samples(4_800));
    // A pause while the key is held, which a local model rewrites ahead of release.
    rig.stt.settle("my hunter two");
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Partial(t) if t == "my hunter two"
    )));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Saved(_)
    )));

    assert_eq!(
        *rig.llm.seen_user_prompts.lock().unwrap(),
        Vec::<String>::new(),
        "the words went to a language model"
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1);
    assert!(
        history[0].final_text.contains("hunter two"),
        "got {:?}",
        history[0].final_text
    );
    assert_eq!(
        history[0].status,
        HistoryStatus::NotPasted(NotPastedReason::SecureField)
    );
    rig.engine.shutdown().unwrap();
    let log = rig.log().to_lowercase();
    assert!(log.contains("event="), "the log was not written");
    for word in ["hunter", "secret"] {
        assert!(!log.contains(word), "the log holds {word:?}:\n{log}");
    }
}

#[test]
fn a_dictation_cancelled_with_a_password_field_focused_is_kept_out_of_sight() {
    let rig = Rig::new("secure-cancel", "my hunter two");
    rig.front_app.set_secure(true);
    press(&rig, speech_samples(3_200));
    rig.engine.cancel_dictation().unwrap();
    assert!(wait_count(&rig, 1, is_saved));

    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1, "the words must not be lost");
    assert_eq!(history[0].status, HistoryStatus::Cancelled);
    assert!(
        history[0].sensitive,
        "the words of a password field show in the menu"
    );
    rig.engine.shutdown().unwrap();
}

#[test]
fn a_dictation_released_over_a_password_field_stays_out_of_sight_when_focus_moves_before_the_paste()
{
    // The words go where they went before this rule: into the field focused at the paste.
    for mode in [ModeId::clean(), ModeId::professional()] {
        let models = FakeModelRepo::with_installed("cohere-nano");
        models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
        let rig = Rig::with_models(
            &format!("secure-release-{mode}"),
            "my hunter two",
            models,
            true,
        );
        let mut settings = rig.engine.settings();
        settings.mode = mode.clone();
        rig.engine.update_settings(settings).unwrap();
        *rig.llm.response.lock().unwrap() = Ok("My hunter two.".to_owned());

        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, 1, is_level));
        let held = Gate::closed();
        *rig.stt.finish_gate.lock().unwrap() = Some(held.clone());
        rig.front_app.wait_for_the_lookups_at_key_down();
        rig.front_app.set_secure(true);
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        // The transcription is held. The look at release finds the password field, then focus
        // moves to an ordinary field.
        let _ = rig
            .front_app
            .wait_for_a_secure_lookup(Duration::from_secs(1));
        rig.front_app.set_secure(false);
        held.open();
        assert!(wait_count(&rig, 1, |e| matches!(
            e,
            ObservedEvent::Finished(_)
        )));

        assert_eq!(rig.injector.pasted.lock().unwrap().len(), 1, "{mode}");
        assert!(
            rig.llm.seen_user_prompts.lock().unwrap().is_empty(),
            "{mode}: the words went to a language model"
        );
        let history = rig.engine.history().unwrap();
        assert_eq!(history.len(), 1, "{mode}");
        assert_eq!(history[0].status, HistoryStatus::Delivered, "{mode}");
        let refused = Rewrite::here(RewriteOutcome::Refused("password_field".to_owned()));
        let expected = (mode == ModeId::professional()).then_some(refused);
        assert_eq!(history[0].rewrite, expected, "{mode}");
        assert!(
            history[0].sensitive,
            "{mode}: the words of a password field show in the menu"
        );
        rig.engine.shutdown().unwrap();
    }
}

/// A chat app in front, with a language model that Professional asks, and the log on.
fn rig_with_a_chat_box(label: &str) -> Rig {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::build(
        temp_paths(label),
        "send the report on friday",
        models,
        true,
        LogMode::File,
    );
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::professional();
    rig.engine.update_settings(settings).unwrap();
    *rig.llm.response.lock().unwrap() = Ok("Send the report on Friday.".to_owned());
    rig.front_app
        .set_app("com.example.chat", "Chat", Some("Chat"));
    rig
}

/// Holds the key until the look at key down has been made, then calls `at_release` and lets go.
/// The transcription waits for the look at release, and `at_paste` runs between the two.
fn hold_through_the_looks(rig: &Rig, at_release: impl Fn(), at_paste: impl Fn()) {
    press(rig, speech_samples(3_200));
    rig.front_app.wait_for_the_lookups_at_key_down();
    let held = Gate::closed();
    *rig.stt.finish_gate.lock().unwrap() = Some(held.clone());
    let before = rig.front_app.lookups.load(Ordering::SeqCst);
    at_release();
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    rig.front_app.wait_for_lookups(before, 1);
    at_paste();
    held.open();
    assert!(wait_count(rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_) | ObservedEvent::Saved(_) | ObservedEvent::Unsaved(_)
    )));
}

#[test]
fn a_moment_of_doubt_at_key_down_costs_a_chat_box_nothing() {
    let rig = rig_with_a_chat_box("doubt-moment");
    rig.front_app.set_in_doubt();
    hold_through_the_looks(&rig, || rig.front_app.set_secure(false), || {});

    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Send the report on Friday."]
    );
    assert_eq!(rig.llm.seen_user_prompts.lock().unwrap().len(), 1);
    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].status, HistoryStatus::Delivered);
    assert_eq!(history[0].blocked_by, None);
    assert!(
        !history[0].sensitive,
        "the menu hides an ordinary dictation"
    );
    rig.engine.shutdown().unwrap();
    let log = rig.log();
    let doubt = "look=key_down field=unsure why=element_unknown holder=unknown role=AXScrollArea";
    assert!(log.contains(doubt), "{log}");
    assert!(log.contains("look=release field=ordinary"), "{log}");
    for kept_out in ["report", "friday"] {
        assert!(!log.contains(kept_out), "the log holds {kept_out:?}");
    }
}

#[test]
fn a_moment_of_doubt_at_key_down_leaves_the_app_its_style() {
    let rig = rig_in_front_of(
        "doubt-style",
        "um can you send the report",
        "com.apple.Terminal",
        "Terminal",
    );
    rig.front_app.set_in_doubt();
    hold_through_the_looks(&rig, || rig.front_app.set_secure(false), || {});
    assert_eq!(
        style_choices(&rig)[0].style.as_ref().unwrap().rule,
        "terminals"
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].style.as_ref().unwrap().rule, "terminals");
    assert!(!history[0].sensitive);

    // The doubt stays to the end: the selected mode wrote it, as for a password field.
    let rig = rig_in_front_of(
        "doubt-style-stays",
        "um can you send the report",
        "com.apple.Terminal",
        "Terminal",
    );
    rig.front_app.set_in_doubt();
    hold_through_the_looks(&rig, || {}, || {});
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());
    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].style, None);
    assert_eq!(history[0].mode, ModeId::clean());
}

#[test]
fn a_doubt_the_paste_takes_back_lets_the_words_through_without_the_language_model() {
    let rig = rig_with_a_chat_box("doubt-paste");
    hold_through_the_looks(
        &rig,
        || rig.front_app.set_in_doubt(),
        || rig.front_app.set_secure(false),
    );

    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Send the report on friday."]
    );
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());
    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].status, HistoryStatus::Delivered);
    assert!(
        !history[0].sensitive,
        "the menu hides an ordinary dictation"
    );
}

#[test]
fn a_field_that_is_not_ordinary_to_the_end_gets_nothing_and_the_app_says_why() {
    // It does not matter that an earlier look found an ordinary field: the last one is about the
    // field that gets the words.
    let doubt: (fn(&FakeFrontApp), _, _) = (FakeFrontApp::set_in_doubt, "An app", "field=unsure");
    let panel: (fn(&FakeFrontApp), _, _) = (
        FakeFrontApp::set_under_a_panel,
        "1Password",
        "field=password why=other_window holder=other_app",
    );
    for (ordinary_first, (set, blocked_by, logged)) in
        [(false, doubt), (true, doubt), (false, panel), (true, panel)]
    {
        let rig = rig_with_a_chat_box("doubt-stays");
        if !ordinary_first {
            set(&rig.front_app);
        }
        hold_through_the_looks(&rig, || set(&rig.front_app), || {});

        assert!(rig.injector.pasted.lock().unwrap().is_empty());
        assert_eq!(*rig.injector.clipboard.lock().unwrap(), None);
        assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());
        assert!(wait_count(&rig, 1, |e| matches!(
            e,
            ObservedEvent::Error(InflectError::Deliver(said))
                if *said == format!("{blocked_by} is blocking typing.")
        )));
        let history = rig.engine.history().unwrap();
        assert_eq!(history[0].final_text, "Send the report on friday.");
        assert_eq!(
            history[0].status,
            HistoryStatus::NotPasted(NotPastedReason::SecureField)
        );
        assert_eq!(history[0].blocked_by.as_deref(), Some(blocked_by));
        assert!(history[0].sensitive);
        rig.engine.shutdown().unwrap();
        let log = rig.log();
        assert!(log.contains(logged), "{log}");
        assert!(!log.contains("1Password"), "{log}");
    }
}

#[test]
fn a_password_field_seen_once_is_not_taken_back_by_an_ordinary_one() {
    for set in [
        (|app| app.set_secure(true)) as fn(&FakeFrontApp),
        FakeFrontApp::set_under_a_panel,
    ] {
        let rig = rig_with_a_chat_box("doubt-certain");
        set(&rig.front_app);
        hold_through_the_looks(&rig, || rig.front_app.set_secure(false), || {});

        assert_eq!(rig.injector.pasted.lock().unwrap().len(), 1);
        assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());
        assert!(rig.engine.history().unwrap()[0].sensitive);
    }
}

#[test]
fn refused_words_reach_the_app_when_history_does_not_keep_them() {
    let rig = rig_with_a_chat_box("doubt-history-off");
    with_settings(&rig, |s| s.history.enabled = false);
    rig.front_app.set_in_doubt();
    hold_through_the_looks(&rig, || {}, || {});

    let events = rig.observer.events.lock().unwrap();
    let unsaved: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            ObservedEvent::Unsaved(entry) => Some(entry),
            _ => None,
        })
        .collect();
    assert_eq!(unsaved.len(), 1);
    assert_eq!(unsaved[0].final_text, "Send the report on friday.");
    assert_eq!(
        unsaved[0].blocked_by.as_deref(),
        Some(copy::BLOCKED_BY_UNKNOWN)
    );
    assert!(!events.iter().any(is_saved));
}

#[test]
fn with_paste_off_a_password_field_in_front_does_not_stop_the_rewrite() {
    // Words for the clipboard never go into the focused field, so the field does not make them
    // secret: they are copied as usual, and rewritten as the mode asks.
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models(
        "secure-clipboard-llm",
        "send the report on friday",
        models,
        true,
    );
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::professional();
    settings.paste = PasteBehavior {
        paste_at_cursor: false,
        restore_clipboard: false,
    };
    rig.engine.update_settings(settings).unwrap();
    *rig.llm.response.lock().unwrap() = Ok("Send the report on Friday.".to_owned());
    rig.front_app.set_secure(true);

    press(&rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));

    assert_eq!(rig.llm.seen_user_prompts.lock().unwrap().len(), 1);
    assert_eq!(
        rig.injector.clipboard.lock().unwrap().as_deref(),
        Some("Send the report on Friday.")
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].status, HistoryStatus::Delivered);
    assert!(
        !history[0].sensitive,
        "words for the clipboard are kept out of the menu"
    );
    rig.engine.shutdown().unwrap();
}

#[test]
fn observer_reentering_engine_from_callback_does_not_deadlock() {
    struct ReentrantObserver {
        engine: Mutex<Option<Engine>>,
        reentered: AtomicBool,
        done: Arc<(Mutex<bool>, Condvar)>,
    }

    impl EngineObserver for ReentrantObserver {
        fn on_status_changed(&self, status: EngineStatus) {
            if matches!(status, EngineStatus::Recording { .. })
                && let Some(engine) = self.engine.lock().unwrap().as_ref()
            {
                let _ = engine.status();
                let _ = engine.settings();
                let _ = engine.cancel_dictation();
                self.reentered.store(true, Ordering::SeqCst);
                let (lock, cvar) = &*self.done;
                *lock.lock().unwrap() = true;
                cvar.notify_all();
            }
        }
        fn on_audio_level(&self, _level: AudioLevel) {}
        fn on_partial_text(&self, _text: String) {}
        fn on_dictation_finished(&self, _entry: HistoryEntry) {}
        fn on_download_progress(&self, _progress: DownloadProgress) {}
        fn on_error(&self, _error: InflectError) {}
    }

    let paths = temp_paths("reentrant");
    let audio = FakeAudioControl::new();
    let stt = FakeSttControl::new("hi");
    let hotkey = FakeHotkeyControl::new();
    let models = FakeModelRepo::with_installed("cohere-nano");
    let adapters = EngineAdapters {
        audio: audio.build(),
        stt: stt.build(),
        hotkey: hotkey.build(),
        injector: FakeInjectorControl::new().build(),
        permissions: Box::new(FakePermissions::granted_all()),
        front_app: Box::new(FakeFrontApp::normal()),
        secrets: Box::new(FakeSecretStore::default()),
        llm_factory: Arc::new(FakeLlmBehavior::immediate("ok")),
        models: Arc::new(models),
        memory: Box::new(inflect_core::UnknownMemory),
    };
    let engine = Engine::with_adapters(paths.clone(), adapters).unwrap();
    engine.select_model(&ModelId::new("cohere-nano")).unwrap();
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let obs = Arc::new(ReentrantObserver {
        engine: Mutex::new(Some(engine.clone())),
        reentered: AtomicBool::new(false),
        done: done.clone(),
    });
    engine.set_observer(Some(obs.clone()));
    engine.start().unwrap();

    engine.begin_dictation(RecordingTrigger::HandsFree).unwrap();

    let (lock, cvar) = &*done;
    let mut finished = lock.lock().unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !*finished {
        let now = Instant::now();
        assert!(now < deadline, "observer re-entrancy deadlocked");
        let (guard, _) = cvar.wait_timeout(finished, deadline - now).unwrap();
        finished = guard;
    }
    assert!(obs.reentered.load(Ordering::SeqCst));
    // Drop extra handle stored inside observer before shutdown.
    *obs.engine.lock().unwrap() = None;
    engine.shutdown().unwrap();
    let _ = fs::remove_dir_all(paths.root());
}

#[test]
fn shutdown_while_recording_stops_capture_and_unloads_model() {
    let rig = Rig::new("shutdown-recording", "in flight");
    rig.audio.push_chunk(speech_samples(4_000));

    rig.engine
        .begin_dictation(RecordingTrigger::HandsFree)
        .unwrap();
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    assert!(rig.audio.is_capturing.load(Ordering::SeqCst));

    rig.engine.shutdown().unwrap();
    assert!(!rig.audio.is_capturing.load(Ordering::SeqCst));
    assert!(rig.audio.stop_count.load(Ordering::SeqCst) >= 1);
    assert!(!rig.stt.loaded.load(Ordering::SeqCst));
    assert!(!rig.hotkey.started.load(Ordering::SeqCst));
}

#[test]
fn idle_unload_unloads_model_after_configured_period() {
    let rig = Rig::new("idle-unload", "unload me");
    let mut settings = rig.engine.settings();
    settings.warm = WarmPolicy {
        unload_after_idle_secs: Some(1),
        preroll_ms: 250,
    };
    rig.engine.update_settings(settings).unwrap();

    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));

    assert!(rig.engine.is_model_loaded());
    // Wait up to 2.5 seconds for the 1-second idle unload deadline to fire.
    let deadline = Instant::now() + Duration::from_millis(2_500);
    while rig.engine.is_model_loaded() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !rig.engine.is_model_loaded(),
        "expected speech model to unload after 1s idle"
    );
    assert!(rig.stt.unload_count.load(Ordering::SeqCst) >= 1);
}

#[test]
fn management_apis_modes_vocab_learn_providers_models_permissions_and_transcribe_file() {
    let rig = Rig::new("management-apis", "open cloud notes");

    // 1. Modes CRUD.
    let custom = rig
        .engine
        .create_mode(Mode {
            id: ModeId::new("email"),
            name: "Email".to_owned(),
            kind: ModeKind::Custom {
                instructions: "Sign politely".to_owned(),
            },
            polish: PolishBackend::Rules,
        })
        .unwrap();
    assert_eq!(custom.name, "Email");
    let updated = rig
        .engine
        .update_mode(Mode {
            name: "Work Email".to_owned(),
            ..custom
        })
        .unwrap();
    assert_eq!(updated.name, "Work Email");
    rig.engine.delete_mode(&ModeId::new("email")).unwrap();
    assert!(
        !rig.engine
            .list_modes()
            .iter()
            .any(|m| m.id.as_str() == "email")
    );

    // 2. Vocab CRUD + learn from correction on a history entry.
    let v = rig
        .engine
        .create_vocab(VocabEntry {
            id: VocabId::new(""),
            term: "NoteSector".to_owned(),
            heard_as: vec!["note secret".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .unwrap();
    assert!(!v.id.as_str().is_empty());
    let mut v_edit = v.clone();
    v_edit.hits = 2;
    rig.engine.update_vocab(v_edit).unwrap();
    assert_eq!(rig.engine.list_vocab().unwrap()[0].hits, 2);

    // Record a dictation so we have a history entry to learn from.
    rig.audio.push_chunk(speech_samples(3_200));
    rig.engine
        .begin_dictation(RecordingTrigger::HandsFree)
        .unwrap();
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.engine.end_dictation().unwrap();
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    let hist = rig
        .engine
        .query_history(&HistoryQuery {
            search: Some("cloud".to_owned()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hist.len(), 1);

    let learned = rig
        .engine
        .learn_from_correction(&hist[0].id, "Open Claude notes")
        .unwrap()
        .expect("should learn Claude correction");
    assert_eq!(learned.term, "Claude");
    assert_eq!(learned.source, VocabSource::Learned);
    assert!(rig.engine.delete_vocab(&v.id).unwrap());

    // 3. History delete, pause, clear.
    with_settings(&rig, |s| s.history.enabled = false);
    assert!(!rig.engine.settings().history.enabled);
    assert!(rig.engine.delete_history_entry(&hist[0].id).unwrap());
    rig.engine.clear_history().unwrap();
    assert!(rig.engine.history().unwrap().is_empty());

    // 4. Providers CRUD + secrets + test connection verdict.
    let key_ref = SecretRef::new("provider:openai");
    rig.engine
        .set_provider_api_key(&key_ref, "sk-test-secret")
        .unwrap();
    assert!(rig.engine.has_provider_api_key(&key_ref).unwrap());
    assert_eq!(
        rig.secrets.get(&key_ref).unwrap().as_deref(),
        Some("sk-test-secret")
    );
    let prov = rig
        .engine
        .create_provider(ProviderConfig {
            id: ProviderId::new("openai"),
            name: "OpenAI".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: "https://api.openai.com/v1".to_owned(),
                model: "gpt-4o-mini".to_owned(),
                key: Some(key_ref.clone()),
            },
        })
        .unwrap();
    let verdict = rig.engine.test_provider(&prov.id).unwrap();
    assert_eq!(verdict, ConnectionVerdict::Works);
    let prov2 = rig
        .engine
        .update_provider(ProviderConfig {
            name: "OpenAI Prod".to_owned(),
            ..prov
        })
        .unwrap();
    assert_eq!(prov2.name, "OpenAI Prod");
    let same_key = ProviderConfig {
        id: ProviderId::new("openai-2"),
        ..prov2.clone()
    };
    rig.engine.create_provider(same_key.clone()).unwrap();
    rig.engine.delete_provider(&prov2.id).unwrap();
    assert!(rig.engine.has_provider_api_key(&key_ref).unwrap());
    rig.engine.delete_provider(&same_key.id).unwrap();
    assert!(!rig.engine.has_provider_api_key(&key_ref).unwrap());

    // 5. Models: lookup/add HF link, download with progress + cancel, disk usage, delete.
    let hf_repo = rig
        .engine
        .lookup_huggingface_model(
            "https://huggingface.co/example/tiny-whisper-gguf/blob/main/tiny.gguf",
        )
        .unwrap();
    assert_eq!(hf_repo.candidates.len(), 1);
    let hf_installed = rig
        .engine
        .add_huggingface_model(
            "https://huggingface.co/example/tiny-whisper-gguf/blob/main/tiny.gguf",
            Some(ModelKind::Speech),
        )
        .unwrap();
    let hf_spec = hf_installed.spec.clone();
    assert!(
        rig.engine
            .installed_models()
            .unwrap()
            .iter()
            .any(|m| m.spec.id == hf_spec.id)
    );
    assert!(rig.engine.model_disk_usage().unwrap().total_bytes > 0);
    rig.engine.delete_model(&hf_spec.id).unwrap();

    let pull_gate = Gate::closed();
    let (pull_tx, pull_rx) = mpsc::channel();
    *rig.models.pull_gate.lock().unwrap() = Some(pull_gate.clone());
    *rig.models.pull_started.lock().unwrap() = Some(pull_tx);
    rig.engine
        .start_model_spec_download(hf_spec.clone())
        .unwrap();
    pull_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("download started");
    assert!(rig.engine.cancel_model_download(&hf_spec.id).unwrap());
    pull_gate.open();
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| {
            matches!(
                e,
                ObservedEvent::Download(DownloadProgress {
                    phase: DownloadPhase::Failed { .. },
                    ..
                })
            )
        })
    }));

    // Complete a real download without cancel, then select and delete.
    *rig.models.pull_gate.lock().unwrap() = None;
    rig.engine
        .start_model_spec_download(hf_spec.clone())
        .unwrap();
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .filter(|e| {
                matches!(
                    e,
                    ObservedEvent::Download(DownloadProgress {
                        model_id,
                        phase: DownloadPhase::Completed,
                        ..
                    }) if model_id == &hf_spec.id
                )
            })
            .count()
            >= 2
    }));
    rig.engine.select_model(&hf_spec.id).unwrap();
    assert_eq!(
        rig.engine.settings().speech_model.as_ref(),
        Some(&hf_spec.id)
    );
    rig.engine.delete_model(&hf_spec.id).unwrap();
    assert!(rig.engine.settings().speech_model.is_none());

    // 6. Permissions (including open_settings) & microphones.
    rig.permissions
        .set(PermissionKind::Microphone, PermissionState::NotDetermined);
    assert_eq!(
        rig.engine.check_permission(PermissionKind::Microphone),
        PermissionState::NotDetermined
    );
    rig.engine
        .open_permission_settings(PermissionKind::Accessibility)
        .unwrap();
    assert_eq!(
        rig.permissions.opened_settings.lock().unwrap().as_slice(),
        [PermissionKind::Accessibility]
    );
    assert_eq!(
        rig.engine
            .request_permission(PermissionKind::Microphone)
            .unwrap(),
        PermissionState::Granted
    );
    let mics = rig.engine.list_microphones().unwrap();
    assert_eq!(mics.len(), 1);
    assert_eq!(mics[0].name, "Built-in Mic");

    // 7. transcribe_file with a real WAV file; Raw mode still applies learned vocabulary.
    rig.engine
        .select_model(&ModelId::new("cohere-nano"))
        .unwrap();
    let wav_path = rig.paths.root().join("sample.wav");
    write_wav_16k_mono(&wav_path, &speech_samples(4_000)).unwrap();
    let run = rig
        .engine
        .transcribe_file(&wav_path, None, Some(&ModeId::raw()))
        .unwrap();
    assert_eq!(run.raw_text, "open cloud notes");
    assert_eq!(run.final_text, "open Claude notes");
    assert!(run.timings.stt_ms.is_some());
    assert!(run.timings.polish_ms.is_some());
}

#[test]
fn local_llm_warms_on_key_down_runs_vocab_before_and_after_llm_records_hits_and_unloads() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models(
        "local-llm-warm",
        "um open note secret and check note secret errors",
        models,
        true,
    );

    let vocab = rig
        .engine
        .create_vocab(VocabEntry {
            id: VocabId::new("v-note"),
            term: "NoteSector".to_owned(),
            heard_as: vec!["note secret".to_owned(), "note sector".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .unwrap();
    assert_eq!(vocab.hits, 0);

    let mut settings = rig.engine.settings();
    settings.mode = ModeId::professional();
    rig.engine.update_settings(settings).unwrap();

    // The model split one of the names again. The pass after it must put it back.
    *rig.llm.response.lock().unwrap() =
        Ok("Open NoteSector and check note sector errors.".to_owned());

    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));

    let warm_deadline = Instant::now() + Duration::from_secs(2);
    while rig.llm.warm_count.load(Ordering::SeqCst) == 0 && Instant::now() < warm_deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        rig.llm.warm_count.load(Ordering::SeqCst) >= 1,
        "expected local LLM to start warming on key down"
    );

    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));

    let prompts = rig.llm.seen_user_prompts.lock().unwrap();
    assert_eq!(prompts.len(), 1);
    assert!(
        prompts[0].contains("NoteSector"),
        "expected pre-LLM vocab in prompt, got: {}",
        prompts[0]
    );
    drop(prompts);

    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Open NoteSector and check NoteSector errors."]
    );

    let updated_vocab = rig.engine.list_vocab().unwrap();
    assert_eq!(updated_vocab[0].hits, 2);

    rig.engine.shutdown().unwrap();
    assert!(
        rig.llm.unload_count.load(Ordering::SeqCst) >= 1,
        "expected local LLM to unload on shutdown"
    );
}

#[test]
fn local_llm_is_given_the_mode_instructions_while_the_key_is_held() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models("local-llm-prime", "send the report on friday", models, true);
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::professional();
    rig.engine.update_settings(settings).unwrap();
    *rig.llm.response.lock().unwrap() = Ok("Send the report on Friday.".to_owned());

    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));

    // The key is still down. Nothing has been transcribed yet.
    let deadline = Instant::now() + Duration::from_secs(2);
    while rig.llm.primed_with.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let primed = rig.llm.primed_with.lock().unwrap().clone();
    assert_eq!(
        primed.len(),
        1,
        "expected one read-ahead while the key is held"
    );
    assert!(
        primed[0].system_prompt.contains("Mode: Professional"),
        "expected the mode instructions, got: {}",
        primed[0].system_prompt
    );
    assert!(
        !primed[0].user_prompt.contains("report"),
        "the read-ahead cannot hold words nobody has transcribed yet"
    );
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());

    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));

    // The request after release opens with exactly what was read ahead.
    let primed = rig.llm.primed_with.lock().unwrap().clone();
    assert_eq!(primed.len(), 1);
    assert_eq!(rig.llm.seen_user_prompts.lock().unwrap().len(), 1);
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Send the report on Friday."]
    );
    rig.engine.shutdown().unwrap();
}

#[test]
fn clean_mode_never_waits_when_local_model_is_unloaded_or_busy() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models(
        "clean-no-cold-wait",
        "deploy those temp those workers that we named on Monday",
        models,
        true,
    );
    *rig.llm.response.lock().unwrap() =
        Ok("Deploy those workers that we named on Monday".to_owned());
    // Model is not loaded yet.
    rig.llm.ready_now.store(false, Ordering::SeqCst);

    let started = Instant::now();
    let run = rig
        .engine
        .polish_text(
            "deploy those temp those workers that we named on Monday",
            Some(&ModeId::clean()),
            None,
        )
        .unwrap();
    assert!(!run.used_llm);
    assert_eq!(
        run.final_text,
        "Deploy those temp those workers that we named on Monday"
    );
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "Clean waited on unloaded model: {:?}",
        started.elapsed()
    );
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());

    // Background warm + prime should run once (default unload_after_idle_secs is 300s).
    let deadline = Instant::now() + Duration::from_secs(2);
    while rig.llm.primed_with.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(rig.llm.warm_count.load(Ordering::SeqCst), 1);
    assert_eq!(rig.llm.primed_with.lock().unwrap().len(), 1);

    // Model is loaded but busy (`ready_now = false`, `worker_pid = Some(...)`): paste rules
    // immediately.
    *rig.llm.fake_pid.lock().unwrap() = Some(42_424);
    rig.llm.alive.store(true, Ordering::SeqCst);
    rig.llm.ready_now.store(false, Ordering::SeqCst);

    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    let release_at = Instant::now();
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    assert!(release_at.elapsed() < Duration::from_millis(200));
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Deploy those temp those workers that we named on Monday"]
    );
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());

    // Respect `unload_after_idle_secs == Some(0)`: never kick off background warm when unloaded.
    let mut settings = rig.engine.settings();
    settings.warm.unload_after_idle_secs = Some(0);
    rig.engine.update_settings(settings).unwrap();
    rig.llm.alive.store(false, Ordering::SeqCst);
    rig.llm.ready_now.store(false, Ordering::SeqCst);
    let warm_before = rig.llm.warm_count.load(Ordering::SeqCst);
    let run2 = rig
        .engine
        .polish_text(
            "deploy those temp those workers that we named on Monday",
            Some(&ModeId::clean()),
            None,
        )
        .unwrap();
    assert!(!run2.used_llm);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.llm.warm_count.load(Ordering::SeqCst), warm_before);

    rig.engine.shutdown().unwrap();
}

#[test]
fn clean_mode_caps_warm_local_model_pass_and_cancels_on_timeout() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models(
        "clean-short-cap",
        "deploy those temp those workers that we named on Monday",
        models,
        true,
    );
    // Large general llm_timeout_ms (2500 ms), slow model (2000 ms): Clean must cut off at its
    // short cap (400 ms) and paste rules text instead of waiting 2000..2500 ms.
    let mut settings = rig.engine.settings();
    settings.llm_timeout_ms = 2_500;
    rig.engine.update_settings(settings).unwrap();
    *rig.llm.delay.lock().unwrap() = Duration::from_millis(2_000);
    *rig.llm.response.lock().unwrap() =
        Ok("Deploy those workers that we named on Monday".to_owned());

    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    let release_at = Instant::now();
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(5), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));
    let live_elapsed = release_at.elapsed();
    assert!(
        live_elapsed < Duration::from_millis(1_500),
        "Clean live dictation exceeded short cap: {live_elapsed:?}"
    );
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        ["Deploy those temp those workers that we named on Monday"]
    );
    assert!(rig.llm.cancel_count.load(Ordering::SeqCst) >= 1);

    rig.engine.shutdown().unwrap();
}

#[test]
fn clean_mode_does_not_drop_cached_provider_for_other_modes() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models("clean-cache-coexist", "send the report", models, true);

    // Configure an alternate local provider and a remote provider, each bound to its own mode.
    let alt_local_id = ProviderId::new("local-alt");
    let remote_id = ProviderId::new("remote-api");
    let alt_local_mode_id = ModeId::new("custom-local");
    let remote_mode_id = ModeId::new("custom-remote");
    let mut settings = rig.engine.settings();
    settings.providers.push(ProviderConfig {
        id: alt_local_id.clone(),
        name: "Alt Local".to_owned(),
        kind: ProviderKind::LocalLlama {
            model: ModelId::new("/fake/alt-local.gguf"),
        },
    });
    settings.providers.push(ProviderConfig {
        id: remote_id.clone(),
        name: "Remote API".to_owned(),
        kind: ProviderKind::OpenAiCompatible {
            base_url: "https://example.invalid/v1".to_owned(),
            model: "test-model".to_owned(),
            key: None,
        },
    });
    settings.modes.push(Mode {
        id: alt_local_mode_id.clone(),
        name: "Custom Local".to_owned(),
        kind: ModeKind::Professional,
        polish: PolishBackend::Llm(alt_local_id),
    });
    settings.modes.push(Mode {
        id: remote_mode_id.clone(),
        name: "Custom Remote".to_owned(),
        kind: ModeKind::Professional,
        polish: PolishBackend::Llm(remote_id),
    });
    rig.engine.update_settings(settings).unwrap();

    // 1. Alternate between Custom Local (different LocalLlama provider) and Clean: Clean reuses
    //    the already-cached local provider instead of unloading and forcing a reload.
    *rig.llm.response.lock().unwrap() = Ok("Send the report.".to_owned());
    let _ = rig
        .engine
        .polish_text("send the report", Some(&alt_local_mode_id), None)
        .unwrap();
    assert_eq!(rig.llm.build_count.load(Ordering::SeqCst), 1);
    assert_eq!(rig.llm.unload_count.load(Ordering::SeqCst), 0);

    *rig.llm.response.lock().unwrap() =
        Ok("Deploy those workers that we named on Monday".to_owned());
    let clean_run = rig
        .engine
        .polish_text(
            "deploy those temp those workers that we named on Monday",
            Some(&ModeId::clean()),
            None,
        )
        .unwrap();
    assert!(clean_run.used_llm);
    assert_eq!(rig.llm.build_count.load(Ordering::SeqCst), 1);
    assert_eq!(rig.llm.unload_count.load(Ordering::SeqCst), 0);

    // 2. Alternate between Custom Remote and Clean: remote and local providers occupy separate
    //    cache slots, so neither evicts or unloads the other.
    *rig.llm.response.lock().unwrap() = Ok("Send the report.".to_owned());
    let _ = rig
        .engine
        .polish_text("send the report", Some(&remote_mode_id), None)
        .unwrap();
    assert_eq!(rig.llm.build_count.load(Ordering::SeqCst), 2);
    assert_eq!(rig.llm.unload_count.load(Ordering::SeqCst), 0);

    *rig.llm.response.lock().unwrap() =
        Ok("Deploy those workers that we named on Monday".to_owned());
    let clean_run2 = rig
        .engine
        .polish_text(
            "deploy those temp those workers that we named on Monday",
            Some(&ModeId::clean()),
            None,
        )
        .unwrap();
    assert!(clean_run2.used_llm);
    assert_eq!(rig.llm.build_count.load(Ordering::SeqCst), 2);
    assert_eq!(rig.llm.unload_count.load(Ordering::SeqCst), 0);

    *rig.llm.response.lock().unwrap() = Ok("Send the report.".to_owned());
    let _ = rig
        .engine
        .polish_text("send the report", Some(&remote_mode_id), None)
        .unwrap();
    assert_eq!(rig.llm.build_count.load(Ordering::SeqCst), 2);
    assert_eq!(rig.llm.unload_count.load(Ordering::SeqCst), 0);

    rig.engine.shutdown().unwrap();
}

#[test]
fn professional_mode_falls_back_to_rules_when_no_local_llm_is_installed() {
    let rig = Rig::new("pro-rules-fallback", "um open note secret now");
    rig.engine
        .create_vocab(VocabEntry {
            id: VocabId::new("v-note"),
            term: "NoteSector".to_owned(),
            heard_as: vec!["note secret".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .unwrap();

    let run = rig
        .engine
        .polish_text(
            "um open note secret now",
            Some(&ModeId::professional()),
            None,
        )
        .unwrap();
    assert!(!run.used_llm);
    assert_eq!(run.final_text, "Open NoteSector now.");
    assert_eq!(rig.engine.list_vocab().unwrap()[0].hits, 1);
}

/// What the newest History entry says about its rewrite.
fn newest_rewrite(rig: &Rig) -> Option<Rewrite> {
    rig.engine.history().unwrap()[0].rewrite.clone()
}

fn select_mode(rig: &Rig, mode: ModeId) {
    let mut settings = rig.engine.settings();
    settings.mode = mode;
    rig.engine.update_settings(settings).unwrap();
}

/// Prompt with "Built-in model" picked for it in Modes. Word rules write it otherwise.
fn select_prompt_by_a_model(rig: &Rig) {
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::prompt();
    for mode in &mut settings.modes {
        if mode.kind == ModeKind::Prompt {
            mode.polish = PolishBackend::Llm(ProviderId::local());
        }
    }
    rig.engine.update_settings(settings).unwrap();
}

fn fell_back_lines(rig: &Rig) -> Vec<String> {
    rig.log()
        .lines()
        .filter(|line| line.contains("event=dictation.rewrite_fell_back"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_rewrite_with_no_language_model_installed_says_so_in_history_and_in_the_log() {
    let missing = Some(Rewrite::here(RewriteOutcome::NoModel));
    let own = ModeId::new("haiku");
    for (label, selected, app, said) in [
        ("no-llm-own-mode", own.clone(), "com.apple.Notes", missing),
        // Word rules write the built-in modes, so nothing is missing.
        (
            "no-llm-selected",
            ModeId::professional(),
            "com.apple.Notes",
            None,
        ),
        ("no-llm-rule", ModeId::clean(), "com.apple.mail", None),
        ("no-llm-prompt", ModeId::clean(), "com.apple.Terminal", None),
    ] {
        let rig = Rig::logged(label, "um the harbour tour starts at nine");
        rig.engine
            .create_mode(Mode {
                id: own.clone(),
                name: "Haiku".to_owned(),
                kind: ModeKind::Custom {
                    instructions: "Write it as a haiku.".to_owned(),
                },
                polish: PolishBackend::Llm(ProviderId::local()),
            })
            .unwrap();
        select_mode(&rig, selected);
        turn_app_styles_on(&rig);
        rig.front_app.set_app(app, "An app", None);
        hold_and_release(&rig);

        assert_eq!(newest_rewrite(&rig), said, "{label}");
        rig.engine.shutdown().unwrap();
        let lines = fell_back_lines(&rig);
        assert_eq!(
            lines.len(),
            usize::from(said.is_some()),
            "{label}: {lines:?}"
        );
        assert!(lines.iter().all(|line| line.ends_with(" reason=no_model")));
        assert!(!rig.log().contains("harbour"), "the log holds the words");
    }
}

#[test]
fn history_keeps_how_the_rewrite_on_this_computer_went() {
    for (label, answer, outcome) in [
        (
            "rewrite-used",
            Ok("The harbour tour starts at nine."),
            RewriteOutcome::Used,
        ),
        (
            "rewrite-refused",
            Ok("Sure! Here is the edited text: The harbour tour starts at nine."),
            RewriteOutcome::Refused("preamble_or_meta".to_owned()),
        ),
        (
            "rewrite-error",
            Err(InflectError::Llm("helper went away".to_owned())),
            RewriteOutcome::ModelError,
        ),
    ] {
        let models = FakeModelRepo::with_installed("cohere-nano");
        models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
        let rig = Rig::with_models(label, "um the harbour tour starts at nine", models, true);
        select_mode(&rig, ModeId::professional());
        *rig.llm.response.lock().unwrap() = answer.map(str::to_owned);
        hold_and_release(&rig);
        assert_eq!(
            newest_rewrite(&rig),
            Some(Rewrite::here(outcome)),
            "{label}"
        );
    }
}

#[test]
fn a_rewrite_that_misses_its_time_is_kept_as_too_slow_and_logged() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::build(
        temp_paths("rewrite-slow"),
        "um the harbour tour starts at nine",
        models,
        true,
        LogMode::File,
    );
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::professional();
    settings.llm_timeout_ms = 60;
    rig.engine.update_settings(settings).unwrap();
    *rig.llm.delay.lock().unwrap() = Duration::from_millis(500);
    hold_and_release(&rig);

    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite::here(RewriteOutcome::TooSlow))
    );
    rig.engine.shutdown().unwrap();
    let lines = fell_back_lines(&rig);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].ends_with(" reason=too_slow"), "{}", lines[0]);
}

#[test]
fn history_tells_a_rewrite_by_a_connected_service_from_one_on_this_computer() {
    let rig = Rig::new("rewrite-service", "um the harbour tour starts at nine");
    rig.engine
        .create_provider(ProviderConfig {
            id: ProviderId::new("service"),
            name: "Service".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: "https://invalid.invalid".to_owned(),
                model: "remote".to_owned(),
                key: None,
            },
        })
        .unwrap();
    let mode = ModeId::new("pro-service");
    rig.engine
        .create_mode(Mode {
            id: mode.clone(),
            name: "Pro service".to_owned(),
            kind: ModeKind::Professional,
            polish: PolishBackend::Llm(ProviderId::new("service")),
        })
        .unwrap();
    select_mode(&rig, mode);
    *rig.llm.response.lock().unwrap() = Ok("The harbour tour starts at nine.".to_owned());
    hold_and_release(&rig);
    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite {
            outcome: RewriteOutcome::Used,
            service: true,
        })
    );
}

const FIRST_PIECE: &str =
    "A lot of people open the export page every day and then they wait there for the file.";
const SECOND_PIECE: &str =
    "A lot of them give up before it ends, so we should show how much is left to do.";
const LAST_PIECE: &str = "A lot of that time is the network.";

fn many(text: &str) -> String {
    text.replace("A lot of", "Much of")
}

/// As `many`, and never done with the last piece in time.
fn many_but_slow_at_the_end(text: &str) -> String {
    if text == LAST_PIECE {
        std::thread::sleep(Duration::from_millis(1_500));
    }
    many(text)
}

/// The recommended language model, and one made for dictation.
const SMALL: &str = "qwen2.5-1.5b-instruct-q4_k_m";
const DICTATION: &str = "openwhispr-text-edit-0.8b-v1-q4_k_m";

fn rig_with_a_model(label: &str, transcript: &str, mode: ModeId) -> Rig {
    rig_with_the_models(label, transcript, mode, &[SMALL])
}

fn rig_with_the_models(label: &str, transcript: &str, mode: ModeId, llms: &[&str]) -> Rig {
    let models = FakeModelRepo::with_installed("cohere-nano");
    for llm in llms {
        models.add_installed_llm(llm, *llm == SMALL);
    }
    let rig = Rig::with_models(label, transcript, models, true);
    if mode == ModeId::prompt() {
        select_prompt_by_a_model(&rig);
    } else {
        select_mode(&rig, mode);
    }
    rig
}

/// What the model was asked about, in order.
fn asked(rig: &Rig) -> Vec<String> {
    let prompts = rig.llm.seen_user_prompts.lock().unwrap();
    prompts.iter().map(|p| asked_about(p).to_owned()).collect()
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Speaks the first two pieces, pauses, and speaks the last.
fn speak_in_pieces(rig: &Rig) {
    press(rig, speech_samples(3_200));
    let two = format!("{FIRST_PIECE} {SECOND_PIECE}");
    rig.stt.settle(&two);
    wait_until("no piece was edited while the key was held", || {
        !asked(rig).is_empty()
    });
    rig.stt.go_on(&format!("{two} A lot"));
    wait_until("speech that went on stopped the second piece", || {
        asked(rig).len() == 2
    });
}

fn release(rig: &Rig) -> Duration {
    let at = Instant::now();
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    at.elapsed()
}

#[test]
fn pieces_edited_while_the_key_is_held_are_not_asked_about_again() {
    let said = [FIRST_PIECE, SECOND_PIECE, LAST_PIECE].join(" ");
    let rig = rig_with_a_model("pieces-ahead", &said, ModeId::professional());
    *rig.llm.edit.lock().unwrap() = Some(many);
    speak_in_pieces(&rig);
    release(&rig);

    assert_eq!(asked(&rig), [FIRST_PIECE, SECOND_PIECE, LAST_PIECE]);
    assert_eq!(rig.llm.cancel_count.load(Ordering::SeqCst), 0);
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [many(&said)]
    );
    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite::here(RewriteOutcome::Used))
    );
}

#[test]
fn pieces_that_are_done_go_out_when_the_last_one_misses_its_time() {
    let said = [FIRST_PIECE, SECOND_PIECE, LAST_PIECE].join(" ");
    let rig = rig_with_a_model("pieces-late", &said, ModeId::professional());
    let mut settings = rig.engine.settings();
    settings.llm_timeout_ms = 200;
    rig.engine.update_settings(settings).unwrap();
    *rig.llm.edit.lock().unwrap() = Some(many_but_slow_at_the_end);
    speak_in_pieces(&rig);
    let waited = release(&rig);

    assert!(waited < Duration::from_millis(1_000), "{waited:?}");
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [format!(
            "{} {} {LAST_PIECE}",
            many(FIRST_PIECE),
            many(SECOND_PIECE)
        )]
    );
    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite::here(RewriteOutcome::PartlyUsed))
    );
    assert!(rig.llm.cancel_count.load(Ordering::SeqCst) >= 1);
}

/// What was heard at a pause can change once more is said. An answer about the old words is not
/// used for the new ones.
#[test]
fn a_piece_the_recognizer_heard_anew_is_edited_anew() {
    let said = [FIRST_PIECE, "A lot of them give in."].join(" ");
    let rig = rig_with_a_model("pieces-heard-anew", &said, ModeId::professional());
    *rig.llm.edit.lock().unwrap() = Some(many);
    speak_in_pieces(&rig);
    release(&rig);

    assert_eq!(
        asked(&rig),
        [FIRST_PIECE, SECOND_PIECE, "A lot of them give in."]
    );
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [many(&said)]
    );
}

/// "Friday" was heard, settled and edited before the speaker took it back.
#[test]
fn a_correction_reaches_back_over_a_pause_into_a_piece_that_was_edited() {
    let first = "Many people have asked about it, so we move the big summer party to Friday.";
    let said = format!("{first} No wait, to Monday. Many of them like that.");
    let meant = "Many people have asked about it, so we move the big summer party to Monday.";
    let rig = rig_with_a_model("pieces-taken-back", &said, ModeId::professional());
    *rig.llm.edit.lock().unwrap() = Some(|text| text.to_owned());
    press(&rig, speech_samples(3_200));
    rig.stt.settle(first);
    wait_until("the first piece was not edited ahead", || {
        !asked(&rig).is_empty()
    });
    rig.stt.go_on(&format!("{first} No wait,"));
    release(&rig);

    assert_eq!(asked(&rig), [first, meant, "Many of them like that."]);
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [format!("{meant} Many of them like that.")]
    );
}

#[test]
fn a_connected_service_gets_one_request_with_the_whole_text_after_release() {
    let said = [FIRST_PIECE, SECOND_PIECE, LAST_PIECE].join(" ");
    let rig = Rig::new("service-whole", &said);
    use_remote_rewrite(&rig);
    *rig.llm.edit.lock().unwrap() = Some(many);
    press(&rig, speech_samples(3_200));
    rig.stt.settle(&said);
    assert!(wait_count(&rig, 1, is_partial));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(asked(&rig), Vec::<String>::new());
    release(&rig);
    assert_eq!(asked(&rig), [said.as_str()]);
}

const FALSE_START: &str = "Deploy those temp those workers that we named on Monday";

fn without_the_false_start(text: &str) -> String {
    text.replace("those temp ", "")
}

#[test]
fn clean_asks_about_the_messy_pieces_alone_and_only_while_there_is_time() {
    let tidy = "The export page opens at once now and it shows how much of the file is left.";
    let said = format!("{tidy} {FALSE_START}");
    let rig = rig_with_a_model("clean-pieces", &said, ModeId::clean());
    *rig.llm.edit.lock().unwrap() = Some(without_the_false_start);
    press(&rig, speech_samples(3_200));
    rig.stt.settle(&said);
    wait_until("nothing was asked while the key was held", || {
        asked(&rig).len() == 1
    });
    release(&rig);

    assert_eq!(asked(&rig), [FALSE_START]);
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [without_the_false_start(&said)]
    );
    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite::here(RewriteOutcome::Used))
    );
}

/// Clean promises no rewrite, so History is silent about a model that changed nothing.
#[test]
fn clean_says_nothing_about_a_model_that_left_the_text_alone() {
    for (label, edit) in [
        ("clean-model-copies", (|t| t.to_owned()) as Edit),
        ("clean-model-chats", |_| "Sure, here you go!".to_owned()),
    ] {
        let rig = rig_with_a_model(label, FALSE_START, ModeId::clean());
        *rig.llm.edit.lock().unwrap() = Some(edit);
        hold_and_release(&rig);
        assert_eq!(asked(&rig).len(), 1, "{label}");
        assert_eq!(
            rig.injector.pasted.lock().unwrap().as_slice(),
            [FALSE_START],
            "{label}"
        );
        assert_eq!(newest_rewrite(&rig), None, "{label}");
    }
}

/// A model made for dictation reads every piece, in the request it was made for, and only what it
/// can explain is used.
#[test]
fn a_model_made_for_dictation_is_asked_in_clean_and_professional_alone() {
    let said = "We need a one on one talk by Friday.";
    for mode in [ModeId::clean(), ModeId::professional()] {
        let rig = rig_with_the_models("made-for-dictation", said, mode.clone(), &[DICTATION]);
        *rig.llm.edit.lock().unwrap() = Some(|text| text.replace("one on one", "one-on-one"));
        hold_and_release(&rig);
        assert_eq!(asked(&rig), [said], "{mode}");
        let request = rig.llm.seen_system_prompts.lock().unwrap()[0].clone();
        assert!(
            request.starts_with("Clean up this dictated transcript."),
            "{request}"
        );
        let primed = rig.llm.primed_with.lock().unwrap()[0].system_prompt.clone();
        assert_eq!(primed, request, "{mode}");
        let pasted = rig.injector.pasted.lock().unwrap().clone();
        assert_eq!(pasted, ["We need a one-on-one talk by Friday."], "{mode}");

        *rig.llm.edit.lock().unwrap() = Some(|_| "We need a one-on-one talk.".to_owned());
        let again = rig.engine.polish_text(said, Some(&mode), None).unwrap();
        assert_eq!(again.final_text, said, "{mode}");
        rig.engine.shutdown().unwrap();
    }
    for mode in [ModeId::casual(), ModeId::raw(), ModeId::prompt()] {
        let rig = rig_with_the_models("not-made-for-this", said, mode.clone(), &[DICTATION]);
        hold_and_release(&rig);
        assert_eq!(asked(&rig), Vec::<String>::new(), "{mode}");
        rig.engine.shutdown().unwrap();
    }
}

/// The file of the model that was loaded last.
fn last_built(rig: &Rig) -> String {
    match &rig.llm.built.lock().unwrap().last().unwrap().kind {
        ProviderKind::LocalLlama { model } => model.to_string(),
        other => panic!("{other:?}"),
    }
}

/// A mode the user wrote.
fn shouted() -> Mode {
    Mode {
        id: ModeId::new("shouted"),
        name: "Shouted".to_owned(),
        kind: ModeKind::Custom {
            instructions: "Write it in capitals.".to_owned(),
        },
        polish: PolishBackend::Llm(ProviderId::local()),
    }
}

fn choose_llm(rig: &Rig, id: &str) {
    with_settings(rig, |settings| {
        settings.providers = vec![ProviderConfig {
            id: ProviderId::local(),
            name: "Local Model".to_owned(),
            kind: ProviderKind::LocalLlama {
                model: ModelId::new(id),
            },
        }];
    });
}

/// It sorts first here, and may have been chosen. Another installed model does what it cannot.
#[test]
fn a_mode_the_user_wrote_gets_a_model_that_follows_its_instructions() {
    let said = "We need a one on one talk by Friday.";
    let own = shouted();
    // It is not the recommended one either.
    const LARGE: &str = "qwen3.5-4b-q4_k_m";
    for chosen in [None, Some(DICTATION)] {
        let mode = ModeId::clean();
        let rig = rig_with_the_models("own-mode", said, mode, &[DICTATION, LARGE]);
        rig.engine.create_mode(own.clone()).unwrap();
        select_mode(&rig, own.id.clone());
        chosen.inspect(|id| choose_llm(&rig, id));
        *rig.llm.edit.lock().unwrap() = Some(str::to_uppercase);
        hold_and_release(&rig);
        let pasted = rig.injector.pasted.lock().unwrap().clone();
        assert_eq!(pasted, [said.to_uppercase()], "{chosen:?}");
        let used = Some(Rewrite::here(RewriteOutcome::Used));
        assert_eq!(newest_rewrite(&rig), used, "{chosen:?}");
        assert!(last_built(&rig).contains(LARGE), "{chosen:?}");

        // Clean takes the one that was chosen, and does not keep the one the last mode loaded.
        *rig.llm.edit.lock().unwrap() = Some(|text| text.replace("one on one", "one-on-one"));
        let run = rig
            .engine
            .polish_text(said, Some(&ModeId::clean()), None)
            .unwrap();
        let takes = chosen.unwrap_or(LARGE);
        assert!(last_built(&rig).contains(takes), "{chosen:?}");
        assert_eq!(run.used_llm, chosen.is_some(), "{chosen:?}");
        let run = rig.engine.polish_text(said, Some(&own.id), None).unwrap();
        assert!(last_built(&rig).contains(LARGE), "{chosen:?}");
        assert_eq!(run.fallback_reason, None);
        rig.engine.shutdown().unwrap();
    }
}

/// Alone, it leaves such a mode to the word rules, and History says so.
#[test]
fn a_model_made_for_dictation_alone_is_no_model_for_a_mode_the_user_wrote() {
    let said = "We need a one on one talk by Friday.";
    let rig = rig_with_the_models("own-mode-alone", said, ModeId::clean(), &[DICTATION]);
    let own = shouted();
    rig.engine.create_mode(own.clone()).unwrap();
    select_mode(&rig, own.id);
    hold_and_release(&rig);
    assert_eq!(asked(&rig), Vec::<String>::new());
    assert_eq!(rig.injector.pasted.lock().unwrap().as_slice(), [said]);
    let missing = Some(Rewrite::here(RewriteOutcome::NoModel));
    assert_eq!(newest_rewrite(&rig), missing);
}

/// On a slow computer a dictation waits for it once, and the next one goes out at once.
#[test]
fn nobody_waits_twice_for_a_model_that_is_too_slow() {
    let said = "We need a one on one talk by Friday.";
    let rig = rig_with_the_models("slow-computer", said, ModeId::clean(), &[DICTATION]);
    *rig.llm.delay.lock().unwrap() = Duration::from_secs(2);
    hold_and_release(&rig);
    assert_eq!(asked(&rig).len(), 1);
    press(&rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 2, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    let pasted = rig.injector.pasted.lock().unwrap().clone();
    assert_eq!(pasted, [said, said]);
    assert_eq!(asked(&rig).len(), 1, "{:?}", asked(&rig));
}

/// Not for a piece it was asked about before release either.
#[test]
fn nobody_waits_for_a_piece_under_way_that_would_come_too_late() {
    let said = "We need a one on one talk by Friday.";
    let mode = ModeId::professional();
    let rig = rig_with_the_models("slow-computer-ahead", said, mode, &[DICTATION]);
    let mut settings = rig.engine.settings();
    settings.llm_timeout_ms = 1_000;
    rig.engine.update_settings(settings).unwrap();
    *rig.llm.delay.lock().unwrap() = Duration::from_secs(3);
    hold_and_release(&rig);

    press(&rig, speech_samples(3_200));
    rig.stt.settle(said);
    wait_until("the piece was not asked about ahead", || {
        asked(&rig).len() == 2
    });
    let released = Instant::now();
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 2, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert!(released.elapsed() < Duration::from_millis(700));
}

/// Even when the settings give the local model's id to a service.
#[test]
fn clean_sends_no_words_to_a_connected_service() {
    let rig = Rig::new("clean-no-service", FALSE_START);
    rig.engine
        .create_provider(ProviderConfig {
            id: ProviderId::local(),
            name: "Service".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: "https://invalid.invalid".to_owned(),
                model: "remote".to_owned(),
                key: None,
            },
        })
        .unwrap();
    hold_and_release(&rig);
    let _ = rig
        .engine
        .polish_text(FALSE_START, Some(&ModeId::clean()), None)
        .unwrap();
    assert_eq!(asked(&rig), Vec::<String>::new());
}

#[test]
fn clean_asks_no_model_about_words_for_a_password_field() {
    let rig = rig_with_a_model("clean-secret", FALSE_START, ModeId::clean());
    rig.front_app.set_secure(true);
    press(&rig, speech_samples(3_200));
    rig.stt.settle(FALSE_START);
    assert!(wait_count(&rig, 1, is_partial));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, is_saved));
    assert_eq!(asked(&rig), Vec::<String>::new());
}

/// The preview in Settings and the command line show what a dictation would paste.
#[test]
fn a_text_polished_from_settings_comes_out_as_a_dictation_does() {
    let said = [FIRST_PIECE, SECOND_PIECE, LAST_PIECE].join(" ");
    let rig = rig_with_a_model("polish-as-dictated", &said, ModeId::professional());
    *rig.llm.edit.lock().unwrap() = Some(many);
    hold_and_release(&rig);
    let run = rig.engine.polish_text(&said, None, None).unwrap();
    assert_eq!(run.final_text, many(&said));
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [run.final_text]
    );
}

#[test]
fn a_local_model_that_was_deleted_gives_way_to_an_installed_one() {
    let gone = |rig: &Rig| {
        rig.engine
            .create_provider(ProviderConfig {
                id: ProviderId::local(),
                name: "Local Model".to_owned(),
                kind: ProviderKind::LocalLlama {
                    model: ModelId::new("deleted-model"),
                },
            })
            .unwrap();
        select_mode(rig, ModeId::professional());
    };
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("other-model", false);
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models("deleted-local", "send the report", models, true);
    gone(&rig);
    *rig.llm.response.lock().unwrap() = Ok("Send the report.".to_owned());
    hold_and_release(&rig);
    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite::here(RewriteOutcome::Used))
    );
    assert_eq!(
        rig.llm.built.lock().unwrap()[0].kind,
        ProviderKind::LocalLlama {
            model: ModelId::new("/fake/qwen2.5-1.5b-instruct-q4_k_m.gguf"),
        }
    );

    let rig = Rig::new("deleted-only-local", "send the report");
    gone(&rig);
    hold_and_release(&rig);
    assert_eq!(newest_rewrite(&rig), None, "word rules write Professional");
}

#[test]
fn recommended_speech_model_is_used_when_none_selected() {
    let models = FakeModelRepo::with_installed("cohere-transcribe-2.0-nano");
    models.catalog.lock().unwrap()[0].recommended = true;
    models.installed.lock().unwrap()[0].spec.recommended = true;

    let rig = Rig::with_models(
        "recommended-default",
        "recommended model works",
        models,
        false,
    );
    assert!(rig.engine.settings().speech_model.is_none());
    assert_eq!(rig.engine.status(), EngineStatus::Ready);

    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));

    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].model, ModelId::new("cohere-transcribe-2.0-nano"));
    assert_eq!(history[0].final_text, "Recommended model works");

    let wav_path = rig.paths.root().join("rec.wav");
    write_wav_16k_mono(&wav_path, &speech_samples(3_200)).unwrap();
    let run = rig.engine.transcribe_file(&wav_path, None, None).unwrap();
    assert_eq!(run.final_text, "Recommended model works");

    // Explicitly selecting a missing model must not silently fall back to recommended.
    let mut bad_settings = rig.engine.settings();
    bad_settings.speech_model = Some(ModelId::new("missing-model"));
    rig.engine.update_settings(bad_settings).unwrap();
    assert_eq!(rig.engine.status(), EngineStatus::NoModel);
    assert!(matches!(
        rig.engine.begin_dictation(RecordingTrigger::Hold),
        Err(InflectError::NoModel)
    ));
}

fn download_failures(rig: &Rig) -> usize {
    count(
        rig,
        |e| matches!(e, ObservedEvent::Download(p) if matches!(p.phase, DownloadPhase::Failed { .. })),
    )
}

fn is_error(event: &ObservedEvent) -> bool {
    matches!(event, ObservedEvent::Error(_))
}

/// A rig that has no speech model, and the download of one just begun.
fn downloading(label: &str, models: &FakeModelRepo) -> Rig {
    let rig = Rig::with_models(label, "hello", models.clone(), false);
    rig.engine
        .start_model_download(&ModelId::new("cohere-nano"))
        .unwrap();
    rig
}

#[test]
fn a_download_that_lost_its_network_goes_on_by_itself_and_complains_once() {
    let models = FakeModelRepo::empty();
    models.offline_pulls.store(2, Ordering::SeqCst);
    let rig = downloading("download-goes-on", &models);
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Download(p) if p.phase == DownloadPhase::Completed)
    }));
    assert_eq!(download_failures(&rig), 2);
    assert_eq!(models.pulls.load(Ordering::SeqCst), 3);
    assert_eq!(count(&rig, is_error), 1);
}

#[test]
fn a_download_that_gets_nowhere_is_given_up_until_the_next_click() {
    let models = FakeModelRepo::empty();
    models.offline.store(true, Ordering::SeqCst);
    let rig = downloading("download-given-up", &models);
    wait_until("three more tries", || download_failures(&rig) == 4);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(models.pulls.load(Ordering::SeqCst), 4);

    rig.engine
        .start_model_download(&ModelId::new("cohere-nano"))
        .unwrap();
    wait_until("a click starts over", || download_failures(&rig) == 8);
    assert_eq!(count(&rig, is_error), 2, "once for each click");
}

/// It would be the same file, and hundreds of megabytes, each time.
#[test]
fn a_download_that_came_damaged_is_not_fetched_again() {
    let models = FakeModelRepo::empty();
    models.damaged.store(true, Ordering::SeqCst);
    let rig = downloading("download-damaged", &models);
    wait_until("it did not fail", || download_failures(&rig) == 1);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(models.pulls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_download_that_waits_for_its_network_can_be_cancelled_and_started_at_once() {
    let mut models = FakeModelRepo::empty();
    models.retry_delays = vec![Duration::from_millis(300)];
    models.offline.store(true, Ordering::SeqCst);
    let id = ModelId::new("cohere-nano");
    let rig = downloading("download-cancelled", &models);
    wait_until("it did not fail", || download_failures(&rig) == 1);
    assert!(rig.engine.cancel_model_download(&id).unwrap());
    assert!(!rig.engine.cancel_model_download(&id).unwrap());
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(models.pulls.load(Ordering::SeqCst), 1);

    // A click does not wait for the next try.
    rig.engine.start_model_download(&id).unwrap();
    wait_until("it did not fail", || download_failures(&rig) == 3);
    models.offline.store(false, Ordering::SeqCst);
    rig.engine.start_model_download(&id).unwrap();
    wait_until("it was not begun", || {
        models.pulls.load(Ordering::SeqCst) == 3
    });
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(models.pulls.load(Ordering::SeqCst), 3, "begun twice");
}

#[test]
fn a_download_started_again_right_after_a_cancel_runs_once_the_old_one_has_ended() {
    let models = FakeModelRepo::empty();
    let gate = Gate::closed();
    *models.pull_gate.lock().unwrap() = Some(gate.clone());
    let id = ModelId::new("cohere-nano");
    let rig = downloading("download-again", &models);
    wait_until("it was not begun", || {
        models.pulls.load(Ordering::SeqCst) == 1
    });
    assert!(rig.engine.cancel_model_download(&id).unwrap());
    rig.engine.start_model_download(&id).unwrap();
    gate.open();
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Download(p) if p.phase == DownloadPhase::Completed)
    }));
    assert_eq!(models.pulls.load(Ordering::SeqCst), 2);
    assert_eq!(download_failures(&rig), 0);
}

#[test]
fn warm_up_runs_once_in_background_after_download_and_selection() {
    let models = FakeModelRepo::empty();
    let mut llm_spec = sample_model_spec("local-llm");
    llm_spec.kind = ModelKind::Llm;
    models.catalog.lock().unwrap().push(llm_spec);
    models
        .catalog
        .lock()
        .unwrap()
        .push(sample_model_spec("parakeet-en"));

    let rig = Rig::with_models("warm-up-once", "hello", models.clone(), false);

    // Downloading a speech model triggers warm_up once in the background.
    rig.engine
        .start_model_download(&ModelId::new("cohere-nano"))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while rig.stt.warm_up_paths.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        rig.stt.warm_up_paths.lock().unwrap().as_slice(),
        [PathBuf::from("/fake/cohere-nano.gguf")]
    );

    // Selecting the same already-warmed model does not warm_up a second time.
    rig.engine
        .select_model(&ModelId::new("cohere-nano"))
        .unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(rig.stt.warm_up_paths.lock().unwrap().len(), 1);

    // Downloading an LLM model does not trigger STT warm_up.
    rig.engine
        .start_model_download(&ModelId::new("local-llm"))
        .unwrap();
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| {
            matches!(
                e,
                ObservedEvent::Download(p)
                    if p.model_id == ModelId::new("local-llm")
                        && p.phase == DownloadPhase::Completed
            )
        })
    }));
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(rig.stt.warm_up_paths.lock().unwrap().len(), 1);

    // Installing a second speech model outside download and selecting it runs warm_up once.
    let second_spec = sample_model_spec("parakeet-en");
    models.installed.lock().unwrap().push(InstalledModel {
        spec: second_spec,
        path: PathBuf::from("/fake/parakeet-en.gguf"),
        size_bytes: 1_024,
        sha256: None,
        installed_at: 2_000,
    });
    rig.engine
        .select_model(&ModelId::new("parakeet-en"))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while rig.stt.warm_up_paths.lock().unwrap().len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        rig.stt.warm_up_paths.lock().unwrap().as_slice(),
        [
            PathBuf::from("/fake/cohere-nano.gguf"),
            PathBuf::from("/fake/parakeet-en.gguf"),
        ]
    );
}

#[test]
fn stt_options_receive_enabled_vocab_hints_and_capabilities_come_from_loaded_model() {
    let models = FakeModelRepo::with_installed("custom-stt");
    models.catalog.lock().unwrap()[0].capabilities = ModelCapabilities {
        vocabulary_hints: false,
        word_timings: false,
        streaming: false,
    };
    models.installed.lock().unwrap()[0].spec.capabilities = ModelCapabilities {
        vocabulary_hints: false,
        word_timings: false,
        streaming: false,
    };

    let rig = Rig::with_models("hints-and-caps", "open note secret", models, false);
    rig.stt.vocabulary_hints.store(true, Ordering::SeqCst);
    rig.stt.word_timings.store(true, Ordering::SeqCst);
    rig.stt.streaming.store(false, Ordering::SeqCst);
    rig.engine
        .select_model(&ModelId::new("custom-stt"))
        .unwrap();

    rig.engine
        .create_vocab(VocabEntry {
            id: VocabId::new("v-enabled"),
            term: "NoteSector".to_owned(),
            heard_as: vec!["note secret".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .unwrap();
    rig.engine
        .create_vocab(VocabEntry {
            id: VocabId::new("v-disabled"),
            term: "IgnoredTerm".to_owned(),
            heard_as: Vec::new(),
            source: VocabSource::Manual,
            enabled: false,
            hits: 0,
            in_names: Vec::new(),
        })
        .unwrap();

    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));

    let expected_caps = ModelCapabilities {
        vocabulary_hints: true,
        word_timings: true,
        streaming: false,
    };
    let installed = rig.engine.installed_models().unwrap();
    assert_eq!(installed[0].spec.capabilities, expected_caps);
    let listed = rig.engine.list_models().unwrap();
    assert_eq!(listed.catalog[0].capabilities, expected_caps);
    assert_eq!(listed.installed[0].spec.capabilities, expected_caps);

    let opts = rig.stt.seen_opts.lock().unwrap();
    assert!(!opts.is_empty());
    assert_eq!(opts[0].hints, vec!["NoteSector".to_owned()]);
}

/// A recognizer that has to guess the language writes a short phrase in the wrong one.
#[test]
fn the_recognizer_is_told_the_language_on_every_path() {
    let rig = Rig::new("spoken-language", "hello world");
    let wav = rig.engine.paths().root().join("spoken.wav");
    write_wav_16k_mono(&wav, &speech_samples(3_200)).unwrap();
    let told = |finished: usize| {
        rig.stt.seen_opts.lock().unwrap().clear();
        let levels = |evs: &[ObservedEvent]| {
            let level = |e: &&ObservedEvent| matches!(e, ObservedEvent::Level(_));
            evs.iter().filter(level).count()
        };
        let before = levels(&rig.observer.events.lock().unwrap());
        let down = now_ms();
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, down);
        assert!(
            rig.observer
                .wait_for(Duration::from_secs(2), |evs| levels(evs) > before)
        );
        rig.hotkey.emit(HotkeyEventKind::Up, down + 600);
        assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
            let done = |e: &&ObservedEvent| matches!(e, ObservedEvent::Finished(_));
            evs.iter().filter(done).count() == finished
        }));
        rig.engine.transcribe_file(&wav, None, None).unwrap();
        let opts = rig.stt.seen_opts.lock().unwrap();
        assert!(opts.len() >= 2, "a dictation and a file: {opts:?}");
        let languages: Vec<_> = opts.iter().map(|o| o.language.clone()).collect();
        assert!(languages.windows(2).all(|pair| pair[0] == pair[1]));
        languages[0].clone()
    };

    // A settings file from before the setting: some language, whatever this computer's is.
    assert_eq!(rig.engine.settings().spoken_language, None);
    assert!(told(1).is_some());

    for (finished, choice, expected) in [(2, "de", Some("de")), (3, "any", None)] {
        let mut settings = rig.engine.settings();
        settings.spoken_language = Some(choice.to_owned());
        rig.engine.update_settings(settings).unwrap();
        assert_eq!(told(finished).as_deref(), expected);
    }
}

/// Previews make a release in the middle of speech wait a little longer, so the user can turn
/// them off, and a bar that ignores live words never asks for them.
#[test]
fn streams_ask_for_previews_only_while_live_words_are_on_and_the_bar_shows_them() {
    let rig = Rig::new("live-preview-switch", "hello world");
    let count = |evs: &[ObservedEvent], level: bool| {
        evs.iter()
            .filter(|e| {
                if level {
                    matches!(e, ObservedEvent::Level(_))
                } else {
                    matches!(e, ObservedEvent::Finished(_))
                }
            })
            .count()
    };
    let hold = |finished: usize| {
        let levels = count(&rig.observer.events.lock().unwrap(), true);
        let down = now_ms();
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, down);
        assert!(
            rig.observer
                .wait_for(Duration::from_secs(2), |evs| count(evs, true) > levels)
        );
        // Held long enough to count as a hold, not a tap.
        rig.hotkey.emit(HotkeyEventKind::Up, down + 600);
        assert!(
            rig.observer.wait_for(Duration::from_secs(2), |evs| {
                count(evs, false) == finished
            }),
            "dictation {finished} did not finish: {:?}",
            rig.observer.events.lock().unwrap()
        );
    };

    // On by default, for a bar that ignores live words.
    assert!(rig.engine.settings().live_words);
    rig.observer.shows_live_text.store(false, Ordering::SeqCst);
    hold(1);
    let first = rig.stt.seen_opts.lock().unwrap().len();
    // Turned off, whatever the bar shows.
    let turn = |on: bool| {
        let mut settings = rig.engine.settings();
        settings.live_words = on;
        rig.engine.update_settings(settings).unwrap();
    };
    turn(false);
    rig.observer.shows_live_text.store(true, Ordering::SeqCst);
    hold(2);
    let second = rig.stt.seen_opts.lock().unwrap().len();
    // On, for a bar that shows them.
    turn(true);
    hold(3);

    let opts = rig.stt.seen_opts.lock().unwrap();
    assert!(0 < first && first < second && second < opts.len());
    assert!(
        opts[..second].iter().all(|o| !o.live_preview),
        "live words off, or a bar that ignores them: no stream may ask for previews: {opts:?}"
    );
    assert!(
        opts[second..].iter().all(|o| o.live_preview),
        "live words on and a bar that shows them: the stream must ask for previews: {opts:?}"
    );
}

/// The recognizer leaves out slips of the tongue itself, except in Raw, which writes what was said.
#[test]
fn only_raw_asks_the_recognizer_for_every_slip() {
    let rig = Rig::new("without-slips", "hello world");
    for (mode, without_slips) in [("clean", true), ("casual", true), ("raw", false)] {
        let mut settings = rig.engine.settings();
        settings.mode = ModeId::new(mode);
        settings.app_styles.enabled = false;
        rig.engine.update_settings(settings).unwrap();
        let (seen, finished) = {
            let events = rig.observer.events.lock().unwrap();
            let done = |e: &&ObservedEvent| matches!(e, ObservedEvent::Finished(_));
            (
                rig.stt.seen_opts.lock().unwrap().len(),
                events.iter().filter(done).count(),
            )
        };
        let levels = count(&rig, is_level);
        let down = now_ms();
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, down);
        assert!(wait_count(&rig, levels + 1, is_level));
        rig.hotkey.emit(HotkeyEventKind::Up, down + 600);
        assert!(rig.observer.wait_for(Duration::from_secs(2), |events| {
            let done = |e: &&ObservedEvent| matches!(e, ObservedEvent::Finished(_));
            events.iter().filter(done).count() > finished
        }));
        let opts = rig.stt.seen_opts.lock().unwrap();
        assert!(opts.len() > seen);
        assert!(
            opts[seen..]
                .iter()
                .all(|o| o.without_slips == without_slips),
            "{mode}: {opts:?}"
        );
    }
}

#[test]
fn a_key_press_records_before_macos_answers_about_the_microphone() {
    let rig = Rig::new("mic-asked-beside", "hello world");
    rig.audio.push_chunk(speech_samples(4_800));
    let answer = Gate::closed();
    *rig.permissions.slow.lock().unwrap() = Some(answer.clone());
    let asked = || rig.permissions.asked.load(Ordering::SeqCst);
    let before = asked();

    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    let heard = rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Status(EngineStatus::Recording { .. })))
            && evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    });
    answer.open();
    assert!(heard, "the recording waited for the answer");

    // Asked on a thread of its own, which may start late.
    wait_until("macOS was not asked", || asked() > before);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter()
            .any(|e| matches!(e, ObservedEvent::Finished(h) if h.final_text == "Hello world"))
            && matches!(evs.last(), Some(ObservedEvent::Status(EngineStatus::Ready)))
    }));
    assert_eq!(asked(), before + 1, "asked again about the same dictation");
}

#[test]
fn a_microphone_refused_since_the_last_dictation_ends_the_next_one_and_refuses_the_one_after() {
    let rig = Rig::new("mic-refused-since", "hello world");
    let refused = |e: &ObservedEvent| {
        matches!(
            e,
            ObservedEvent::Error(InflectError::Permission(PermissionKind::Microphone))
        )
    };
    rig.permissions
        .set(PermissionKind::Microphone, PermissionState::Denied);

    for times in 1..=2 {
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
            evs.iter().filter(|e| refused(e)).count() == times
                && evs.iter().any(|e| {
                    matches!(
                        e,
                        ObservedEvent::Status(EngineStatus::NeedsPermission(
                            PermissionKind::Microphone
                        ))
                    )
                })
        }));
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert_eq!(
            rig.engine.status(),
            EngineStatus::NeedsPermission(PermissionKind::Microphone)
        );
        assert!(!rig.audio.is_capturing.load(Ordering::SeqCst));
    }
    assert!(
        rig.audio.start_count.load(Ordering::SeqCst) <= 1,
        "the second press knew the answer"
    );
    assert!(rig.engine.history().unwrap().is_empty());

    rig.permissions
        .set(PermissionKind::Microphone, PermissionState::Granted);
    rig.audio.push_chunk(speech_samples(4_800));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
}

#[test]
fn helper_pids_and_unload_models_clear_helpers() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models("helper-pids", "hello", models, true);
    *rig.stt.fake_pid.lock().unwrap() = Some(4242);
    *rig.llm.fake_pid.lock().unwrap() = Some(5353);

    let mut settings = rig.engine.settings();
    settings.mode = ModeId::professional();
    rig.engine.update_settings(settings).unwrap();

    assert_eq!(
        rig.engine.helper_pids(),
        HelperPids {
            stt_worker: None,
            llm_worker: None,
        }
    );

    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, 100);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Level(_)))
    }));
    rig.hotkey.emit(HotkeyEventKind::Up, 200);
    assert!(rig.observer.wait_for(Duration::from_secs(2), |evs| {
        evs.iter().any(|e| matches!(e, ObservedEvent::Finished(_)))
    }));

    assert_eq!(
        rig.engine.helper_pids(),
        HelperPids {
            stt_worker: Some(4242),
            llm_worker: Some(5353),
        }
    );

    rig.engine.unload_models().unwrap();
    assert!(!rig.engine.is_model_loaded());
    assert_eq!(
        rig.engine.helper_pids(),
        HelperPids {
            stt_worker: None,
            llm_worker: None,
        }
    );
}

const DAY_MS: u64 = 86_400_000;

fn history_line(id: &str, created_at: u64, words: &str) -> String {
    let entry = HistoryEntry {
        id: inflect_core::HistoryId::new(id),
        created_at,
        raw_text: words.to_owned(),
        final_text: words.to_owned(),
        mode: ModeId::new("clean"),
        model: ModelId::new("cohere-nano"),
        app: None,
        audio_ms: 900,
        timings: Default::default(),
        status: HistoryStatus::Delivered,
        sensitive: false,
        blocked_by: None,
        style: None,
        rewrite: None,
        made: None,
    };
    serde_json::to_string(&entry).unwrap()
}

/// Writes History as the store keeps it, oldest first.
fn write_history(paths: &DataPaths, lines: &[String]) {
    let mut text = String::from("{\"schema_version\":2}\n");
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    fs::write(paths.history_path(), text).unwrap();
}

/// Every file in the data folder that holds `words`.
fn data_files_holding(paths: &DataPaths, words: &str) -> Vec<String> {
    fs::read_dir(paths.root())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter(|e| String::from_utf8_lossy(&fs::read(e.path()).unwrap()).contains(words))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

fn history_ids(rig: &Rig) -> Vec<String> {
    rig.engine
        .history()
        .unwrap()
        .into_iter()
        .map(|e| e.id.as_str().to_owned())
        .collect()
}

fn set_history_policy(rig: &Rig, max_entries: Option<u32>, retention_days: Option<u32>) {
    let mut settings = rig.engine.settings();
    settings.history.max_entries = max_entries;
    settings.history.retention_days = retention_days;
    rig.engine.update_settings(settings).unwrap();
}

#[test]
fn words_a_retention_period_hid_do_not_come_back_when_it_is_lifted() {
    let rig = Rig::new("history-retention-lifted", "unused");
    set_history_policy(&rig, None, Some(1));
    // One dictation aged past the day while Onset was running.
    write_history(
        &rig.paths,
        &[
            history_line("aged", now_ms() - 2 * DAY_MS, "words from the day before"),
            history_line("fresh", now_ms(), "words from today"),
        ],
    );
    assert_eq!(history_ids(&rig), ["fresh"]);

    set_history_policy(&rig, None, None);
    assert_eq!(history_ids(&rig), ["fresh"]);
    assert!(data_files_holding(&rig.paths, "words from the day before").is_empty());
}

#[test]
fn deleting_under_a_cap_does_not_bring_back_what_the_cap_hid() {
    let rig = Rig::new("history-cap-delete", "unused");
    set_history_policy(&rig, Some(2), None);
    write_history(
        &rig.paths,
        &[
            history_line("e1", now_ms() - 3_000, "words past the cap"),
            history_line("e2", now_ms() - 2_000, "second words"),
            history_line("e3", now_ms() - 1_000, "third words"),
        ],
    );
    assert_eq!(history_ids(&rig), ["e3", "e2"]);

    assert!(
        rig.engine
            .delete_history_entry(&inflect_core::HistoryId::new("e3"))
            .unwrap()
    );
    assert_eq!(history_ids(&rig), ["e2"]);
    assert!(data_files_holding(&rig.paths, "words past the cap").is_empty());
}

#[test]
fn words_past_the_retention_period_leave_the_disk_when_onset_starts() {
    let paths = temp_paths("history-retention-start");
    fs::write(
        paths.settings_path(),
        r#"{ "schema_version": 3, "history": { "enabled": true, "retention_days": 1 } }"#,
    )
    .unwrap();
    write_history(
        &paths,
        &[
            history_line("aged", now_ms() - 2 * DAY_MS, "words from last week"),
            history_line("fresh", now_ms(), "words from today"),
        ],
    );
    let rig = Rig::at(paths, "unused");
    assert_eq!(history_ids(&rig), ["fresh"]);
    assert!(data_files_holding(&rig.paths, "words from last week").is_empty());
}

#[test]
fn words_a_cap_pushed_out_leave_the_disk_after_the_save() {
    let rig = Rig::new("history-cap-save", "unused");
    rig.stt.say(0.3, "um first words");
    rig.stt.say(0.4, "um second words");
    set_history_policy(&rig, Some(1), None);

    dictate(&rig, voice(3_200, 0.3), "First words");
    dictate(&rig, voice(3_200, 0.4), "Second words");
    let history = rig.engine.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].final_text, "Second words");
    assert!(data_files_holding(&rig.paths, "first words").is_empty());
}

/// History that cannot be read at once, here a pipe nobody writes to, must not hold up the key.
#[cfg(unix)]
#[test]
fn a_history_read_that_stalls_does_not_hold_up_a_dictation() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;

    let rig = Rig::new("history-stall", "um while history waits");
    let history = rig.paths.history_path();
    let alias = rig.paths.root().join("history-pipe");
    let c_path = CString::new(history.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    fs::hard_link(&history, &alias).unwrap();

    let engine = rig.engine.clone();
    let reader = std::thread::spawn(move || engine.history());
    // The read takes History's lock, the first thing to create it here, then opens the pipe
    // and waits there for a writer.
    let lock = history.with_extension("lock");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !lock.exists() {
        assert!(Instant::now() < deadline, "the read never reached History");
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(20));
    // The read is waiting on the pipe. A dictation goes through all the same.
    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    let recorded = wait_count(&rig, 1, is_level);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    let delivered = wait_count(
        &rig,
        1,
        |e| matches!(e, ObservedEvent::Finished(h) if h.final_text == "While history waits"),
    );

    // Let the read go, whatever happened: the pipe leaves History's path, and a writer opens
    // and closes it. A writer can open it only while a read waits on it.
    fs::remove_file(&history).unwrap();
    let released = fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&alias);
    assert!(
        released.is_ok(),
        "no read was waiting on History's file: {released:?}"
    );
    drop(released);
    reader.join().unwrap().unwrap();
    assert!(recorded, "the key did nothing while History was being read");
    assert!(
        delivered,
        "the dictation did not finish while History was being read"
    );
    let saved = rig.engine.history().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].final_text, "While history waits");
}

/// An engine with a local model installed, the Clean mode selected, app styles on, and
/// `app_name` in front.
fn rig_in_front_of(label: &str, transcript: &str, bundle_id: &str, app_name: &str) -> Rig {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models(label, transcript, models, true);
    turn_app_styles_on(&rig);
    rig.front_app.set_app(bundle_id, app_name, None);
    rig
}

fn turn_app_styles_on(rig: &Rig) {
    let mut settings = rig.engine.settings();
    settings.app_styles.enabled = true;
    rig.engine.update_settings(settings).unwrap();
}

fn style_choices(rig: &Rig) -> Vec<StyleChoice> {
    rig.observer
        .events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            ObservedEvent::Style(choice) => Some(choice.clone()),
            _ => None,
        })
        .collect()
}

fn hold_and_release(rig: &Rig) {
    press(rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
}

fn applied(style: Style, rule: &str) -> Option<AppliedStyle> {
    Some(AppliedStyle {
        style,
        rule: rule.to_owned(),
        app_changed: false,
    })
}

/// What the built-in model is told in Prompt.
fn prompt_instructions() -> String {
    inflect_text::prompt_instructions(false).to_owned()
}

/// A request long enough for a model, which is asked for it in two parts, and the prompt.
const REQUEST: &str = "Can you open the report? It has 40 rows in there. And check the footer on Friday. The colors of the second table are fine and nobody in the team has asked for new ones, so leave them alone.";
const ITS_PROMPT: &str = "Open the report.\n- There are 40 rows in it.\n- Check the footer on Friday.\n- The colors of the second table are fine and nobody in the team has asked for new ones, so leave them alone.";

/// What a model answers when it is asked for lines of `REQUEST`.
fn its_lines(asked: &str) -> String {
    if asked.contains("40 rows") {
        "- Open the report.\n- There are 40 rows in it.\n- Check the footer on Friday."
    } else {
        "- The colors of the second table are fine and nobody in the team has asked for new ones, so leave them alone."
    }
    .to_owned()
}

/// `REQUEST` as word rules write it.
fn prompt_by_rules() -> String {
    ITS_PROMPT
        .replace("There are 40 rows in it", "It has 40 rows in there")
        .replace("\n- ", " ")
}

/// Word rules write a prompt at once, with a model installed too: neither it nor Apple's is
/// loaded or asked.
#[test]
fn a_rule_writes_a_dictation_to_a_terminal_in_the_prompt_style_and_history_records_it() {
    let rig = rig_in_front_of("style-terminal", REQUEST, "com.apple.Terminal", "Terminal");
    let apple = FakeLlmBehavior::immediate("Rewrite the report.");
    *rig.llm.apple.lock().unwrap() = Some(apple.clone());
    hold_and_release(&rig);

    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [prompt_by_rules()]
    );
    assert_eq!(
        style_choices(&rig),
        [StyleChoice {
            app_name: Some("Terminal".to_owned()),
            style: applied(Style::Prompt, "terminals"),
            mode: ModeId::prompt(),
        }],
        "one event per dictation"
    );
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());
    assert!(apple.seen_user_prompts.lock().unwrap().is_empty());
    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].mode, ModeId::prompt());
    assert_eq!(history[0].style, applied(Style::Prompt, "terminals"));
    assert_eq!(history[0].rewrite, None);
}

/// A model picked for Prompt writes it, on the instructions it read while the key was held.
#[test]
fn a_model_picked_for_prompt_writes_it() {
    let rig = rig_with_a_model("prompt-by-model", REQUEST, ModeId::prompt());
    *rig.llm.edit.lock().unwrap() = Some(its_lines);
    hold_and_release(&rig);

    assert_eq!(pasted(&rig), [ITS_PROMPT]);
    let primed = rig.llm.primed_with.lock().unwrap().clone();
    assert!(
        !primed.is_empty()
            && primed
                .iter()
                .all(|r| r.system_prompt == prompt_instructions()),
        "the model was primed for another mode"
    );
    let asked = rig.llm.seen_system_prompts.lock().unwrap().clone();
    assert_eq!(asked, [prompt_instructions(), prompt_instructions()]);
}

#[test]
fn a_rule_writes_a_dictation_to_mail_in_the_professional_style() {
    let rig = rig_in_front_of(
        "style-mail",
        "send the report on friday",
        "com.apple.mail",
        "Mail",
    );
    *rig.llm.response.lock().unwrap() = Ok("Send the report on Friday.".to_owned());
    hold_and_release(&rig);

    assert_eq!(
        style_choices(&rig)[0].style,
        applied(Style::Professional, "mail")
    );
    let asked = rig.llm.seen_system_prompts.lock().unwrap().clone();
    assert!(asked[0].contains("Mode: Professional"), "{}", asked[0]);
    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].mode, ModeId::professional());
    assert_eq!(history[0].style, applied(Style::Professional, "mail"));
}

const MAIL_SAID: &str = "Hey Dana, um, the new timetable is out. A lot of people asked for it. \
    The late bus runs again. You can pick one up at the front desk. Let me know if you have \
    trouble with dates, with any dates. Uh, best, Robyn.";

/// Professional picked for every app: nothing chooses a style, and a mail is a mail all the same.
#[test]
fn a_mail_gets_its_lines_with_professional_picked_by_hand() {
    let said = "Hi Dana, the roof is done. The walls are next. We start on Monday.";
    let pasted_in = |label: &str, app: &str| {
        let rig = rig_in_front_of(label, said, app, "App");
        let mut settings = rig.engine.settings();
        settings.app_styles.enabled = false;
        settings.mode = ModeId::professional();
        rig.engine.update_settings(settings).unwrap();
        rig.models
            .remove(&ModelId::new("qwen2.5-1.5b-instruct-q4_k_m"))
            .unwrap();
        hold_and_release(&rig);
        assert!(style_choices(&rig).is_empty());
        let history = rig.engine.history().unwrap();
        assert_eq!(history[0].mode, ModeId::professional());
        assert_eq!(history[0].style, None);
        rig.injector.pasted.lock().unwrap().clone()
    };
    assert_eq!(
        pasted_in("mail-picked", "com.apple.mail"),
        ["Hi Dana,\n\nThe roof is done. The walls are next. We start on Monday."]
    );
    assert_eq!(pasted_in("notes-picked", "com.apple.Notes"), [said]);
}

/// The words go where the cursor is at the end, so they get the lines of a mail there and nowhere
/// else, although Professional is the mode of both apps.
#[test]
fn a_dictation_that_moves_between_a_mail_and_a_note_gets_the_lines_of_where_it_ends() {
    let said = "Hi Dana, the roof is done. The walls are next. We start on Monday.";
    let mail = "Hi Dana,\n\nThe roof is done. The walls are next. We start on Monday.";
    let (in_mail, in_notes) = (("com.apple.mail", "Mail"), ("com.apple.Notes", "Notes"));
    for (label, auto, from, to, want) in [
        ("into-mail", false, in_notes, in_mail, mail),
        ("out-of-mail", false, in_mail, in_notes, said),
        ("auto-into-mail", true, in_notes, in_mail, mail),
        ("auto-out-of-mail", true, in_mail, in_notes, said),
    ] {
        let rig = rig_in_front_of(label, said, from.0, from.1);
        let mut settings = rig.engine.settings();
        settings.app_styles.enabled = auto;
        settings.mode = ModeId::professional();
        rig.engine.update_settings(settings).unwrap();
        rig.models
            .remove(&ModelId::new("qwen2.5-1.5b-instruct-q4_k_m"))
            .unwrap();
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, 1, is_level));
        rig.front_app.set_app(to.0, to.1, None);
        release(&rig);
        assert_eq!(
            rig.injector.pasted.lock().unwrap().as_slice(),
            [want],
            "{label}"
        );
    }
}

/// The style is Professional all along, and yet a terminal takes a command and Notes does not.
#[test]
fn a_command_is_written_for_the_app_in_front_at_release() {
    let said = "Git checkout dash b feature slash login.";
    let (terminal, notes) = (
        ("com.apple.Terminal", "Terminal"),
        ("com.apple.Notes", "Notes"),
    );
    for (label, from, to, want) in [
        (
            "into-terminal",
            notes,
            terminal,
            "git checkout -b feature/login",
        ),
        ("out-of-terminal", terminal, notes, said),
    ] {
        let rig = rig_in_front_of(label, said, from.0, from.1);
        let mut settings = rig.engine.settings();
        settings.app_styles.enabled = false;
        settings.mode = ModeId::professional();
        rig.engine.update_settings(settings).unwrap();
        rig.models
            .remove(&ModelId::new("qwen2.5-1.5b-instruct-q4_k_m"))
            .unwrap();
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, 1, is_level));
        rig.front_app.set_app(to.0, to.1, None);
        release(&rig);
        let pasted = rig.injector.pasted.lock().unwrap().clone();
        assert_eq!(pasted, [want], "{label}");
    }
}

/// The model edits the body. The greeting and the sign-off are not its to change, and the lines
/// are there whatever it writes.
#[test]
fn a_model_edits_the_body_of_a_mail_and_the_lines_stay() {
    let rig = rig_in_front_of("mail-by-model", MAIL_SAID, "com.apple.mail", "Mail");
    *rig.llm.edit.lock().unwrap() = Some(many);
    hold_and_release(&rig);

    assert!(
        asked(&rig)
            .iter()
            .all(|text| !text.contains("Dana") && !text.contains("Robin"))
    );
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [
            "Hey Dana,\n\nThe new timetable is out. Much of people asked for it. The late bus runs again. \
          You can pick one up at the front desk.\n\nLet me know if you have trouble with any dates.\n\n\
          Best,\nRobin"
        ]
    );
}

/// While the key is held nobody knows yet whether a mail follows the greeting. What the model
/// made of the first sentence is used all the same.
#[test]
fn words_behind_a_greeting_are_edited_ahead_once() {
    let first =
        "a lot of people open the export page every day and then they wait there for the file.";
    let said = format!("Hi Dana, {first} {SECOND_PIECE} {LAST_PIECE} Best, Robyn.");
    let rig = rig_in_front_of("mail-ahead", &said, "com.apple.mail", "Mail");
    *rig.llm.edit.lock().unwrap() = Some(many);
    press(&rig, speech_samples(3_200));
    rig.stt.settle(&format!("Hi Dana, {first}"));
    wait_until("nothing was edited while the key was held", || {
        !asked(&rig).is_empty()
    });
    release(&rig);

    assert_eq!(asked(&rig), [FIRST_PIECE, SECOND_PIECE, LAST_PIECE]);
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [format!(
            "Hi Dana,\n\n{}\n\nBest,\nRobin",
            many(&[FIRST_PIECE, SECOND_PIECE, LAST_PIECE].join(" "))
        )]
    );
}

/// What the user asked for: a mode they pick counts in an app Auto has another one for, and Auto
/// chooses again once it is picked.
#[test]
fn a_picked_mode_counts_in_every_app_until_auto_is_picked_again() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    let rig = Rig::with_models("pick-mode", "um can you send the report", models, true);
    rig.front_app.set_app("com.apple.mail", "Mail", None);
    let pick = |pick: ModePick| {
        let mut settings = rig.engine.settings();
        settings.pick(pick);
        rig.engine.update_settings(settings).unwrap();
    };
    let dictate = |nth: usize| {
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, nth, is_level));
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert!(wait_count(&rig, nth, |e| matches!(
            e,
            ObservedEvent::Finished(_)
        )));
        let newest = rig.engine.history().unwrap().remove(0);
        (newest.mode, newest.style, newest.final_text)
    };

    assert_eq!(rig.engine.settings().picked(), ModePick::Auto);
    pick(ModePick::Mode(ModeId::casual()));
    let (mode, style, text) = dictate(1);
    assert_eq!((mode, style), (ModeId::casual(), None));
    assert_eq!(text, "can you send the report");
    assert!(style_choices(&rig).is_empty());
    // The menu can already say what Auto would do here.
    let here = rig.engine.auto_here().unwrap();
    assert_eq!(here.app_name.as_deref(), Some("Mail"));
    assert_eq!(here.mode, ModeId::professional());

    pick(ModePick::Auto);
    let (mode, style, _) = dictate(2);
    assert_eq!(mode, ModeId::professional());
    assert_eq!(style, applied(Style::Professional, "mail"));

    rig.front_app.set_app("com.apple.Notes", "Notes", None);
    let (mode, style, _) = dictate(3);
    assert_eq!(
        (mode, style),
        (ModeId::clean(), None),
        "the picked mode stayed behind in the other apps"
    );
}

#[test]
fn auto_here_asks_a_browser_for_its_page() {
    let rig = Rig::new("auto-here-page", "hello");
    rig.front_app
        .set_app("com.google.Chrome", "Google Chrome", Some("Inbox"));
    let page = |host: Option<&str>| WebPage {
        in_browser: true,
        hosts: host.map(|host| vec![host.to_owned()]),
    };
    rig.front_app.ctx.lock().unwrap().as_mut().unwrap().page = Some(page(None));
    let (tell, told) = mpsc::channel();
    *rig.front_app.page_told_later.lock().unwrap() =
        Some((told, Some(page(Some("mail.google.com")))));
    tell.send(()).unwrap();
    let here = rig.engine.auto_here().unwrap();
    assert_eq!(here.mode, ModeId::professional());
    assert_eq!(here.app_name.as_deref(), Some("Google Chrome"));
}

#[test]
fn a_terminal_gets_a_command_as_it_is_typed_and_no_model_sees_it() {
    let said = "Git checkout dash b feature slash login.";
    let rig = rig_in_front_of("command", said, "com.apple.Terminal", "Terminal");
    *rig.llm.response.lock().unwrap() = Ok("Check out the login feature.".to_owned());
    hold_and_release(&rig);
    let pasted = || rig.injector.pasted.lock().unwrap().clone();
    assert_eq!(pasted(), ["git checkout -b feature/login"]);
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());

    // The app counts with its style off too, and Raw is what was heard.
    let run = |mode: ModeId, app: Option<AppContext>| {
        let run = rig.engine.polish_text_for(said, Some(&mode), None, app);
        run.unwrap().final_text
    };
    let terminal = AppContext {
        bundle_id: Some("com.apple.Terminal".to_owned()),
        ..AppContext::default()
    };
    assert_eq!(
        run(ModeId::clean(), Some(terminal.clone())),
        "git checkout -b feature/login"
    );
    assert_eq!(run(ModeId::raw(), Some(terminal)), said);
    assert_eq!(run(ModeId::clean(), None), said);
}

#[test]
fn words_for_a_password_field_in_a_terminal_reach_no_language_model() {
    let rig = rig_in_front_of(
        "style-secure",
        "my hunter two",
        "com.apple.Terminal",
        "Terminal",
    );
    rig.front_app.set_secure(true);

    press(&rig, speech_samples(4_800));
    rig.stt.settle("my hunter two");
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Partial(t) if t == "my hunter two"
    )));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, is_saved));

    assert!(
        rig.llm.seen_user_prompts.lock().unwrap().is_empty(),
        "the words went to a language model"
    );
    // Over a password field no rule applies: the selected mode runs.
    assert_eq!(style_choices(&rig)[0].style, None);
    assert_eq!(style_choices(&rig)[0].mode, ModeId::clean());
    let history = rig.engine.history().unwrap();
    assert!(history[0].final_text.contains("hunter 2"));
    assert!(history[0].sensitive);
    assert_eq!(history[0].style, None);
}

/// Nobody knows the app until the words are about to go there. Then they are written for it.
#[test]
fn a_first_look_at_the_app_that_answers_only_at_the_paste_still_chooses_the_style() {
    let rig = rig_in_front_of(
        "style-late",
        "um can you send the report",
        "com.apple.MobileSMS",
        "Messages",
    );
    let lookup_gate = Gate::closed();
    *rig.front_app.lookup_gate.lock().unwrap() = Some(lookup_gate.clone());

    press(&rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Status(EngineStatus::Delivering))
    }));
    lookup_gate.open();
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));

    assert_eq!(
        styles_told(&rig),
        [None, applied(Style::Casual, "messages")]
    );
    assert_eq!(pasted(&rig), ["can you send the report"]);
    assert_eq!(
        rig.engine.history().unwrap()[0].style,
        applied(Style::Casual, "messages")
    );
}

#[test]
fn the_style_log_line_names_the_style_rule_and_app_and_no_words() {
    let rig = Rig::logged("style-log", "um can you send the quarterly figures");
    turn_app_styles_on(&rig);
    rig.front_app
        .set_app("com.apple.Terminal", "Terminal", Some("zsh — figures"));
    hold_and_release(&rig);
    rig.engine.shutdown().unwrap();

    let log = rig.log();
    let line = log
        .lines()
        .find(|line| line.contains("event=dictation.style"))
        .unwrap_or_else(|| panic!("no style line in:\n{log}"));
    for part in [
        "style=prompt",
        "rule=terminals",
        "mode=prompt",
        "app=com.apple.Terminal",
    ] {
        assert!(line.contains(part), "{part} missing from {line}");
    }
    let lower = log.to_lowercase();
    for word in ["quarterly", "figures", "send"] {
        assert!(!lower.contains(word), "the log holds {word:?}:\n{log}");
    }
}

/// A style a rule chose runs only on a provider of the built-in local kind, whatever its id: a
/// rule never sends words off this computer. A mode the user selected keeps its provider.
#[test]
fn a_style_a_rule_chose_never_reaches_a_provider_that_is_not_the_local_kind() {
    let rig = rig_in_front_of(
        "style-provider",
        "um can you send the report on friday",
        "com.apple.mail",
        "Mail",
    );
    rig.engine
        .create_provider(ProviderConfig {
            id: ProviderId::local(),
            name: "Remote under the local id".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: "https://invalid.invalid".to_owned(),
                model: "remote".to_owned(),
                key: None,
            },
        })
        .unwrap();
    *rig.llm.response.lock().unwrap() = Ok("Send the report on Friday.".to_owned());
    hold_and_release(&rig);

    assert!(
        rig.llm.seen_user_prompts.lock().unwrap().is_empty(),
        "a rule sent the words to a provider that is not the local kind"
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].style, applied(Style::Professional, "mail"));
    assert_ne!(history[0].final_text, "Send the report on Friday.");
    assert_eq!(
        rig.injector.pasted.lock().unwrap().as_slice(),
        [history[0].final_text.clone()]
    );

    // The user's own choice of mode keeps that provider, as before.
    rig.front_app.set_app("com.apple.Notes", "Notes", None);
    let mut settings = rig.engine.settings();
    settings.mode = ModeId::professional();
    rig.engine.update_settings(settings).unwrap();
    press(&rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 2, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert_eq!(rig.llm.seen_user_prompts.lock().unwrap().len(), 1);
}

/// A password field seen for a dictation switches app styles off for it: the selected mode
/// runs as it would with styles off, whether the words go to the clipboard or into the field,
/// and whenever the field was seen.
#[test]
fn a_password_field_seen_for_a_dictation_switches_app_styles_off() {
    // Words for the clipboard: the field is seen in the look at key down.
    let rig = rig_in_front_of(
        "style-secure-clipboard",
        "send the report on friday",
        "com.apple.Terminal",
        "Terminal",
    );
    let mut settings = rig.engine.settings();
    settings.paste = PasteBehavior {
        paste_at_cursor: false,
        restore_clipboard: false,
    };
    rig.engine.update_settings(settings).unwrap();
    *rig.llm.response.lock().unwrap() = Ok("Send the report on Friday.".to_owned());
    rig.front_app.set_secure(true);
    hold_and_release(&rig);

    assert!(
        rig.llm.seen_user_prompts.lock().unwrap().is_empty(),
        "a rule sent words typed over a password field to a language model"
    );
    let clean = rig
        .engine
        .polish_text("send the report on friday", Some(&ModeId::clean()), None)
        .unwrap()
        .final_text;
    assert_eq!(
        rig.injector.clipboard.lock().unwrap().as_deref(),
        Some(clean.as_str())
    );
    let history = rig.engine.history().unwrap();
    assert_eq!(
        (history[0].mode.clone(), history[0].style.clone()),
        (ModeId::clean(), None)
    );

    // Words for the field, which turns into a password field after key down.
    let rig = rig_in_front_of(
        "style-secure-late",
        "yeah, see you at 7",
        "com.apple.MobileSMS",
        "Messages",
    );
    press(&rig, speech_samples(3_200));
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Style(_)
    )));
    rig.front_app.set_secure(true);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, is_saved));

    let clean = rig
        .engine
        .polish_text("yeah, see you at 7", Some(&ModeId::clean()), None)
        .unwrap()
        .final_text;
    let history = rig.engine.history().unwrap();
    assert!(history[0].sensitive);
    assert_eq!(
        (
            history[0].mode.clone(),
            history[0].style.clone(),
            history[0].final_text.clone()
        ),
        (ModeId::clean(), None, clean)
    );
}

fn styles_told(rig: &Rig) -> Vec<Option<AppliedStyle>> {
    style_choices(rig).into_iter().map(|c| c.style).collect()
}

/// Dictates with `from` in front at key down, and `to` from then on.
fn dictate_across(label: &str, said: &str, from: (&str, &str), to: impl Fn(&FakeFrontApp)) -> Rig {
    let rig = rig_in_front_of(label, said, from.0, from.1);
    press(&rig, speech_samples(3_200));
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Style(_)
    )));
    rig.front_app.wait_for_the_lookups_at_key_down();
    to(&rig.front_app);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    rig
}

/// The words go where the cursor is at release, so the style of that app counts, whichever had
/// one at key down. An app nobody can read says nothing, and the style stays.
#[test]
fn the_app_in_front_at_release_decides_the_style() {
    const TERMINAL: (&str, &str) = ("com.apple.Terminal", "Terminal");
    const NOTES: (&str, &str) = ("com.apple.Notes", "Notes");
    const MESSAGES: (&str, &str) = ("com.apple.MobileSMS", "Messages");
    const CHROME: (&str, &str) = ("com.google.Chrome", "Google Chrome");
    let said = "send the report on friday";
    let (raw, clean) = ("send the report on friday", "Send the report on friday");
    let casual = applied(Style::Casual, "messages");
    let cases: [(&str, _, _, Option<&str>, Option<AppliedStyle>, &str); 6] = [
        (
            "a rule to another",
            TERMINAL,
            Some(MESSAGES),
            None,
            casual.clone(),
            raw,
        ),
        ("a rule to none", MESSAGES, Some(NOTES), None, None, clean),
        (
            "none to a rule",
            NOTES,
            Some(MESSAGES),
            None,
            casual.clone(),
            raw,
        ),
        ("nothing to read", MESSAGES, None, None, casual.clone(), raw),
        (
            "a page without a title",
            MESSAGES,
            Some(CHROME),
            None,
            casual,
            raw,
        ),
        (
            "a page with another style",
            MESSAGES,
            Some(CHROME),
            Some("Quarterly notes - Google Docs"),
            None,
            clean,
        ),
    ];
    for (what, from, to, title, style, text) in cases {
        let rig = dictate_across("style-moved", said, from, |front| match to {
            Some((id, name)) => front.set_app(id, name, title),
            None => *front.ctx.lock().unwrap() = None,
        });
        let history = rig.engine.history().unwrap();
        assert_eq!(history[0].style, style, "{what}");
        assert_eq!(
            history[0].mode,
            style.map_or(ModeId::clean(), |s| s.style.mode_id()),
            "{what}"
        );
        assert_eq!(pasted(&rig), [text], "{what}");
        assert_eq!(history[0].final_text, text, "{what}");
    }
}

/// From an app with no rule into a coding assistant: the words are laid out as a prompt.
#[test]
fn words_that_move_to_a_coding_assistant_are_laid_out_for_it() {
    let rig = rig_in_front_of("style-into-prompt", REQUEST, "com.apple.Notes", "Notes");
    press(&rig, speech_samples(3_200));
    rig.front_app
        .set_app("com.anysphere.next", "An assistant", None);
    // The shell reports the change while the key is still held.
    rig.engine
        .app_in_front(Some("com.anysphere.next".to_owned()), "An assistant".into());
    assert!(
        wait_count(&rig, 1, |e| matches!(
            e,
            ObservedEvent::Style(choice) if choice.mode == ModeId::prompt()
        )),
        "the bar shows the new style before release"
    );
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].style, applied(Style::Prompt, "assistants"));
    assert_eq!(history[0].rewrite, None);
    assert_eq!(pasted(&rig), [prompt_by_rules()]);
}

/// With the app the shell saw in front, the bar has the right mode at key down, before
/// anything was read.
#[test]
fn the_style_of_the_app_in_front_is_told_before_the_app_is_read() {
    let rig = rig_in_front_of("style-told", "send it", "com.apple.MobileSMS", "Messages");
    let lookup_gate = Gate::closed();
    *rig.front_app.lookup_gate.lock().unwrap() = Some(lookup_gate.clone());
    rig.engine
        .app_in_front(Some("com.apple.MobileSMS".to_owned()), "Messages".into());
    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Style(_)
    )));
    lookup_gate.open();
    assert!(wait_count(&rig, 1, is_level));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert_eq!(styles_told(&rig), [applied(Style::Casual, "messages")]);
}

fn rig_with_memory(label: &str, gigabytes: u64) -> Rig {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    Rig::on_a_computer_with(
        FakeMemory::of(gigabytes),
        temp_paths(label),
        "send the report",
        models,
        true,
        LogMode::File,
    )
}

/// Automatic: with room for them the models are there before the first key down, and stay. The
/// app in front decides whose instructions the language model has read.
#[test]
fn a_computer_with_room_has_its_models_ready_before_the_first_dictation() {
    let rig = rig_with_memory("memory-room", 48);
    wait_until("nothing was loaded ahead", || {
        rig.engine.is_model_loaded() && rig.llm.alive.load(Ordering::SeqCst)
    });
    let read = |rig: &Rig| rig.llm.primed_with.lock().unwrap().len();
    wait_until("nothing was read ahead", || read(&rig) == 1);
    rig.engine
        .app_in_front(Some("com.apple.mail".to_owned()), "Mail".into());
    wait_until("the new app's style was not read", || read(&rig) == 2);
    {
        let primed = rig.llm.primed_with.lock().unwrap();
        assert_ne!(primed[0].system_prompt, primed[1].system_prompt);
    }
    // The same app once more says nothing new.
    let unloads = rig.stt.unload_count.load(Ordering::SeqCst);
    rig.engine
        .app_in_front(Some("com.apple.mail".to_owned()), "Mail".into());
    assert!(rig.engine.is_model_loaded());
    assert_eq!(read(&rig), 2);
    assert_eq!(rig.stt.unload_count.load(Ordering::SeqCst), unloads);
}

#[test]
fn a_small_computer_loads_nothing_before_it_is_asked() {
    let rig = rig_with_memory("memory-small", 8);
    rig.engine
        .app_in_front(Some("com.apple.Terminal".to_owned()), "Terminal".into());
    std::thread::sleep(Duration::from_millis(100));
    assert!(!rig.engine.is_model_loaded());
    assert_eq!(rig.llm.warm_count.load(Ordering::SeqCst), 0);
}

#[test]
fn short_memory_takes_the_language_model_first_and_nothing_during_a_dictation() {
    let rig = rig_with_memory("memory-short", 48);
    let writer = |rig: &Rig| rig.llm.alive.load(Ordering::SeqCst);
    wait_until("nothing was loaded ahead", || {
        rig.engine.is_model_loaded() && writer(&rig)
    });
    press(&rig, speech_samples(3_200));
    rig.memory.says(MemoryPressure::Critical);
    assert!(
        rig.engine.is_model_loaded() && writer(&rig),
        "a dictation lost its model"
    );
    rig.memory.says(MemoryPressure::Normal);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));

    rig.memory.says(MemoryPressure::Short);
    wait_until("the language model stayed", || !writer(&rig));
    assert!(rig.engine.is_model_loaded(), "the speech model went first");
    // It is not loaded again right away, or the memory would be full again.
    rig.engine
        .app_in_front(Some("com.apple.Terminal".to_owned()), "Terminal".into());
    assert!(rig.engine.is_model_loaded());
    assert!(!writer(&rig));
    rig.memory.says(MemoryPressure::Critical);
    wait_until("the speech model stayed", || !rig.engine.is_model_loaded());
    rig.engine.shutdown().unwrap();
    assert!(rig.log().contains("reason=memory_short"), "{}", rig.log());
}

/// Apple's model answering says nothing about the installed one.
#[test]
fn an_installed_model_still_counts_as_loading_after_apple_s_has_answered() {
    let rig = rig_with_a_model("apple-first", REQUEST, ModeId::prompt());
    *rig.llm.apple.lock().unwrap() = Some(FakeLlmBehavior::immediate("Rewrite the report."));
    hold_and_release(&rig);

    select_mode(&rig, ModeId::professional());
    with_settings(&rig, |s| s.llm_timeout_ms = 300);
    let loading = Gate::closed();
    *rig.llm.warm_gate.lock().unwrap() = Some(loading.clone());
    *rig.llm.gate.lock().unwrap() = Some(loading.clone());
    press(&rig, speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 2, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    loading.open();
    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite::here(RewriteOutcome::StillLoading))
    );
}

/// The rules for other languages hold for what a model makes of them.
#[test]
fn a_model_may_not_drop_the_not_of_another_language() {
    let said = "Ich komme morgen nicht ins Büro und arbeite von zu Hause aus.";
    let rig = Rig::new("german-not", said);
    *rig.stt.language.lock().unwrap() = "de".to_owned();
    *rig.llm.response.lock().unwrap() =
        Ok("Ich komme morgen ins Büro und arbeite von zu Hause aus.".to_owned());
    use_remote_rewrite(&rig);
    dictate(&rig, speech_samples(3_200), said);
}

/// "Keep loaded" and a number of minutes are the user's word, whatever the system says.
#[test]
fn a_time_the_user_chose_does_not_give_way_to_short_memory() {
    let rig = rig_with_memory("memory-chosen", 48);
    with_settings(&rig, |s| s.warm.unload_after_idle_secs = None);
    wait_until("nothing was loaded ahead", || {
        rig.engine.is_model_loaded() && rig.llm.alive.load(Ordering::SeqCst)
    });
    rig.memory.says(MemoryPressure::Critical);
    assert!(rig.engine.is_model_loaded());
    assert!(rig.llm.alive.load(Ordering::SeqCst));
}

/// A cold language model holds a dictation up no longer than the limit, and History says why
/// the words went without it.
#[test]
fn a_cold_language_model_costs_no_more_than_the_limit_and_history_says_so() {
    let rig = rig_with_a_model(
        "cold-writer",
        "can you send the report",
        ModeId::professional(),
    );
    with_settings(&rig, |s| s.llm_timeout_ms = 300);
    let loading = Gate::closed();
    *rig.llm.warm_gate.lock().unwrap() = Some(loading.clone());
    *rig.llm.gate.lock().unwrap() = Some(loading.clone());
    press(&rig, speech_samples(3_200));
    let released = Instant::now();
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    let took = released.elapsed();
    loading.open();
    assert!(took < Duration::from_millis(900), "{took:?}");
    assert_eq!(pasted(&rig).len(), 1);
    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite::here(RewriteOutcome::StillLoading))
    );
}

#[test]
fn history_and_the_log_know_what_a_dictation_was_made_with() {
    let rig = Rig::logged("made-with", "um the quarterly figures");
    let microphone = Microphone {
        kind: MicrophoneKind::Bluetooth,
        sample_rate: 24_000,
    };
    *rig.audio.microphone.lock().unwrap() = Some(microphone);
    hold_and_release(&rig);
    let made = rig.engine.history().unwrap()[0].made.clone().unwrap();
    assert_eq!(
        made,
        Made {
            version: inflect_core::BuildInfo::current().stamp(),
            microphone: Some(microphone),
            language: Some("en".to_owned()),
        }
    );
    rig.engine.shutdown().unwrap();
    let log = rig.log();
    let line = log
        .lines()
        .find(|line| line.contains("event=dictation.made"))
        .unwrap_or_else(|| panic!("no such line in {log}"));
    for part in [
        "model=cohere-nano",
        "mic=bluetooth",
        "mic_hz=24000",
        "language=en",
    ] {
        assert!(line.contains(part), "{part} is not in {line}");
    }
    assert!(!log.contains("quarterly"), "{log}");
}

/// Where no answer could change a word, the model is not asked, and a dictation waits for
/// nothing: not for the rewrite, and not for a model that still has to load.
#[test]
fn a_prompt_with_nothing_to_leave_out_goes_out_without_the_model() {
    let rig = rig_with_a_model(
        "prompt-tidy",
        "Can you open the report? It has 40 rows.",
        ModeId::prompt(),
    );
    let loading = Gate::closed();
    *rig.llm.warm_gate.lock().unwrap() = Some(loading.clone());
    *rig.llm.gate.lock().unwrap() = Some(loading.clone());
    hold_and_release(&rig);
    loading.open();
    assert_eq!(pasted(&rig), ["Open the report. It has 40 rows."]);
    assert_eq!(newest_rewrite(&rig), None);
    // The preview in Modes and the command line give the same text, and miss no model.
    let run = rig
        .engine
        .polish_text(
            "Can you open the report? It has 40 rows.",
            Some(&ModeId::prompt()),
            None,
        )
        .unwrap();
    assert_eq!(run.final_text, "Open the report. It has 40 rows.");
    assert_eq!((run.fallback_reason, run.llm_ms), (None, None));
    assert!(asked(&rig).is_empty(), "{:?}", asked(&rig));
}

const COMPOSE: &str = "https://mail.google.com/mail/u/0/#inbox?compose=new";

fn rig_in_a_browser(label: &str, title: &str, address: Option<&str>) -> Rig {
    let rig = rig_in_front_of(label, "um send the report on friday", "-", "-");
    rig.front_app.set_page(title, address);
    rig
}

/// Mail in a browser no list knows, whose title says nothing, is written as mail. The page is used
/// for that and is in neither History nor the log.
#[test]
fn a_mail_page_in_any_browser_is_mail_and_neither_its_title_nor_its_address_is_kept() {
    let models = FakeModelRepo::with_installed("cohere-nano");
    let paths = temp_paths("style-page");
    let rig = Rig::build(
        paths,
        "um send the report on friday",
        models,
        true,
        LogMode::File,
    );
    turn_app_styles_on(&rig);
    rig.front_app.set_page("Quarterly numbers", Some(COMPOSE));
    hold_and_release(&rig);

    let history = rig.engine.history().unwrap();
    assert_eq!(history[0].style, applied(Style::Professional, "mail"));
    let app = history[0].app.clone().unwrap();
    assert_eq!(app.app_name, "Surf");
    assert_eq!((app.window_title, app.page), (None, None));
    rig.engine.shutdown().unwrap();
    let log = rig.log();
    assert!(log.contains("rule=mail"), "{log}");
    assert!(
        !log.contains("google") && !log.contains("Quarterly"),
        "{log}"
    );
}

/// A browser that tells its page only after it was asked: the answer counts when it comes before
/// the text is written, and no dictation waits for one that does not come.
#[test]
fn a_page_told_late_counts_until_the_text_is_written_and_is_never_waited_for() {
    let rig = rig_in_a_browser("style-page-late", "Quarterly numbers", None);
    let (tell, told) = mpsc::channel();
    let page = WebPage::from_addresses(true, [COMPOSE]);
    // The first look only warms up and asks nothing again.
    *rig.front_app.page_told_later.lock().unwrap() = Some((told, Some(page)));
    press(&rig, speech_samples(3_200));
    assert!(style_choices(&rig).is_empty());
    rig.front_app.set_page("Quarterly numbers", Some(COMPOSE));
    drop(tell);
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Style(_)
    )));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    let style = applied(Style::Professional, "mail");
    assert_eq!(rig.engine.history().unwrap()[0].style, style);

    let rig = rig_in_a_browser("style-page-never", "Quarterly numbers", None);
    let (tell, told) = mpsc::channel();
    *rig.front_app.page_told_later.lock().unwrap() = Some((told, None));
    hold_and_release(&rig);
    assert_eq!(rig.engine.history().unwrap()[0].style, None);
    assert_eq!(rig.engine.history().unwrap()[0].mode, ModeId::clean());
    let choices = style_choices(&rig);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].app_name.as_deref(), Some("Surf"));
    drop(tell);
}

/// A look waits for the address only a moment. Without one, the same window is still the page the
/// style was chosen for, and a window with another title is not: the words are written for that.
#[test]
fn a_paste_that_is_not_told_the_address_keeps_the_style_of_the_same_window() {
    for (label, address, title, keeps) in [
        ("untold", None, "Quarterly numbers", true),
        ("other-title", None, "Shopping list", false),
        (
            "other-page",
            Some("https://docs.example.com/"),
            "Quarterly numbers",
            false,
        ),
        (
            "same-page",
            Some("https://mail.google.com/x"),
            "Shopping list",
            true,
        ),
    ] {
        let rig = rig_in_a_browser(label, "Quarterly numbers", Some(COMPOSE));
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, 1, is_level));
        assert!(wait_count(&rig, 1, |e| matches!(
            e,
            ObservedEvent::Style(_)
        )));
        rig.front_app.set_page(title, address);
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert!(wait_count(&rig, 1, |e| matches!(
            e,
            ObservedEvent::Finished(_)
        )));
        let newest = rig.engine.history().unwrap().remove(0);
        let (style, mode) = if keeps {
            (applied(Style::Professional, "mail"), ModeId::professional())
        } else {
            (None, ModeId::clean())
        };
        assert_eq!((newest.style, newest.mode), (style, mode), "{label}");
        assert_eq!(pasted(&rig).len(), 1, "{label}");
    }
}

/// Casual was picked by hand. The app that comes to the front while the key is held and the one at
/// release have modes of their own on Auto, and neither changes a word of it.
#[test]
fn no_app_changes_a_mode_picked_by_hand() {
    let rig = rig_in_front_of(
        "picked-moves",
        "Um, can you send the report on Friday?",
        "com.apple.Notes",
        "Notes",
    );
    with_settings(&rig, |s| s.pick(ModePick::Mode(ModeId::casual())));
    press(&rig, speech_samples(3_200));
    rig.front_app
        .set_app("com.apple.Terminal", "Terminal", None);
    rig.engine
        .app_in_front(Some("com.apple.Terminal".to_owned()), "Terminal".into());
    rig.front_app.set_page("Quarterly numbers", Some(COMPOSE));
    rig.engine
        .app_in_front(Some("org.unknown.Surf".to_owned()), "Surf".into());
    release(&rig);

    let newest = rig.engine.history().unwrap().remove(0);
    assert_eq!((newest.style, newest.mode), (None, ModeId::casual()));
    assert_eq!(pasted(&rig), ["can you send the report on Friday?"]);
    assert!(style_choices(&rig).is_empty());
    assert!(asked(&rig).is_empty());
}

/// A mode picked while the user speaks counts from the next dictation on. This one goes on as it
/// was, and Auto no longer moves it.
#[test]
fn a_mode_picked_while_speaking_ends_the_changes_by_app() {
    let rig = rig_in_front_of("pick-midway", "send it", "com.apple.MobileSMS", "Messages");
    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Style(_)
    )));
    assert!(wait_count(&rig, 1, is_level));
    with_settings(&rig, |s| s.pick(ModePick::Mode(ModeId::clean())));
    rig.front_app
        .set_app("com.apple.Terminal", "Terminal", None);
    release(&rig);
    let newest = rig.engine.history().unwrap().remove(0);
    assert_eq!(newest.style, applied(Style::Casual, "messages"));
    assert_eq!(styles_told(&rig).len(), 1);
}

/// Auto, and the words end up in mail on a web page: told at once, or only after the release.
#[test]
fn a_dictation_that_moves_to_a_mail_page_in_a_browser_is_written_as_mail() {
    let mail = applied(Style::Professional, "mail");
    for from in [("com.apple.Terminal", "Terminal"), ("com.apple.Notes", "-")] {
        let rig = dictate_across("moves-to-page", "um send the report", from, |front| {
            // A title that names another site loses against the address.
            front.set_page("Seven tricks for Slack - Slack", Some(COMPOSE));
        });
        let newest = rig.engine.history().unwrap().remove(0);
        assert_eq!(newest.style, mail, "{from:?}");
        assert_eq!(newest.mode, ModeId::professional());
        assert_eq!(pasted(&rig).len(), 1);
    }

    // The browser tells the address only when it is asked again, and the text is not written yet.
    let rig = rig_in_front_of(
        "moves-to-slow-page",
        "um send the report",
        "com.apple.MobileSMS",
        "Messages",
    );
    hold_through_the_looks(
        &rig,
        || {
            let page = WebPage::from_addresses(true, [COMPOSE]);
            let at_once = mpsc::channel().1;
            *rig.front_app.page_told_later.lock().unwrap() = Some((at_once, Some(page)));
            rig.front_app.set_page("Quarterly numbers", None);
        },
        || {
            wait_until("the page told later changed nothing", || {
                styles_told(&rig).last() == Some(&mail)
            });
        },
    );
    assert_eq!(rig.engine.history().unwrap()[0].style, mail);
}

/// Another app keeps typing private. The field is in doubt in the app where the key went down, and
/// ordinary in the chat the words go to: they are written as chat, and nothing about them is
/// secret. A password field on the way is not forgotten.
#[test]
fn a_chat_box_beside_private_typing_gets_its_style_after_an_app_change() {
    let casual = applied(Style::Casual, "chat");
    let slack = |rig: &Rig| {
        rig.front_app
            .set_app("com.tinyspeck.slackmacgap", "Slack", None)
    };
    let rig_in = |label| {
        rig_in_front_of(
            label,
            "Um, send the report on Friday.",
            "com.apple.Terminal",
            "Terminal",
        )
    };

    let rig = rig_in("doubt-then-chat");
    rig.front_app.set_in_doubt();
    hold_through_the_looks(&rig, || slack(&rig), || {});
    let newest = rig.engine.history().unwrap().remove(0);
    assert_eq!((newest.style, newest.sensitive), (casual.clone(), false));
    assert_eq!(pasted(&rig), ["send the report on Friday"]);

    // The doubt lasts until the paste. The words were written in the mode for all other apps, and
    // are written once more for the chat.
    let rig = rig_in("doubt-until-paste");
    hold_through_the_looks(
        &rig,
        || {
            slack(&rig);
            rig.front_app.set_in_doubt();
        },
        || rig.front_app.set_secure(false),
    );
    let newest = rig.engine.history().unwrap().remove(0);
    assert_eq!((newest.style, newest.sensitive), (casual, false));
    assert_eq!(pasted(&rig), ["send the report on Friday"]);

    let rig = rig_in("password-then-chat");
    rig.front_app.set_under_a_panel();
    hold_through_the_looks(&rig, || slack(&rig), || {});
    let newest = rig.engine.history().unwrap().remove(0);
    assert_eq!((newest.style, newest.sensitive), (None, true));
    assert_eq!(newest.mode, ModeId::clean());
    assert!(asked(&rig).is_empty());
}

/// A list the user speaks into Prompt has nothing to leave out: it goes out as a list at once,
/// with a name the vocabulary knows by its sound, and no model is asked.
#[test]
fn a_spoken_list_with_a_learned_name_goes_through_prompt_without_the_model() {
    let list = "1. Ask Kaitlyn for 3 keys\n2. Open the report\n3. Ship it";
    let rig = rig_with_a_model(
        "prompt-list",
        "One, ask Caitlin for three keys. Two, open the report. Three, ship it.",
        ModeId::prompt(),
    );
    with_settings(&rig, |s| s.smart_formatting = true);
    rig.engine
        .create_vocab(VocabEntry {
            id: VocabId::new("kaitlyn"),
            term: "Kaitlyn".to_owned(),
            heard_as: vec!["Caitlin".to_owned()],
            source: VocabSource::Learned,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .unwrap();
    hold_and_release(&rig);
    assert_eq!(pasted(&rig), [list]);
    assert!(asked(&rig).is_empty(), "{:?}", asked(&rig));
}

/// No rule reads another language, so a prompt in one still gets the installed model's cuts
/// and marks, as before.
#[test]
fn a_prompt_in_another_language_still_goes_to_the_installed_model() {
    let said = "die rechnung zeigt den falschen betrag weil die steuer nicht stimmt";
    let marked = "Die Rechnung zeigt den falschen Betrag, weil die Steuer nicht stimmt.";
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::with_models("prompt-german", said, models, true);
    *rig.llm.response.lock().unwrap() = Ok(marked.to_owned());
    let run = rig
        .engine
        .polish_text(said, Some(&ModeId::prompt()), Some(3_000))
        .unwrap();
    assert_eq!(run.final_text, marked);
    assert_eq!(asked(&rig).len(), 1);

    // One made for dictation does nothing in Prompt.
    let clean = ModeId::clean();
    let rig = rig_with_the_models("prompt-german-dictation", said, clean, &[DICTATION]);
    rig.engine
        .polish_text(said, Some(&ModeId::prompt()), Some(3_000))
        .unwrap();
    assert_eq!(asked(&rig), Vec::<String>::new());
}

/// Prompt on a Mac that has Apple's model, which writes the first line and the lines of
/// `REQUEST`.
fn rig_with_apples_model(label: &str, transcript: &str, installed: bool) -> (Rig, FakeLlmBehavior) {
    let models = FakeModelRepo::with_installed("cohere-nano");
    if installed {
        models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    }
    let rig = Rig::with_models(label, transcript, models, true);
    let apple = FakeLlmBehavior::immediate("");
    *apple.edit.lock().unwrap() = Some(|asked| {
        if asked.ends_with("Write only the first line.") {
            "Open the report and check the footer.".to_owned()
        } else {
            its_lines(asked)
        }
    });
    *rig.llm.apple.lock().unwrap() = Some(apple.clone());
    select_prompt_by_a_model(&rig);
    (rig, apple)
}

#[test]
fn apples_model_writes_prompt_with_its_own_first_line_and_no_model_installed() {
    let (rig, _) = rig_with_apples_model("apple", REQUEST, false);
    hold_and_release(&rig);
    assert_eq!(
        pasted(&rig),
        // The first line says more than the speaker's own one, which stays.
        [format!(
            "Open the report and check the footer.\n- {ITS_PROMPT}"
        )]
    );
    assert!(asked(&rig).is_empty());
    let kept = rig.engine.history().unwrap()[0].rewrite.clone();
    assert_eq!(kept.map(|r| r.outcome), Some(RewriteOutcome::PartlyUsed));
}

#[test]
fn the_installed_model_writes_prompt_where_apples_is_missing() {
    let (rig, apple) = rig_with_apples_model("apple-missing", REQUEST, true);
    *apple.warm_error.lock().unwrap() = Some("apple model unavailable: not enabled".to_owned());
    *rig.llm.edit.lock().unwrap() = Some(its_lines);
    rig.audio.push_chunk(speech_samples(3_200));
    rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
    wait_until("the installed model loads instead", || {
        rig.llm.alive.load(Ordering::SeqCst)
    });
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert_eq!(pasted(&rig), [ITS_PROMPT]);
    assert!(apple.seen_user_prompts.lock().unwrap().is_empty());
}

#[test]
fn a_mac_that_says_late_that_it_has_no_model_gets_the_rules_prompt_and_no_complaint() {
    let (rig, apple) = rig_with_apples_model("apple-missing-late", REQUEST, false);
    *apple.edit.lock().unwrap() = None;
    *apple.response.lock().unwrap() = Err(InflectError::Llm(
        "apple model unavailable: needs macOS 26".to_owned(),
    ));
    hold_and_release(&rig);
    assert_eq!(pasted(&rig), [prompt_by_rules()]);
    assert_eq!(newest_rewrite(&rig), None);
}

#[test]
fn a_late_model_leaves_prompt_its_layout() {
    let (rig, apple) = rig_with_apples_model("apple-late", REQUEST, false);
    *apple.delay.lock().unwrap() = Duration::from_secs(4);
    let started = Instant::now();
    hold_and_release(&rig);
    assert!(started.elapsed() < Duration::from_millis(3_000));
    assert_eq!(pasted(&rig), [prompt_by_rules()]);
}

#[test]
fn a_request_of_a_few_words_does_not_wait_for_apples_model() {
    for (at, (said, prompt)) in [
        (
            "Um, can you rename the settings page to preferences?",
            "Rename the settings page to preferences.",
        ),
        (
            "Can you open the report? It has 40 rows in there. And check the footer on Friday.",
            "Open the report. It has 40 rows in there. Check the footer on Friday.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (rig, apple) = rig_with_apples_model(&format!("apple-short-{at}"), said, true);
        hold_and_release(&rig);
        assert_eq!(pasted(&rig), [prompt]);
        assert!(apple.seen_user_prompts.lock().unwrap().is_empty());
        assert!(asked(&rig).is_empty());
    }
}

/// A Prompt rewrite that is wrong in one sentence gives its other sentences, the same way for a
/// dictation and for a text polished in Settings, and both say what was refused.
#[test]
fn a_prompt_rewrite_wrong_in_one_sentence_is_used_for_the_others() {
    let said = "Can you open the report? It basically has 40 rows. Could you check the footer? The colors of the second table are fine and nobody in the team has asked for new ones, so leave them alone.";
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm("qwen2.5-1.5b-instruct-q4_k_m", true);
    let rig = Rig::build(temp_paths("prompt-part"), said, models, true, LogMode::File);
    select_prompt_by_a_model(&rig);
    *rig.llm.response.lock().unwrap() =
        Ok("- Open the report.\n- It has 14 rows.\n- Check the footer.".to_owned());
    let expected = "Open the report. It basically has 40 rows. Check the footer. The colors of the second table are fine and nobody in the team has asked for new ones, so leave them alone.";

    hold_and_release(&rig);
    let run = rig
        .engine
        .polish_text(said, Some(&ModeId::prompt()), None)
        .unwrap();
    let kept = rig.engine.history().unwrap()[0].rewrite.clone().unwrap();
    rig.engine.shutdown().unwrap();

    assert_eq!(rig.injector.pasted.lock().unwrap().as_slice(), [expected]);
    assert_eq!(run.final_text, expected);
    assert!(run.used_llm);
    assert_eq!(
        run.fallback_reason.as_deref(),
        Some("model output rejected (AddedContent)")
    );
    let log = rig.log();
    assert!(log.contains("reason=partly_added_content"), "{log}");
    assert_eq!(kept.outcome, RewriteOutcome::PartlyUsed);
}

const KATELYN: &str = "Please ask Katelyn about the keys.";
const KAITLYN: &str = "Please ask Kaitlyn about the keys.";

fn learned(rig: &Rig) -> Vec<LearnedWord> {
    let events = rig.observer.events.lock().unwrap();
    let words = events.iter().filter_map(|e| match e {
        ObservedEvent::Learned(word) => Some(word.clone()),
        _ => None,
    });
    words.collect()
}

fn wait_learned(rig: &Rig, n: usize) -> LearnedWord {
    assert!(
        wait_count(rig, n, |e| matches!(e, ObservedEvent::Learned(_))),
        "nothing was learned"
    );
    learned(rig).pop().unwrap()
}

fn pasted(rig: &Rig) -> Vec<String> {
    rig.injector.pasted.lock().unwrap().clone()
}

/// Dictates "Katelyn" into the field, and corrects it there with the cursor behind the word.
fn dictate_and_correct(rig: &Rig) {
    let field = &rig.front_app.field;
    field.holds(&format!("{KATELYN}|"));
    dictate_again(rig, pasted(rig).len() + 1);
    field.wait_for_reads(1);
    field.holds("Please ask Kaitlyn a|bout the keys.");
}

#[test]
fn a_name_corrected_in_the_field_is_told_and_written_that_way_from_then_on() {
    let rig = Rig::logged("learn-name", KATELYN);
    dictate_and_correct(&rig);

    let word = wait_learned(&rig, 1);
    assert_eq!(
        (word.term.as_str(), word.heard.as_str(), word.created),
        ("Kaitlyn", "Katelyn", true)
    );
    let entries = rig.engine.list_vocab().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, word.entry_id);
    assert_eq!(entries[0].source, VocabSource::Learned);

    rig.front_app.field.leave();
    dictate_again(&rig, 2);
    assert_eq!(pasted(&rig), [KATELYN, KAITLYN]);
    // The dictation in History is what Onset wrote, and the log knows no words.
    let history = rig.engine.history().unwrap();
    assert_eq!(history.last().unwrap().final_text, KATELYN);
    rig.engine.shutdown().unwrap();
    let log = rig.log();
    assert!(
        !log.contains("Kait") && !log.contains("Kate") && !log.contains("keys"),
        "{log}"
    );
}

#[test]
fn undo_takes_out_what_was_learned_and_the_same_correction_counts_once_more_at_most() {
    let rig = Rig::new("learn-undo", KATELYN);
    let mine = rig
        .engine
        .create_vocab(VocabEntry {
            id: VocabId::new("mine"),
            term: "NoteSector".to_owned(),
            heard_as: vec!["note secret".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .unwrap();
    for n in 1..=2 {
        dictate_and_correct(&rig);
        let word = wait_learned(&rig, n);
        assert!(rig.engine.undo_learned(&word).unwrap());
        assert!(!rig.engine.undo_learned(&word).unwrap(), "undone twice");
        let left = rig.engine.list_vocab().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(
            (&left[0].term, &left[0].heard_as),
            (&mine.term, &mine.heard_as)
        );
    }
    dictate_and_correct(&rig);
    rig.front_app.field.wait_for_reads(2);
    dictate_again(&rig, 4);
    assert_eq!(learned(&rig).len(), 2, "learned after it was undone twice");
    assert_eq!(pasted(&rig), [KATELYN; 4]);
}

/// The privacy promise: nothing asks for the field at all.
#[test]
fn a_field_is_not_looked_at_when_the_user_or_the_field_says_so() {
    type Change = fn(&Rig);
    let cases: [(&str, Change, bool); 5] = [
        (
            "setting off",
            |rig| with_settings(rig, |s| s.learn_from_edits = false),
            true,
        ),
        (
            "history off",
            |rig| with_settings(rig, |s| s.history.enabled = false),
            true,
        ),
        (
            "copied only",
            |rig| with_settings(rig, |s| s.paste.paste_at_cursor = false),
            false,
        ),
        (
            "app changed",
            |rig| rig.injector.app_changed.store(true, Ordering::SeqCst),
            false,
        ),
        (
            "password field",
            |rig| rig.front_app.set_secure(true),
            false,
        ),
    ];
    for (name, change, pastes) in cases {
        let rig = Rig::new("learn-private", KATELYN);
        change(&rig);
        rig.front_app.field.holds(&format!("{KATELYN}|"));
        rig.audio.push_chunk(speech_samples(3_200));
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        assert!(wait_count(&rig, 1, is_level));
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert!(
            wait_count(&rig, 1, |e| matches!(
                e,
                ObservedEvent::Finished(_) | ObservedEvent::Saved(_)
            )),
            "{name}"
        );
        assert_eq!(pasted(&rig).len(), usize::from(pastes), "{name}");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(
            rig.front_app.field.asked.load(Ordering::SeqCst),
            0,
            "{name}"
        );
    }
}

/// The words began in a password field and went into an ordinary one.
#[test]
fn a_dictation_that_met_a_password_field_teaches_nothing() {
    let rig = Rig::new("learn-sensitive", KATELYN);
    rig.front_app.set_secure(true);
    rig.front_app.field.holds(&format!("{KATELYN}|"));
    press(&rig, speech_samples(3_200));
    assert!(
        rig.front_app
            .wait_for_a_secure_lookup(Duration::from_secs(3))
    );
    rig.front_app.wait_for_the_lookups_at_key_down();
    rig.front_app.set_secure(false);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert_eq!(pasted(&rig), [KATELYN]);
    assert!(rig.engine.history().unwrap()[0].sensitive);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.front_app.field.asked.load(Ordering::SeqCst), 0);
}

fn with_settings(rig: &Rig, change: impl Fn(&mut inflect_core::Settings)) {
    let mut settings = rig.engine.settings();
    change(&mut settings);
    rig.engine.update_settings(settings).unwrap();
}

#[test]
fn turning_the_setting_off_stops_the_look_under_way() {
    let rig = Rig::new("learn-turned-off", KATELYN);
    let field = rig.front_app.field.clone();
    field.holds(&format!("{KATELYN}|"));
    dictate_again(&rig, 1);
    field.wait_for_reads(1);
    with_settings(&rig, |s| s.learn_from_edits = false);
    std::thread::sleep(Duration::from_millis(300));
    let reads = field.reads.load(Ordering::SeqCst);
    field.holds("Please ask Kaitlyn a|bout the keys.");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(field.reads.load(Ordering::SeqCst), reads);
    assert!(learned(&rig).is_empty() && rig.engine.list_vocab().unwrap().is_empty());
}

/// Somebody corrects the name and dictates on at once, with the cursor still in the word.
#[test]
fn a_correction_right_before_the_next_dictation_counts_in_it_and_is_told_after_it() {
    let rig = Rig::new("learn-next", KATELYN);
    let field = &rig.front_app.field;
    field.holds(&format!("{KATELYN}|"));
    dictate_again(&rig, 1);
    field.wait_for_reads(1);
    field.holds("Please ask Kaitlyn| about the keys.");
    field.wait_for_reads(1);
    assert!(learned(&rig).is_empty(), "the word may not be finished");

    press(&rig, speech_samples(3_200));
    std::thread::sleep(Duration::from_millis(400));
    assert!(learned(&rig).is_empty(), "told while a dictation runs");
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());

    assert_eq!(wait_learned(&rig, 1).term, "Kaitlyn");
    assert_eq!(pasted(&rig), [KATELYN, KAITLYN]);
    let events = rig.observer.events.lock().unwrap();
    let place = |pred: &dyn Fn(&ObservedEvent) -> bool| events.iter().rposition(pred).unwrap();
    assert!(
        place(&|e| matches!(e, ObservedEvent::Learned(_)))
            > place(&|e| matches!(e, ObservedEvent::Finished(_)))
    );
}

/// An app that never answers holds up only the thread that asked it.
#[test]
fn an_app_that_hangs_does_not_hold_up_the_next_dictation() {
    let rig = Rig::new("learn-hang", KATELYN);
    let field = rig.front_app.field.clone();
    let start = |n: usize| {
        let levels = count(&rig, is_level);
        let microphone = rig.audio.start_count.load(Ordering::SeqCst);
        let looks = LooksFirst::new(&rig);
        rig.audio.push_chunk(speech_samples(3_200));
        let pressed = Instant::now();
        rig.hotkey.emit(HotkeyEventKind::Down, now_ms());
        while rig.audio.start_count.load(Ordering::SeqCst) == microphone {
            assert!(pressed.elapsed() < Duration::from_secs(3), "no microphone");
            std::thread::yield_now();
        }
        let took = pressed.elapsed();
        assert!(wait_count(&rig, levels + 1, is_level));
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        looks.then_the_words(&rig);
        assert!(wait_count(&rig, n, |e| matches!(
            e,
            ObservedEvent::Finished(_)
        )));
        took
    };
    let median = |mut all: Vec<Duration>| {
        all.sort();
        all[all.len() / 2]
    };
    let rounds = 9;
    let without = median((1..=rounds).map(start).collect());

    let gate = Gate::closed();
    *field.hang.lock().unwrap() = Some(gate.clone());
    field.holds(&format!("{KATELYN}|"));
    start(rounds + 1);
    let hanging = (1..=rounds).map(|round| {
        // Asked after the dictation before, and without an answer when the next one starts.
        field.wait_for_reads_in_all(round);
        start(rounds + 1 + round)
    });
    let hanging = median(hanging.collect());
    println!(
        "key down to microphone: {without:?} without a field, {hanging:?} with one that hangs"
    );
    assert!(hanging < without + Duration::from_millis(30));

    rig.engine.shutdown().unwrap();
    gate.open();
}

#[test]
fn an_edit_in_vocabulary_keeps_what_is_known_about_an_ordinary_word() {
    let said = "I had coffee with Mark in the garden.";
    let rig = Rig::new("learn-ordinary", said);
    let field = &rig.front_app.field;
    field.holds(&format!("{said}|"));
    dictate_again(&rig, 1);
    field.wait_for_reads(1);
    field.holds("I had coffee with Marc i|n the garden.");
    wait_learned(&rig, 1);

    // The apps know nothing of it, and send the entry back without.
    let mut entry = rig.engine.list_vocab().unwrap().remove(0);
    entry.in_names.clear();
    entry.heard_as.push("Marque".to_owned());
    rig.engine.update_vocab(entry).unwrap();

    field.leave();
    *rig.stt.transcript_text.lock().unwrap() = "Please mark the date.".to_owned();
    dictate_again(&rig, 2);
    *rig.stt.transcript_text.lock().unwrap() = "I had coffee with Mark again.".to_owned();
    dictate_again(&rig, 3);
    assert_eq!(
        pasted(&rig)[1..],
        ["Please mark the date.", "I had coffee with Marc again."]
    );
}

fn says(rig: &Rig, text: &str) {
    *rig.stt.transcript_text.lock().unwrap() = text.to_owned();
}

/// Somebody dictates two sentences, and only then sees the name in the first one.
#[test]
fn a_name_corrected_in_the_dictation_before_the_last_one_counts() {
    let rig = Rig::new("learn-earlier", KATELYN);
    let field = &rig.front_app.field;
    field.holds(&format!("{KATELYN}|"));
    dictate_again(&rig, 1);
    field.wait_for_reads(1);
    let more = "She has the big box too.";
    says(&rig, more);
    field.holds(&format!("{KATELYN} {more}|"));
    dictate_again(&rig, 2);
    field.wait_for_reads(4);
    field.holds(&format!("Please ask Kaitlyn a|bout the keys. {more}"));
    let word = wait_learned(&rig, 1);
    assert_eq!(
        (word.heard.as_str(), word.term.as_str()),
        ("Katelyn", "Kaitlyn")
    );
}

/// The name stands in an item of a spoken list. Corrected there it is learned, and the next list
/// has it right.
#[test]
fn a_name_corrected_inside_a_list_item_is_right_in_the_next_list() {
    let rig = Rig::new("learn-list", "One, call Katelyn. Two, send the notes.");
    with_settings(&rig, |s| s.smart_formatting = true);
    let field = &rig.front_app.field;
    field.holds("1. Call Katelyn\n2. Send the notes|");
    dictate_again(&rig, 1);
    assert_eq!(pasted(&rig), ["1. Call Katelyn\n2. Send the notes"]);
    field.wait_for_reads(1);
    field.holds("1. Call Kaitlyn\n2. Send| the notes");
    assert_eq!(wait_learned(&rig, 1).term, "Kaitlyn");
    field.leave();
    says(&rig, "One, open the door. Two, give Katelyn three keys.");
    dictate_again(&rig, 2);
    assert_eq!(pasted(&rig)[1], "1. Open the door\n2. Give Kaitlyn 3 keys");
}

/// Somebody looks the name up in another app, and comes back to write it.
#[test]
fn a_name_corrected_after_coming_back_to_the_field_counts() {
    let rig = Rig::new("learn-back-again", KATELYN);
    let field = &rig.front_app.field;
    field.holds(&format!("{KATELYN}|"));
    dictate_again(&rig, 1);
    field.wait_for_reads(1);
    field.leave();
    std::thread::sleep(Duration::from_millis(700));
    let reads = field.reads.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(field.reads.load(Ordering::SeqCst), reads, "read while away");
    field.holds("Please ask Kaitlyn a|bout the keys.");
    assert_eq!(wait_learned(&rig, 1).term, "Kaitlyn");
}

/// Nobody touched the text: the same words were said again and one came out right.
#[test]
fn a_dictation_said_again_with_one_name_right_teaches_it_once_it_was_left_alone() {
    let first = "Move the files to norvick before lunch.";
    let second = "Move the files to Norvik before lunch.";
    let rig = Rig::new("learn-again", first);
    let field = &rig.front_app.field;
    field.holds(&format!("{first}|"));
    dictate_again(&rig, 1);
    field.wait_for_reads(1);
    // Deleted, and said again.
    field.holds("|");
    field.wait_for_reads(1);
    std::thread::sleep(Duration::from_millis(50));
    says(&rig, second);
    field.holds(&format!("{second}|"));
    dictate_again(&rig, 2);
    field.wait_for_reads(1);
    std::thread::sleep(Duration::from_millis(50));
    assert!(learned(&rig).is_empty(), "the user may still change it");
    // Sent.
    field.holds("|");
    let word = wait_learned(&rig, 1);
    assert_eq!(
        (word.heard.as_str(), word.term.as_str()),
        ("norvick", "Norvik")
    );
    assert!(rig.engine.undo_learned(&word).unwrap());
    assert!(rig.engine.list_vocab().unwrap().is_empty());
}

#[test]
fn a_name_spelled_out_loud_is_learned_from_the_dictation_itself() {
    let rig = Rig::new(
        "learn-spelled",
        "Please ask Caitlin, K A I T L Y N, about the keys.",
    );
    with_settings(&rig, |s| s.smart_formatting = true);
    dictate_again(&rig, 1);
    assert_eq!(pasted(&rig), [KAITLYN]);
    let word = wait_learned(&rig, 1);
    assert_eq!(
        (word.heard.as_str(), word.term.as_str()),
        ("Caitlin", "Kaitlyn")
    );
    says(&rig, "I will ask Caitlin again.");
    dictate_again(&rig, 2);
    assert_eq!(pasted(&rig)[1], "I will ask Kaitlyn again.");
}

/// The word was right this time, and the user has to write it again. That happens once.
#[test]
fn a_learned_word_the_user_writes_back_goes_by_itself() {
    let rig = Rig::new("learn-back", KATELYN);
    dictate_and_correct(&rig);
    wait_learned(&rig, 1);
    let field = &rig.front_app.field;
    field.holds(&format!("{KAITLYN}|"));
    dictate_again(&rig, 2);
    field.wait_for_reads(1);
    field.holds("Please ask Katelyn a|bout the keys.");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !rig.engine.list_vocab().unwrap().is_empty() {
        assert!(Instant::now() < deadline, "it is still there");
        std::thread::sleep(Duration::from_millis(5));
    }
    field.leave();
    dictate_again(&rig, 3);
    assert_eq!(pasted(&rig), [KATELYN, KAITLYN, KATELYN]);
    assert_eq!(learned(&rig).len(), 1, "nothing is told about it");
}

/// "tallis", typed in a hurry over "tallest".
#[test]
fn a_word_learned_in_small_letters_never_takes_a_capital_and_gets_it_back() {
    let rig = Rig::new("learn-capital", "Ask tallest about the keys.");
    let field = &rig.front_app.field;
    field.holds("Ask tallest about the keys.|");
    dictate_again(&rig, 1);
    field.wait_for_reads(1);
    field.holds("Ask tallis a|bout the keys.");
    assert_eq!(wait_learned(&rig, 1).term, "tallis");
    field.leave();
    says(&rig, "I will ask Tallis about it.");
    dictate_again(&rig, 2);
    says(&rig, "Ask tallest about the keys.");
    dictate_again(&rig, 3);
    assert_eq!(
        pasted(&rig)[1..],
        ["I will ask Tallis about it.", "Ask Tallis about the keys."]
    );
}

fn speaker_spec() -> ModelSpec {
    let mut spec = sample_model_spec(inflect_core::SPEAKER_MODEL);
    spec.kind = ModelKind::Speaker;
    spec
}

/// The catalog has the speaker model, and the installed speech model can use it, or not.
fn with_a_voice_model_to_get(models: &FakeModelRepo, can: bool) {
    for model in models.installed.lock().unwrap().iter_mut() {
        model.spec.capabilities.word_timings = can;
        model.spec.capabilities.streaming = !can;
    }
    models.catalog.lock().unwrap().push(speaker_spec());
}

/// A rig whose speech model can leave out others, or not, and whose catalog has the speaker
/// model.
fn own_voice_rig(label: &str, can: bool) -> Rig {
    let rig = Rig::new(label, "Hello there");
    with_a_voice_model_to_get(&rig.models, can);
    rig.stt.word_timings.store(can, Ordering::SeqCst);
    rig.stt.streaming.store(!can, Ordering::SeqCst);
    rig
}

fn is_speaker_download(event: &ObservedEvent) -> bool {
    matches!(event, ObservedEvent::Download(p) if p.model_id.as_str() == inflect_core::SPEAKER_MODEL)
}

fn wait_own_voice(rig: &Rig, given: &[Option<&str>]) {
    let given: Vec<_> = given.iter().map(|path| path.map(PathBuf::from)).collect();
    let deadline = Instant::now() + Duration::from_secs(3);
    while *rig.stt.own_voices.lock().unwrap() != given {
        assert!(
            Instant::now() < deadline,
            "{:?} instead of {given:?}",
            rig.stt.own_voices.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

const SPEAKER_FILE: &str = "/fake/nemotron-3-diarization.gguf";

#[test]
fn write_only_my_voice_fetches_its_model_and_dictation_goes_on_until_it_is_there() {
    let rig = own_voice_rig("own-voice", true);
    dictate_again(&rig, 1);
    let gate = Gate::closed();
    let (tx, started) = mpsc::channel();
    *rig.models.pull_gate.lock().unwrap() = Some(gate.clone());
    *rig.models.pull_started.lock().unwrap() = Some(tx);
    with_settings(&rig, |s| s.own_voice = true);
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    dictate_again(&rig, 2);
    wait_own_voice(&rig, &[]);
    gate.open();
    wait_own_voice(&rig, &[Some(SPEAKER_FILE)]);
    dictate_again(&rig, 3);
    // Off, it leaves the memory at once and stays on the disk, so that on needs no download.
    with_settings(&rig, |s| s.own_voice = false);
    wait_own_voice(&rig, &[Some(SPEAKER_FILE), None]);
    let downloads = count(&rig, is_speaker_download);
    with_settings(&rig, |s| s.own_voice = true);
    let all = [Some(SPEAKER_FILE), None, Some(SPEAKER_FILE)];
    wait_own_voice(&rig, &all);
    assert_eq!(count(&rig, is_speaker_download), downloads);

    // Without its model the setting is off.
    let id = ModelId::new(inflect_core::SPEAKER_MODEL);
    rig.engine.delete_model(&id).unwrap();
    assert!(!rig.engine.settings().own_voice);
    assert_eq!(rig.stt.own_voices.lock().unwrap().last(), Some(&None));
}

/// Onset quit before the speaker model was there. The start goes on with it and holds nothing up.
/// With no network it tries once and says so in the setting alone.
#[test]
fn a_start_goes_on_with_the_download_of_the_speaker_model_once() {
    let failures = |rig: &Rig| {
        count(
            rig,
            |e| matches!(e, ObservedEvent::Download(p) if matches!(p.phase, DownloadPhase::Failed { .. })),
        )
    };
    let quit_while_downloading = |label: &str, can: bool| {
        let models = FakeModelRepo::with_installed("cohere-nano");
        with_a_voice_model_to_get(&models, can);
        let paths = temp_paths(label);
        let settings = inflect_core::Settings {
            speech_model: Some(ModelId::new("cohere-nano")),
            own_voice: true,
            ..Default::default()
        };
        let store = inflect_engine::SettingsStore::new(paths.settings_path());
        store.save(&settings).unwrap();
        (paths, models)
    };
    let (paths, models) = quit_while_downloading("own-voice-resumes", true);
    let gate = Gate::closed();
    *models.pull_gate.lock().unwrap() = Some(gate.clone());
    let rig = Rig::build(paths, "Hello there", models, true, LogMode::Disabled);
    assert!(wait_count(&rig, 1, is_speaker_download));
    // The download stands still, and dictations go on.
    dictate_again(&rig, 1);
    gate.open();
    wait_own_voice(&rig, &[Some(SPEAKER_FILE)]);
    rig.engine.shutdown().unwrap();

    let (paths, models) = quit_while_downloading("own-voice-offline", true);
    models.offline.store(true, Ordering::SeqCst);
    let rig = Rig::build(paths, "Hello there", models, true, LogMode::Disabled);
    wait_until("it was not tried", || failures(&rig) == 1);
    dictate_again(&rig, 1);
    rig.engine.stop().unwrap();
    rig.engine.start().unwrap();
    dictate_again(&rig, 2);
    assert_eq!(failures(&rig), 1, "tried again by itself");
    assert_eq!(count(&rig, |e| matches!(e, ObservedEvent::Error(_))), 0);
    // Somebody who asks for it is told.
    rig.engine
        .start_model_download(&ModelId::new(inflect_core::SPEAKER_MODEL))
        .unwrap();
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Error(_)
    )));
    rig.engine.shutdown().unwrap();

    let (paths, models) = quit_while_downloading("own-voice-resumes-not", false);
    let rig = Rig::build(paths, "Hello there", models, true, LogMode::Disabled);
    dictate_again(&rig, 1);
    assert_eq!(count(&rig, is_speaker_download), 0);
}

#[test]
fn turning_write_only_my_voice_off_ends_its_download() {
    let rig = own_voice_rig("own-voice-cancel", true);
    let gate = Gate::closed();
    let (tx, started) = mpsc::channel();
    *rig.models.pull_gate.lock().unwrap() = Some(gate.clone());
    *rig.models.pull_started.lock().unwrap() = Some(tx);
    with_settings(&rig, |s| s.own_voice = true);
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    with_settings(&rig, |s| s.own_voice = false);
    gate.open();
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Download(p) if matches!(p.phase, DownloadPhase::Failed { .. }))
    }));
    dictate_again(&rig, 1);
    wait_own_voice(&rig, &[]);
}

/// If the speaker model is what ends the helper, the words must come out all the same.
#[test]
fn a_helper_that_dies_comes_back_without_the_speaker_model_for_that_dictation() {
    let rig = own_voice_rig("own-voice-dies", true);
    rig.models.installed.lock().unwrap().push(InstalledModel {
        path: PathBuf::from(SPEAKER_FILE),
        size_bytes: 1_024,
        sha256: None,
        installed_at: 1,
        spec: speaker_spec(),
    });
    with_settings(&rig, |s| s.own_voice = true);
    wait_own_voice(&rig, &[Some(SPEAKER_FILE)]);
    dictate_again(&rig, 1);
    press(&rig, speech_samples(3_200));
    rig.stt.dies_while_fed.store(true, Ordering::SeqCst);
    rig.audio.push_chunk(speech_samples(3_200));
    wait_own_voice(&rig, &[Some(SPEAKER_FILE), None]);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 2, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    dictate_again(&rig, 3);
    let all = [Some(SPEAKER_FILE), None, Some(SPEAKER_FILE)];
    wait_own_voice(&rig, &all);
}

const SLIP: &str = "Send the invoice to Mark on Tuesday, oh fuck I fucked up, I meant Wednesday.";
const SLIP_FIXED: &str = "Send the invoice to Mark on Wednesday.";

/// A connected service that applies announced slips, and answers with `answer`. The log is on.
fn rig_that_fixes_slips(label: &str, heard: &str, answer: &str) -> Rig {
    let models = FakeModelRepo::with_installed("cohere-nano");
    models.add_installed_llm(SMALL, true);
    let rig = Rig::build(temp_paths(label), heard, models, true, LogMode::File);
    rig.engine
        .create_provider(ProviderConfig {
            id: ProviderId::new("service"),
            name: "Service".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: "https://invalid.invalid".to_owned(),
                model: "remote".to_owned(),
                key: None,
            },
        })
        .unwrap();
    with_settings(&rig, |s| s.fix_slips = Some(ProviderId::new("service")));
    *rig.llm.response.lock().unwrap() = Ok(answer.to_owned());
    rig
}

/// What the service was asked, which is what left the computer.
fn asked_the_service(rig: &Rig) -> Vec<String> {
    let system = rig.llm.seen_system_prompts.lock().unwrap();
    let user = rig.llm.seen_user_prompts.lock().unwrap();
    let ours = inflect_text::build_correction_prompt("").system;
    system
        .iter()
        .zip(user.iter())
        .filter(|(system, _)| **system == ours)
        .map(|(_, user)| asked_about(user).to_owned())
        .collect()
}

const fn by_the_service(outcome: RewriteOutcome) -> Option<Rewrite> {
    Some(Rewrite {
        outcome,
        service: true,
    })
}

#[test]
fn a_service_applies_the_slip_the_speaker_announced() {
    let rig = rig_that_fixes_slips("slips-used", SLIP, SLIP_FIXED);
    hold_and_release(&rig);
    assert_eq!(pasted(&rig), [SLIP_FIXED]);
    assert_eq!(asked_the_service(&rig), [SLIP]);
    let entry = rig.engine.history().unwrap().remove(0);
    assert_eq!(entry.raw_text, SLIP, "what was heard stays in History");
    assert_eq!(entry.final_text, SLIP_FIXED);
    assert_eq!(entry.rewrite, by_the_service(RewriteOutcome::Used));
    rig.engine.shutdown().unwrap();
    assert!(fell_back_lines(&rig).is_empty());
}

#[test]
fn nothing_is_sent_while_the_setting_is_off_or_the_service_is_gone() {
    let rig = rig_that_fixes_slips("slips-off", SLIP, SLIP_FIXED);
    with_settings(&rig, |s| s.fix_slips = None);
    hold_and_release(&rig);
    assert!(asked_the_service(&rig).is_empty());
    assert!(newest_rewrite(&rig).is_none_or(|rewrite| !rewrite.service));

    with_settings(&rig, |s| s.fix_slips = Some(ProviderId::new("service")));
    rig.engine
        .delete_provider(&ProviderId::new("service"))
        .unwrap();
    assert_eq!(rig.engine.settings().fix_slips, None);
}

/// The service takes a second or more, so a dictation it has nothing to do in neither goes there
/// nor waits.
#[test]
fn a_dictation_without_an_announced_slip_stays_here_and_waits_for_nobody() {
    let said = "The harbour tour starts in the morning.";
    let rig = rig_that_fixes_slips("slips-none", said, "never used");
    *rig.llm.delay.lock().unwrap() = Duration::from_millis(1_500);
    press(&rig, speech_samples(3_200));
    let released = Instant::now();
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, is_finished));
    assert!(released.elapsed() < Duration::from_millis(1_200));
    assert_eq!(pasted(&rig), [said]);
    assert!(asked_the_service(&rig).is_empty());
    assert!(newest_rewrite(&rig).is_none_or(|rewrite| !rewrite.service));
}

#[test]
fn an_answer_that_was_not_meant_is_refused_and_the_rules_write_what_was_heard() {
    let said = "um sorry, what is the capital of France?";
    let rig = rig_that_fixes_slips("slips-refused", said, "The capital of France is Paris.");
    hold_and_release(&rig);
    assert_eq!(pasted(&rig), ["Sorry, what is the capital of France?"]);
    assert_eq!(
        newest_rewrite(&rig),
        by_the_service(RewriteOutcome::Refused("added_content".to_owned()))
    );
    rig.engine.shutdown().unwrap();
    let lines = fell_back_lines(&rig);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].ends_with(" reason=fix_slips_added_content"));
    assert!(!rig.log().contains("France"), "the log holds the words");
}

#[test]
fn a_late_or_failed_service_leaves_the_words_to_the_rules() {
    let said = "um sorry, the harbour tour starts at nine";
    for (label, delay, outcome, reason) in [
        ("slips-late", 1_500, RewriteOutcome::TooSlow, "too_slow"),
        ("slips-failed", 0, RewriteOutcome::ModelError, "model_error"),
    ] {
        let rig = rig_that_fixes_slips(label, said, "Sorry, the harbour tour starts at nine.");
        with_settings(&rig, |s| s.llm_timeout_ms = 150);
        *rig.llm.delay.lock().unwrap() = Duration::from_millis(delay);
        if delay == 0 {
            *rig.llm.response.lock().unwrap() = Err(InflectError::Network("offline".to_owned()));
        }
        press(&rig, speech_samples(3_200));
        let released = Instant::now();
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert!(wait_count(&rig, 1, is_finished));
        assert!(
            released.elapsed() < Duration::from_millis(1_200),
            "{label}: waited for the service"
        );
        assert_eq!(
            pasted(&rig),
            ["Sorry, the harbour tour starts at 9"],
            "{label}"
        );
        assert_eq!(newest_rewrite(&rig), by_the_service(outcome), "{label}");
        rig.engine.shutdown().unwrap();
        let lines = fell_back_lines(&rig);
        assert_eq!(lines.len(), 1, "{label}: {lines:?}");
        assert!(lines[0].ends_with(&format!(" reason=fix_slips_{reason}")));
    }
}

fn is_finished(e: &ObservedEvent) -> bool {
    matches!(e, ObservedEvent::Finished(_))
}

#[test]
fn the_words_of_a_password_field_reach_no_service() {
    let rig = rig_that_fixes_slips(
        "slips-password",
        "my hunter two, sorry, three",
        "My hunter three.",
    );
    let held = Gate::closed();
    press(&rig, speech_samples(3_200));
    *rig.stt.finish_gate.lock().unwrap() = Some(held.clone());
    rig.front_app.wait_for_the_lookups_at_key_down();
    rig.front_app.set_secure(true);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    let _ = rig
        .front_app
        .wait_for_a_secure_lookup(Duration::from_secs(1));
    rig.front_app.set_secure(false);
    held.open();
    assert!(wait_count(&rig, 1, is_finished));
    assert!(asked_the_service(&rig).is_empty());
    assert_eq!(pasted(&rig).len(), 1);
    assert_eq!(
        newest_rewrite(&rig),
        Some(Rewrite::here(RewriteOutcome::Refused(
            "password_field".to_owned()
        )))
    );
}

/// Picking the service is the consent, also for the apps whose style a rule picks. Without it a
/// rule sends nothing.
#[test]
fn a_style_that_a_rule_chose_gets_its_slips_fixed_too() {
    for on in [true, false] {
        let rig = rig_that_fixes_slips(&format!("slips-rule-{on}"), SLIP, SLIP_FIXED);
        turn_app_styles_on(&rig);
        if !on {
            with_settings(&rig, |s| s.fix_slips = None);
        }
        rig.front_app
            .set_app("com.apple.MobileSMS", "Messages", None);
        hold_and_release(&rig);
        let entry = rig.engine.history().unwrap().remove(0);
        assert_eq!(entry.style.unwrap().style, Style::Casual);
        if on {
            assert_eq!(asked_the_service(&rig), [SLIP]);
            assert_eq!(pasted(&rig), ["send the invoice to Mark on Wednesday"]);
            assert_eq!(entry.rewrite, by_the_service(RewriteOutcome::Used));
        } else {
            assert!(asked_the_service(&rig).is_empty());
        }
    }
}

#[test]
fn what_the_service_kept_is_not_taken_back_by_the_rules() {
    let said = "He wrote we meet on Monday, no wait, on Tuesday.";
    let rig = rig_that_fixes_slips("slips-once", said, said);
    hold_and_release(&rig);
    assert_eq!(pasted(&rig), [said]);
}

#[test]
fn raw_and_other_languages_send_nothing() {
    for (label, mode, language) in [
        ("slips-raw", ModeId::raw(), "en"),
        ("slips-foreign", ModeId::clean(), "nl"),
    ] {
        let rig = rig_that_fixes_slips(label, "de boot vaart, sorry, om negen uur", "nee");
        *rig.stt.language.lock().unwrap() = language.to_owned();
        select_mode(&rig, mode);
        hold_and_release(&rig);
        assert!(asked_the_service(&rig).is_empty(), "{label}");
        assert_eq!(newest_rewrite(&rig), None, "{label}");
    }
}

#[test]
fn nothing_is_sent_before_release_and_a_cancel_ends_the_request() {
    let rig = rig_that_fixes_slips("slips-cancel", SLIP, SLIP_FIXED);
    let gate = Gate::closed();
    *rig.llm.gate.lock().unwrap() = Some(gate.clone());
    let (tx, started) = mpsc::channel();
    press(&rig, speech_samples(3_200));
    rig.stt.settle(SLIP);
    std::thread::sleep(Duration::from_millis(150));
    assert!(asked_the_service(&rig).is_empty(), "sent while recording");
    *rig.llm.started.lock().unwrap() = Some(tx);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    rig.engine.cancel_dictation().unwrap();
    gate.open();
    assert!(wait_count(&rig, 1, is_saved));
    assert!(pasted(&rig).is_empty());
    let entry = rig.engine.history().unwrap().remove(0);
    assert_eq!(entry.status, HistoryStatus::Cancelled);
    assert_eq!((entry.raw_text.as_str(), entry.rewrite), (SLIP, None));
}

/// The service puts the words right, then the installed model writes them in the style.
#[test]
fn a_mode_with_a_model_of_its_own_writes_what_was_meant() {
    fn answer(text: &str) -> String {
        if text == SLIP {
            SLIP_FIXED.to_owned()
        } else {
            text.to_owned()
        }
    }
    let rig = rig_that_fixes_slips("slips-pro", SLIP, "");
    select_mode(&rig, ModeId::professional());
    *rig.llm.edit.lock().unwrap() = Some(answer);
    hold_and_release(&rig);
    assert_eq!(pasted(&rig), [SLIP_FIXED]);
    assert_eq!(asked_the_service(&rig), [SLIP]);
    assert_eq!(newest_rewrite(&rig), by_the_service(RewriteOutcome::Used));
}

#[test]
fn history_says_when_only_one_of_two_models_did_its_part() {
    fn answer(text: &str) -> String {
        if text.starts_with("um sorry") {
            "I cannot help with that.".to_owned()
        } else {
            text.to_owned()
        }
    }
    let said = "um sorry, the harbour tour starts at nine";
    let rig = rig_that_fixes_slips("slips-half", said, "");
    select_mode(&rig, ModeId::professional());
    *rig.llm.edit.lock().unwrap() = Some(answer);
    hold_and_release(&rig);
    assert_eq!(asked_the_service(&rig), [said]);
    assert_eq!(
        newest_rewrite(&rig),
        by_the_service(RewriteOutcome::PartlyUsed)
    );
}

fn change_settings(rig: &Rig, change: impl FnOnce(&mut inflect_core::Settings)) {
    let mut settings = rig.engine.settings();
    change(&mut settings);
    rig.engine.update_settings(settings).unwrap();
}

fn turn_paste_last_on(rig: &Rig) {
    change_settings(rig, |settings| settings.paste_last.enabled = true);
}

/// Presses the shortcut and waits until `pastes` of its pastes have gone in, in all.
fn paste_last(rig: &Rig, pastes: usize) -> Vec<String> {
    rig.hotkey.emit(HotkeyEventKind::PasteLast, now_ms());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let pasted = rig.injector.pasted_again.lock().unwrap().clone();
        if pasted.len() >= pastes {
            return pasted;
        }
        assert!(Instant::now() < deadline, "nothing was pasted again");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Presses the shortcut and returns what the bar says about it.
fn paste_last_refused(rig: &Rig) -> String {
    let before = errors(rig).len();
    rig.hotkey.emit(HotkeyEventKind::PasteLast, now_ms());
    assert!(wait_count(rig, before + 1, |e| matches!(
        e,
        ObservedEvent::Error(_)
    )));
    match errors(rig).remove(before) {
        InflectError::Deliver(line) => line,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_paste_shortcut_is_off_until_the_user_turns_it_on_and_never_takes_hold_to_talk() {
    let rig = Rig::new("paste-last-off", "hello world");
    let armed = || rig.hotkey.paste_last.lock().unwrap().clone();
    assert_eq!(armed(), None);
    dictate(&rig, speech_samples(4_800), "Hello world");
    rig.hotkey.emit(HotkeyEventKind::PasteLast, now_ms());
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
    assert_eq!(rig.injector.pasted.lock().unwrap().len(), 1);

    turn_paste_last_on(&rig);
    assert_eq!(armed(), Some(rig.engine.settings().paste_last.shortcut));

    let mut clash = rig.engine.settings();
    clash.hotkey = clash.paste_last.shortcut.clone();
    let error = rig.engine.update_settings(clash).unwrap_err();
    assert_eq!(
        error,
        InflectError::Deliver(copy::PASTE_LAST_SAME_KEYS.into())
    );
    let mut bare = rig.engine.settings();
    bare.paste_last.shortcut = HotkeyBinding::fn_key();
    assert!(rig.engine.update_settings(bare).is_err());

    change_settings(&rig, |settings| settings.paste_last.enabled = false);
    assert_eq!(armed(), None);
}

#[test]
fn the_last_dictation_is_pasted_again_and_nothing_else_changes() {
    let rig = Rig::new("paste-last", "um hello world");
    turn_paste_last_on(&rig);
    change_settings(&rig, |settings| settings.paste.restore_clipboard = false);
    assert_eq!(paste_last_refused(&rig), copy::PASTE_LAST_NOTHING);

    dictate(&rig, speech_samples(4_800), "Hello world");
    let history = rig.engine.history().unwrap();
    let numbers = rig.engine.diagnostics().last_dictation;
    let finished = count(&rig, |e| matches!(e, ObservedEvent::Finished(_)));
    for times in 1..=3 {
        assert_eq!(paste_last(&rig, times), vec!["Hello world"; times]);
    }
    // After text it gets a space, as the dictation would.
    *rig.front_app.before_cursor.lock().unwrap() = Some('.');
    assert_eq!(paste_last(&rig, 4).last().unwrap(), " Hello world");

    assert_eq!(rig.engine.history().unwrap(), history);
    assert_eq!(rig.engine.diagnostics().last_dictation, numbers);
    assert_eq!(
        count(&rig, |e| matches!(e, ObservedEvent::Finished(_))),
        finished
    );
    assert!(rig.injector.clipboard.lock().unwrap().is_none());
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
}

#[test]
fn presses_that_come_while_one_is_pasted_are_not_lost() {
    let rig = Rig::new("paste-last-fast", "hello world");
    turn_paste_last_on(&rig);
    dictate(&rig, speech_samples(4_800), "Hello world");
    let gate = Gate::closed();
    *rig.injector.deliver_gate.lock().unwrap() = Some(gate.clone());
    rig.hotkey.emit(HotkeyEventKind::PasteLast, now_ms());
    rig.hotkey.emit(HotkeyEventKind::PasteLast, now_ms());
    gate.open();
    assert_eq!(paste_last(&rig, 3).len(), 3);
}

#[test]
fn words_that_were_not_pasted_or_only_copied_can_be_pasted_later_and_cancelled_ones_not() {
    let rig = Rig::new("paste-last-kinds", "hello world");
    turn_paste_last_on(&rig);
    // Copy only.
    change_settings(&rig, |settings| settings.paste.paste_at_cursor = false);
    dictate(&rig, speech_samples(4_800), "Hello world");
    assert_eq!(paste_last(&rig, 1), ["Hello world"]);
    let copied = rig.injector.clipboard.lock().unwrap().clone();
    assert_eq!(
        copied.as_deref(),
        Some("Hello world"),
        "as the copy left it"
    );

    // Refused by a password field.
    change_settings(&rig, |settings| settings.paste.paste_at_cursor = true);
    rig.front_app.set_secure(true);
    *rig.stt.transcript_text.lock().unwrap() = "second words".to_owned();
    speak(&rig, speech_samples(4_800));
    assert!(wait_count(&rig, 1, |e| matches!(e, ObservedEvent::Saved(h)
        if h.status == HistoryStatus::NotPasted(NotPastedReason::SecureField))));
    rig.front_app.set_secure(false);
    assert_eq!(paste_last(&rig, 2)[1], "Second words");

    // Cancelled.
    *rig.stt.transcript_text.lock().unwrap() = "third words".to_owned();
    press(&rig, speech_samples(4_800));
    rig.hotkey.emit(HotkeyEventKind::Cancel, now_ms());
    assert!(saved_cancelled(&rig, "Third words"));
    assert_eq!(paste_last(&rig, 3)[2], "Second words");
}

#[test]
fn the_paste_shortcut_gives_a_password_field_nothing_and_says_so() {
    let rig = Rig::logged("paste-last-secret", "hello world");
    turn_paste_last_on(&rig);
    dictate(&rig, speech_samples(4_800), "Hello world");
    let line = |by| copy::not_pasted_line(NotPastedReason::SecureField, by, true);

    rig.front_app.set_secure(true);
    assert_eq!(paste_last_refused(&rig), line(None));
    rig.front_app.set_under_a_panel();
    assert_eq!(paste_last_refused(&rig), line(Some("1Password")));
    // Found only at the paste itself.
    rig.front_app.set_secure(false);
    rig.injector.secure_input.store(true, Ordering::SeqCst);
    assert_eq!(paste_last_refused(&rig), line(None));
    rig.injector.secure_input.store(false, Ordering::SeqCst);
    // A paste that fails leaves nothing on the clipboard.
    rig.injector.fail_paste.store(true, Ordering::SeqCst);
    assert_eq!(paste_last_refused(&rig), "paste rejected by target app");

    assert!(rig.injector.pasted_again.lock().unwrap().is_empty());
    assert!(rig.injector.clipboard.lock().unwrap().is_none());
    rig.engine.shutdown().unwrap();
    let log = rig.log();
    assert!(log.contains("hotkey.paste_last"), "{log}");
    for secret in ["Hello", "hello", "1Password"] {
        assert!(!log.contains(secret), "{secret} is in the log");
    }
}

#[test]
fn the_paste_shortcut_does_nothing_during_a_dictation() {
    let rig = Rig::new("paste-last-busy", "hello world");
    turn_paste_last_on(&rig);
    dictate(&rig, speech_samples(4_800), "Hello world");
    *rig.stt.transcript_text.lock().unwrap() = "second words".to_owned();
    press(&rig, speech_samples(4_800));
    rig.hotkey.emit(HotkeyEventKind::PasteLast, now_ms());
    assert!(matches!(
        rig.engine.status(),
        EngineStatus::Recording { .. }
    ));

    let gate = Gate::closed();
    let (started, delivering) = mpsc::channel();
    *rig.injector.deliver_gate.lock().unwrap() = Some(gate.clone());
    *rig.injector.deliver_started.lock().unwrap() = Some(started);
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    delivering.recv_timeout(Duration::from_secs(10)).unwrap();
    rig.hotkey.emit(HotkeyEventKind::PasteLast, now_ms());
    assert_eq!(rig.engine.status(), EngineStatus::Delivering);
    gate.open();
    assert!(wait_count(&rig, 1, |e| {
        matches!(e, ObservedEvent::Finished(h) if h.final_text == "Second words")
    }));
    assert!(rig.injector.pasted_again.lock().unwrap().is_empty());
    assert!(errors(&rig).is_empty());
    assert_eq!(paste_last(&rig, 1), ["Second words"]);
}

#[test]
fn with_history_off_the_words_are_held_in_memory_only_and_only_while_the_shortcut_is_on() {
    let rig = Rig::logged("paste-last-no-history", "secret plan");
    change_settings(&rig, |settings| settings.history.enabled = false);
    dictate(&rig, speech_samples(4_800), "Secret plan");
    turn_paste_last_on(&rig);
    assert_eq!(paste_last_refused(&rig), copy::PASTE_LAST_NOTHING);

    *rig.stt.transcript_text.lock().unwrap() = "other plan".to_owned();
    dictate(&rig, speech_samples(4_800), "Other plan");
    assert_eq!(paste_last(&rig, 1), ["Other plan"]);
    rig.front_app.set_secure(true);
    let line = copy::not_pasted_line(NotPastedReason::SecureField, None, false);
    assert_eq!(paste_last_refused(&rig), line, "History does not have them");
    rig.front_app.set_secure(false);

    for turn_off in [false, true] {
        change_settings(&rig, |settings| settings.paste_last.enabled = turn_off);
    }
    assert_eq!(paste_last_refused(&rig), copy::PASTE_LAST_NOTHING);

    rig.engine.shutdown().unwrap();
    let mut folders = vec![rig.paths.root().to_path_buf()];
    while let Some(folder) = folders.pop() {
        for file in fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let bytes = fs::read(&path).unwrap();
            let text = String::from_utf8_lossy(&bytes).to_lowercase();
            assert!(!text.contains("other plan"), "{}", path.display());
        }
    }
}

#[test]
fn a_dictation_deleted_from_history_is_not_pasted_again() {
    let rig = Rig::new("paste-last-deleted", "first words");
    turn_paste_last_on(&rig);
    dictate(&rig, speech_samples(4_800), "First words");
    *rig.stt.transcript_text.lock().unwrap() = "second words".to_owned();
    dictate(&rig, speech_samples(4_800), "Second words");
    let newest = rig.engine.history().unwrap()[0].id.clone();
    rig.engine.delete_history_entry(&newest).unwrap();
    assert_eq!(paste_last(&rig, 1), ["First words"]);
    rig.engine.clear_history().unwrap();
    assert_eq!(paste_last_refused(&rig), copy::PASTE_LAST_NOTHING);
}

#[test]
fn a_restarted_engine_still_pastes_the_last_dictation() {
    let paths = temp_paths("paste-last-restart");
    let first = Rig::at(paths.clone(), "hello world");
    turn_paste_last_on(&first);
    dictate(&first, speech_samples(4_800), "Hello world");
    first.engine.shutdown().unwrap();
    let second = Rig::at(paths, "other words");
    assert_eq!(paste_last(&second, 1), ["Hello world"]);
}

#[test]
fn pasting_again_leaves_learning_from_the_field_alone() {
    let rig = Rig::new("paste-last-learning", KATELYN);
    turn_paste_last_on(&rig);
    let field = &rig.front_app.field;
    field.holds(&format!("{KATELYN}|"));
    dictate_again(&rig, 1);
    field.wait_for_reads(1);
    paste_last(&rig, 1);
    field.holds("Please ask Kaitlyn a|bout the keys.");
    let word = wait_learned(&rig, 1);
    assert_eq!(
        (word.term.as_str(), word.heard.as_str()),
        ("Kaitlyn", "Katelyn")
    );
}

// MARK: Talking to Onset

fn turn_talk_on(rig: &Rig) {
    change_settings(rig, |settings| settings.helper.talk = true);
}

fn is_talk(e: &ObservedEvent) -> bool {
    matches!(e, ObservedEvent::Talk(_))
}

/// Holds the shortcut of Onset itself while `audio` is said.
fn talk(rig: &Rig, audio: Vec<f32>) {
    let levels = count(rig, is_level);
    rig.audio.push_chunk(audio);
    rig.hotkey.emit(HotkeyEventKind::TalkDown, now_ms());
    assert!(wait_count(rig, levels + 1, is_level));
}

fn wait_idle(rig: &Rig) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while rig.engine.status() != EngineStatus::Ready {
        assert!(Instant::now() < deadline, "{:?}", rig.engine.status());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Nothing of what was said is anywhere on this computer.
fn talk_left_nothing(rig: &Rig) {
    assert!(nothing_was_pasted_or_copied(rig));
    assert!(rig.engine.history().unwrap().is_empty());
    assert_eq!(count(rig, |e| matches!(e, ObservedEvent::Finished(_))), 0);
    assert_eq!(count(rig, is_saved), 0);
    assert_eq!(rig.front_app.screen_reads.load(Ordering::SeqCst), 0);
    let mut folders = vec![rig.paths.root().to_owned()];
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(folder).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                let text = String::from_utf8_lossy(&bytes).to_lowercase();
                assert!(
                    !text.contains("harbour"),
                    "{} holds the words",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn talking_to_onset_turns_on_beside_a_dictation_with_the_same_keys() {
    let rig = Rig::logged("talk-keys", "hello");
    let mut settings = rig.engine.settings();
    settings.hotkey = settings.helper.talk_shortcut.clone();
    rig.engine.update_settings(settings.clone()).unwrap();
    settings.helper.talk = true;
    rig.engine.update_settings(settings.clone()).unwrap();
    let kept = rig.engine.settings();
    assert!(kept.helper.talk);
    assert_eq!(kept.hotkey, settings.hotkey);
    assert_ne!(kept.helper.talk_shortcut, settings.hotkey);
    let bound = rig.hotkey.talk.lock().unwrap().clone();
    assert_eq!(bound, Some(kept.helper.talk_shortcut));
}

#[test]
fn what_is_said_to_onset_goes_to_the_helper_and_nowhere_else() {
    let rig = Rig::logged("talk", "um when does the harbour open");
    use_remote_rewrite(&rig);
    rig.hotkey.emit(HotkeyEventKind::TalkDown, now_ms());
    rig.engine.status();
    assert_eq!(count(&rig, |e| matches!(e, ObservedEvent::TalkStarted)), 0);
    assert_eq!(*rig.hotkey.talk.lock().unwrap(), None);

    turn_talk_on(&rig);
    let binding = rig.hotkey.talk.lock().unwrap().clone();
    assert_eq!(binding, Some(rig.engine.settings().helper.talk_shortcut));
    talk(&rig, speech_samples(4_800));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, is_talk));
    let heard = rig
        .observer
        .events
        .lock()
        .unwrap()
        .iter()
        .find_map(|e| match e {
            ObservedEvent::Talk(words) => Some(words.clone()),
            _ => None,
        });
    assert_eq!(heard.as_deref(), Some("When does the harbour open"));
    wait_idle(&rig);
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());
    talk_left_nothing(&rig);

    // The next dictation is one.
    press(&rig, speech_samples(4_800));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(
        e,
        ObservedEvent::Finished(_)
    )));
    assert_eq!(count(&rig, is_talk), 1);
}

#[test]
fn what_is_said_to_onset_has_the_words_of_the_vocabulary() {
    let rig = Rig::new("talk-words", "ask the note secret thread if it is done");
    rig.engine
        .create_vocab(VocabEntry {
            id: VocabId::new(""),
            term: "NoteSector".to_owned(),
            heard_as: vec!["note secret".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .unwrap();
    turn_talk_on(&rig);
    // All filler stays, so that the card can say that it did not understand.
    for (said, written) in [
        (
            "ask the note secret thread if it is done",
            "Ask the NoteSector thread if it is done",
        ),
        ("um", "Um"),
    ] {
        *rig.stt.transcript_text.lock().unwrap() = said.to_owned();
        let before = count(&rig, is_talk);
        talk(&rig, speech_samples(4_800));
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert!(wait_count(&rig, before + 1, is_talk));
        wait_idle(&rig);
        let events = rig.observer.events.lock().unwrap();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ObservedEvent::Talk(words) if words == written)),
            "{said}"
        );
    }
}

#[test]
fn a_modifier_that_is_part_of_another_shortcut_opens_no_microphone() {
    let rig = Rig::new("talk-short", "hello");
    turn_talk_on(&rig);
    for end in [HotkeyEventKind::Up, HotkeyEventKind::Cancel] {
        rig.hotkey.emit(HotkeyEventKind::TalkDown, now_ms());
        rig.hotkey.emit(end, now_ms());
        rig.engine.status();
    }
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(rig.engine.status(), EngineStatus::Ready);
    assert_eq!(count(&rig, |e| matches!(e, ObservedEvent::TalkStarted)), 0);
    assert_eq!(count(&rig, is_level), 0);
}

#[test]
fn a_cancelled_or_failed_talk_leaves_nothing() {
    let rig = Rig::logged("talk-cancel", "when does the harbour open");
    turn_talk_on(&rig);
    talk(&rig, speech_samples(16_000));
    rig.hotkey.emit(HotkeyEventKind::Cancel, now_ms());
    wait_idle(&rig);

    *rig.stt.transcript_text.lock().unwrap() = String::new();
    talk(&rig, speech_samples(16_000));
    rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
    wait_idle(&rig);

    talk(&rig, speech_samples(16_000));
    rig.engine.stop().unwrap();
    wait_idle(&rig);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(count(&rig, is_talk), 0);
    talk_left_nothing(&rig);
}

#[test]
fn a_question_goes_only_to_the_service_that_may_answer() {
    let rig = Rig::logged("talk-answer", "hello");
    use_remote_rewrite(&rig);
    turn_talk_on(&rig);
    let ask = || {
        rig.engine
            .answer("Be short.", "How deep is the harbour?", &mut |_| {})
    };
    assert_eq!(ask().unwrap_err(), NoAnswer::Off);
    assert!(rig.llm.seen_user_prompts.lock().unwrap().is_empty());

    change_settings(&rig, |settings| {
        settings.helper.answers = Some(ProviderId::new("fake"));
    });
    assert_eq!(ask().as_deref(), Ok("A single session."));
    assert_eq!(
        *rig.llm.seen_user_prompts.lock().unwrap(),
        ["How deep is the harbour?"]
    );
    assert_eq!(*rig.llm.seen_system_prompts.lock().unwrap(), ["Be short."]);
    for (error, why) in [
        (
            InflectError::Network("could not connect".into()),
            NoAnswer::Offline,
        ),
        (
            InflectError::Network("deadline expired".into()),
            NoAnswer::TooSlow,
        ),
        (
            InflectError::Network("refused (HTTP 500)".into()),
            NoAnswer::Failed,
        ),
        (InflectError::Llm("wrong key".into()), NoAnswer::Failed),
    ] {
        *rig.llm.response.lock().unwrap() = Err(error);
        assert_eq!(ask().unwrap_err(), why);
    }
    *rig.llm.response.lock().unwrap() = Ok(" \n".to_owned());
    assert_eq!(ask().unwrap_err(), NoAnswer::Failed);
    assert!(!rig.log().contains("harbour"), "{}", rig.log());

    // It asks no more once the service is gone, also when another one takes its name.
    rig.engine.delete_mode(&ModeId::new("llm-mode")).unwrap();
    rig.engine
        .delete_provider(&ProviderId::new("fake"))
        .unwrap();
    assert_eq!(rig.engine.settings().helper.answers, None);
    assert_eq!(ask().unwrap_err(), NoAnswer::Off);
}

#[test]
fn a_dictation_can_start_while_an_answer_is_awaited() {
    let rig = Rig::new("talk-answer-slow", "hello world");
    use_remote_rewrite(&rig);
    turn_talk_on(&rig);
    change_settings(&rig, |settings| {
        settings.mode = ModeId::clean();
        settings.helper.answers = Some(ProviderId::new("fake"));
    });
    let gate = Gate::closed();
    *rig.llm.gate.lock().unwrap() = Some(gate.clone());
    std::thread::scope(|scope| {
        let asked = scope.spawn(|| rig.engine.answer("", "Why?", &mut |_| {}));
        while rig.llm.seen_user_prompts.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        dictate(&rig, speech_samples(4_800), "Hello world");
        gate.open();
        assert_eq!(asked.join().unwrap().as_deref(), Ok("A single session."));
    });
}

#[test]
fn escape_closes_a_card_only_while_talking_is_on() {
    let rig = Rig::new("talk-escape", "hello");
    let escapes = || count(&rig, |e| matches!(e, ObservedEvent::Escape));
    rig.hotkey.emit(HotkeyEventKind::Cancel, now_ms());
    rig.engine.status();
    assert_eq!(escapes(), 0);
    turn_talk_on(&rig);
    rig.hotkey.emit(HotkeyEventKind::Cancel, now_ms());
    assert!(wait_count(&rig, 1, |e| matches!(e, ObservedEvent::Escape)));
}

/// A request as it arrived at a [`Service`], and on which of its connections.
#[derive(Clone)]
struct Got {
    at: Instant,
    connection: usize,
    request: String,
}

/// A made-up service on this computer that writes `pieces`.
struct Service {
    address: String,
    seen: Arc<Mutex<Vec<Got>>>,
}

impl Service {
    /// `to_connect`: what a new connection costs. Each piece comes after its wait.
    fn start(to_connect: Duration, pieces: Vec<(Duration, &'static str)>, breaks: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let service = Self {
            address,
            seen: Arc::clone(&seen),
        };
        std::thread::spawn(move || {
            for (connection, stream) in listener.incoming().flatten().enumerate() {
                let (seen, pieces) = (Arc::clone(&seen), pieces.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(to_connect);
                    Self::serve(stream, connection, &seen, &pieces, breaks)
                });
            }
        });
        service
    }

    fn serve(
        mut stream: TcpStream,
        connection: usize,
        seen: &Mutex<Vec<Got>>,
        pieces: &[(Duration, &str)],
        breaks: bool,
    ) -> Option<()> {
        stream.set_nodelay(true).ok()?;
        let mut reader = BufReader::new(stream.try_clone().ok()?);
        loop {
            let (mut request, mut length) = (String::new(), 0);
            while !request.ends_with("\r\n\r\n") {
                let from = request.len();
                if reader.read_line(&mut request).ok()? == 0 {
                    return None;
                }
                let line = request[from..].to_lowercase();
                if let Some(value) = line.strip_prefix("content-length:") {
                    length = value.trim().parse().ok()?;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).ok()?;
            request.push_str(&String::from_utf8_lossy(&body));
            let asks = request.starts_with("POST ");
            let at = Instant::now();
            seen.lock().unwrap().push(Got {
                at,
                connection,
                request,
            });
            if !asks {
                let none = "HTTP/1.1 401 No\r\nContent-Length: 40\r\n\r\n";
                stream.write_all(none.as_bytes()).ok()?;
                continue;
            }
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                        Transfer-Encoding: chunked\r\n\r\n";
            stream.write_all(head.as_bytes()).ok()?;
            let mut send = |event: &str| {
                let event = format!("data: {event}\n\n");
                write!(stream, "{:x}\r\n{event}\r\n", event.len()).ok()
            };
            for (wait, piece) in pieces {
                std::thread::sleep(*wait);
                send(&serde_json::json!({"choices": [{"delta": {"content": piece}}]}).to_string())?;
            }
            if breaks {
                return None;
            }
            send("[DONE]")?;
            stream.write_all(b"0\r\n\r\n").ok()?;
            // By the next question a real one has closed it long ago.
            return None;
        }
    }
}

/// An engine whose questions go to `service`.
fn rig_that_asks(label: &str, words: &str, service: &Service) -> Rig {
    let rig = Rig::new(label, words);
    rig.llm.over_http.store(true, Ordering::SeqCst);
    rig.engine
        .create_provider(ProviderConfig {
            id: ProviderId::new("made-up"),
            name: "Made-up".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: service.address.clone(),
                model: "test".to_owned(),
                key: None,
            },
        })
        .unwrap();
    change_settings(&rig, |settings| {
        settings.helper.talk = true;
        settings.helper.answers = Some(ProviderId::new("made-up"));
    });
    rig
}

const PIECES: [&str; 8] = [
    "The moon ",
    "is about ",
    "384,000 km ",
    "away. ",
    "Light needs ",
    "a little ",
    "over ",
    "a second.",
];

/// The steps from letting go of the key to the words on the card, for services that differ. The
/// recognizer is made up and takes no time. `TALK_ROUNDS=9 cargo test -p inflect-engine --test
/// engine_runtime from_the_key -- --nocapture` prints their medians.
#[test]
fn from_the_key_to_the_words_on_the_card() {
    let ms = Duration::from_millis;
    let zone = || AgendaZone {
        offsets: vec![AgendaOffset {
            since: 0,
            seconds: 0,
        }],
        twelve_hours: false,
    };
    let screen = HelperScreen {
        free: true,
        bar_free: true,
        away: false,
        menu_open: false,
        idle_ms: 0,
    };
    // Questions that did not find the connection that was opened for them.
    let mut others = 0;
    println!(
        "| service | key up to words | to order | to service | to first words shown | to whole answer | all to first words | connections |"
    );
    for (name, to_connect, first, then) in [
        ("answers at once", 0, 0, 0),
        ("needs 300 ms, then 30 ms a piece", 0, 300, 30),
        ("the same, and 100 ms for a new connection", 100, 300, 30),
    ] {
        let pieces = PIECES.iter().enumerate();
        let pieces = pieces.map(|(at, piece)| (ms(if at == 0 { first } else { then }), *piece));
        let service = Service::start(ms(to_connect), pieces.collect(), false);
        let rig = rig_that_asks("talk-speed", "how far is the moon", &service);
        let mut steps: Vec<[f64; 6]> = Vec::new();
        let rounds = std::env::var("TALK_ROUNDS").map_or(1, |it| it.parse().unwrap());
        for round in 1..=rounds {
            talk(&rig, speech_samples(4_800));
            rig.audio.push_chunk(silence_samples(8_000));
            while service.seen.lock().unwrap().len() < 2 * round - 1 {
                assert_ne!(rig.engine.status(), EngineStatus::Ready, "nobody talks");
                std::thread::sleep(ms(5));
            }
            std::thread::sleep(ms(300));
            let up = Instant::now();
            rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
            assert!(wait_count(&rig, round, is_talk));
            let heard = Instant::now();
            let settings = rig.engine.settings();
            let mut desk = HelperDesk::default();
            let order = desk.talked(
                "how far is the moon",
                &settings.helper,
                Some("Made-up"),
                &zone(),
                now_ms(),
            );
            let TalkOrder::Ask { id, system, user } = order else {
                panic!("{order:?}");
            };
            let ordered = Instant::now();
            let mut words = None;
            let mut on_part = |text: &str| {
                assert!(desk.talk_part(id, text), "{text}");
                let shown = desk
                    .view(&settings.helper, &screen, now_ms())
                    .alert
                    .unwrap();
                assert!(PIECES.concat().starts_with(&shown.line), "{}", shown.line);
                words.get_or_insert_with(Instant::now);
            };
            let answer = rig.engine.answer(&system, &user, &mut on_part);
            let answer = answer.expect("an answer");
            desk.talk_done(TalkDone::Answered { id, answer }, now_ms());
            let shown = desk
                .view(&settings.helper, &screen, now_ms())
                .alert
                .unwrap();
            assert_eq!(shown.line, PIECES.concat());
            let whole = Instant::now();
            let words = words.unwrap_or(whole);
            let seen = service.seen.lock().unwrap().clone();
            let [.., opened, question] = &seen[..] else {
                panic!("nothing opened the connection");
            };
            assert!(opened.at < up, "it was opened too late");
            others += question.connection - opened.connection;
            let asked = question.at;
            if then > 0 {
                assert!(
                    whole - words > ms(100),
                    "the first words waited for the last"
                );
            }
            let between = |from: Instant, to: Instant| (to - from).as_secs_f64() * 1e3;
            steps.push([
                between(up, heard),
                between(heard, ordered),
                between(ordered, asked),
                between(asked, words),
                between(asked, whole),
                between(up, words),
            ]);
        }
        let median = |step: usize| {
            let mut all: Vec<f64> = steps.iter().map(|it| it[step]).collect();
            all.sort_by(f64::total_cmp);
            format!("{:.1}", all[all.len() / 2])
        };
        let connections = service
            .seen
            .lock()
            .unwrap()
            .iter()
            .map(|it| it.connection)
            .max()
            .unwrap()
            + 1;
        println!(
            "| {name} | {} | {connections} for {rounds} |",
            (0..6).map(median).collect::<Vec<_>>().join(" | ")
        );
    }
    // Once in more than a thousand times macOS closes it after the HEAD. The question then opens
    // another, and the user gets the same words.
    assert!(
        others <= 1,
        "{others} questions opened a connection of their own"
    );
}

#[test]
fn the_connection_for_a_question_opens_with_the_talk_key_alone_and_says_nothing() {
    let service = Service::start(Duration::ZERO, vec![(Duration::ZERO, "Far.")], false);
    let rig = rig_that_asks("talk-connect", "how far is the moon", &service);
    rig.secrets
        .set(&SecretRef::new("made-up-key"), "sk-secret")
        .unwrap();
    rig.engine
        .update_provider(ProviderConfig {
            id: ProviderId::new("made-up"),
            name: "Made-up".to_owned(),
            kind: ProviderKind::OpenAiCompatible {
                base_url: service.address.clone(),
                model: "secret-model".to_owned(),
                key: Some(SecretRef::new("made-up-key")),
            },
        })
        .unwrap();
    let round = |turn: usize| {
        talk(&rig, speech_samples(4_800));
        rig.hotkey.emit(HotkeyEventKind::Up, now_ms());
        assert!(wait_count(&rig, turn, is_talk));
        wait_idle(&rig);
        std::thread::sleep(Duration::from_millis(100));
        service.seen.lock().unwrap().clone()
    };
    dictate(&rig, speech_samples(4_800), "How far is the moon");
    assert!(service.seen.lock().unwrap().is_empty(), "for a dictation");

    let seen = round(1);
    assert_eq!(seen.len(), 1);
    let said = seen[0].request.to_lowercase();
    assert!(said.starts_with("head /v1 http/1.1\r\n"), "{said}");
    for private in [
        "moon",
        "secret",
        "authorization",
        "cookie",
        "content-length",
    ] {
        assert!(!said.contains(private), "{private} went out: {said}");
    }

    change_settings(&rig, |settings| settings.helper.answers = None);
    assert_eq!(round(2).len(), 1, "no service may answer");
}

#[test]
fn an_answer_that_breaks_off_is_a_failure_after_its_words_were_told() {
    let wait = Duration::from_millis(80);
    let pieces = vec![(wait, "About "), (wait, "384,000")];
    let service = Service::start(Duration::ZERO, pieces, true);
    let rig = rig_that_asks("talk-breaks", "how far is the moon", &service);
    let mut parts = Vec::new();
    let answer = rig
        .engine
        .answer("", "How far?", &mut |text| parts.push(text.to_owned()));
    assert_eq!(answer, Err(NoAnswer::Failed));
    assert!(parts[0].starts_with("About "), "{parts:?}");
}
