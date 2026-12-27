use crate::meter::LevelMeter;
use crate::resample::StreamingResampler;
use crate::ring::{SpscConsumer, SpscProducer, spsc_ring};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use inflect_core::copy;
use inflect_core::{
    AudioDevice, AudioLevel, AudioSource, InflectError, Microphone, MicrophoneKind, PermissionKind,
    Result, WarmPolicy,
};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const MODE_STOPPED: u8 = 0;
const MODE_PREROLL: u8 = 1;
const MODE_RECORDING: u8 = 2;

const FAULT_NONE: u8 = 0;
const FAULT_DEVICE_DISCONNECTED: u8 = 1;
const FAULT_STREAM_INVALIDATED: u8 = 2;
const FAULT_PERMISSION_DENIED: u8 = 3;
const FAULT_BACKEND_ERROR: u8 = 4;

const DEFAULT_RING_SECONDS: usize = 15;
const PREFERRED_BUFFER_FRAMES: u32 = 256;
const STACK_FOLD_FRAMES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamFault {
    None,
    DeviceDisconnected,
    StreamInvalidated,
    PermissionDenied,
    BackendError,
}

impl StreamFault {
    fn from_code(code: u8) -> Self {
        match code {
            FAULT_DEVICE_DISCONNECTED => Self::DeviceDisconnected,
            FAULT_STREAM_INVALIDATED => Self::StreamInvalidated,
            FAULT_PERMISSION_DENIED => Self::PermissionDenied,
            FAULT_BACKEND_ERROR => Self::BackendError,
            _ => Self::None,
        }
    }

    fn as_code(self) -> u8 {
        match self {
            Self::None => FAULT_NONE,
            Self::DeviceDisconnected => FAULT_DEVICE_DISCONNECTED,
            Self::StreamInvalidated => FAULT_STREAM_INVALIDATED,
            Self::PermissionDenied => FAULT_PERMISSION_DENIED,
            Self::BackendError => FAULT_BACKEND_ERROR,
        }
    }

    fn into_error(self) -> InflectError {
        match self {
            Self::None => InflectError::Audio("unknown audio stream error".to_owned()),
            Self::DeviceDisconnected => InflectError::Audio(copy::MIC_DISCONNECTED.to_owned()),
            Self::StreamInvalidated => InflectError::Audio(copy::MIC_CHANGED.to_owned()),
            Self::PermissionDenied => InflectError::Permission(PermissionKind::Microphone),
            Self::BackendError => InflectError::Audio(format!("{}. Try again.", copy::MIC_FAILED)),
        }
    }
}

struct PrerollRing {
    slots: Box<[AtomicU32]>,
    write_pos: AtomicUsize,
    len: AtomicUsize,
}

impl PrerollRing {
    fn new(capacity: usize) -> Self {
        let slots: Vec<AtomicU32> = (0..capacity).map(|_| AtomicU32::new(0)).collect();
        Self {
            slots: slots.into_boxed_slice(),
            write_pos: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
        }
    }

    fn capacity(&self) -> usize {
        self.slots.len()
    }

    fn write_slice(&self, samples: &[f32]) {
        let cap = self.slots.len();
        if cap == 0 || samples.is_empty() {
            return;
        }
        if samples.len() >= cap {
            let tail = &samples[samples.len() - cap..];
            for (slot, &sample) in self.slots.iter().zip(tail.iter()) {
                slot.store(sample.to_bits(), Ordering::Relaxed);
            }
            self.write_pos.store(0, Ordering::Relaxed);
            self.len.store(cap, Ordering::Relaxed);
            return;
        }

        let mut wp = self.write_pos.load(Ordering::Relaxed);
        for &sample in samples {
            self.slots[wp].store(sample.to_bits(), Ordering::Relaxed);
            wp += 1;
            if wp == cap {
                wp = 0;
            }
        }
        let prev_len = self.len.load(Ordering::Relaxed);
        self.write_pos.store(wp, Ordering::Relaxed);
        self.len.store(
            prev_len.saturating_add(samples.len()).min(cap),
            Ordering::Relaxed,
        );
    }

    fn take_into(&self, out: &mut Vec<f32>) -> usize {
        let cap = self.slots.len();
        let len = self.len.load(Ordering::Relaxed).min(cap);
        if cap == 0 || len == 0 {
            self.write_pos.store(0, Ordering::Relaxed);
            self.len.store(0, Ordering::Relaxed);
            return 0;
        }

        let wp = self.write_pos.load(Ordering::Relaxed) % cap;
        let start = (wp + cap - len) % cap;
        out.reserve(len);

        let first_len = len.min(cap - start);
        for slot in &self.slots[start..start + first_len] {
            out.push(f32::from_bits(slot.load(Ordering::Relaxed)));
        }
        let second_len = len - first_len;
        for slot in &self.slots[..second_len] {
            out.push(f32::from_bits(slot.load(Ordering::Relaxed)));
        }

        self.write_pos.store(0, Ordering::Relaxed);
        self.len.store(0, Ordering::Relaxed);
        len
    }
}

struct CaptureShared {
    mode: AtomicU8,
    cb_seq: AtomicU64,
    fault: AtomicU8,
    xruns: AtomicU64,
    level: LevelMeter,
    preroll: PrerollRing,
}

struct CallbackIngress {
    shared: Arc<CaptureShared>,
    tx: SpscProducer,
    channels: usize,
}

impl CallbackIngress {
    fn push_interleaved<T: cpal::Sample>(&mut self, input: &[T])
    where
        f32: cpal::FromSample<T>,
    {
        let seq = self.shared.cb_seq.fetch_add(1, Ordering::SeqCst);
        let mode = self.shared.mode.load(Ordering::SeqCst);

        if mode != MODE_STOPPED && self.channels > 0 && !input.is_empty() {
            let mut mono_buf = [0.0f32; STACK_FOLD_FRAMES];
            let ch = self.channels;
            let inv_ch = 1.0f32 / ch as f32;
            let usable = input.len() - (input.len() % ch);

            let mut sum_sq = 0.0f64;
            let mut peak = 0.0f32;
            let mut total_frames = 0usize;
            let mut pos = 0usize;

            while pos < usable {
                let mut count = 0usize;
                while pos < usable && count < STACK_FOLD_FRAMES {
                    let raw = if ch == 1 {
                        input[pos].to_sample::<f32>()
                    } else if ch == 2 {
                        0.5 * (input[pos].to_sample::<f32>() + input[pos + 1].to_sample::<f32>())
                    } else {
                        let mut acc = 0.0f32;
                        for offset in 0..ch {
                            acc += input[pos + offset].to_sample::<f32>();
                        }
                        acc * inv_ch
                    };
                    pos += ch;

                    let sample = if raw.is_finite() { raw } else { 0.0 };
                    mono_buf[count] = sample;
                    let abs = sample.abs();
                    if abs > peak {
                        peak = abs;
                    }
                    let val = f64::from(sample);
                    sum_sq += val * val;
                    count += 1;
                }

                total_frames += count;
                let slice = &mono_buf[..count];
                if mode == MODE_RECORDING {
                    self.tx.push_slice(slice);
                } else if mode == MODE_PREROLL {
                    self.shared.preroll.write_slice(slice);
                }
            }

            if total_frames > 0 {
                let rms = (sum_sq / total_frames as f64).sqrt() as f32;
                self.shared.level.update(AudioLevel { rms, peak });
            }
        }

        self.shared
            .cb_seq
            .store(seq.wrapping_add(2), Ordering::Release);
    }
}

#[derive(Clone)]
struct CaptureErrorSink {
    shared: Arc<CaptureShared>,
}

impl CaptureErrorSink {
    fn on_cpal_error(&self, err: cpal::Error) {
        self.on_cpal_error_for_platform(err, cfg!(windows));
    }

    fn on_cpal_error_for_platform(&self, err: cpal::Error, is_windows: bool) {
        match err.kind() {
            cpal::ErrorKind::Xrun => {
                self.shared.xruns.fetch_add(1, Ordering::Relaxed);
            }
            cpal::ErrorKind::DeviceChanged => {}
            cpal::ErrorKind::DeviceNotAvailable => {
                self.record_fault(StreamFault::DeviceDisconnected)
            }
            cpal::ErrorKind::StreamInvalidated => self.record_fault(StreamFault::StreamInvalidated),
            cpal::ErrorKind::PermissionDenied => self.record_fault(StreamFault::PermissionDenied),
            _ if is_windows_access_denied_error(&err, is_windows) => {
                self.record_fault(StreamFault::PermissionDenied)
            }
            _ => self.record_fault(StreamFault::BackendError),
        }
    }

    fn record_fault(&self, fault: StreamFault) {
        let _ = self.shared.fault.compare_exchange(
            FAULT_NONE,
            fault.as_code(),
            Ordering::Release,
            Ordering::Relaxed,
        );
    }
}

trait StreamHandle: Send {}

impl StreamHandle for cpal::Stream {}

struct ActiveStream {
    shared: Arc<CaptureShared>,
    rx: SpscConsumer,
    resampler: StreamingResampler,
    raw_scratch: Vec<f32>,
    pending_16k: Vec<f32>,
    device_key: Option<String>,
    device_sample_rate: u32,
    kind: MicrophoneKind,
    _stream: Box<dyn StreamHandle>,
}

impl ActiveStream {
    fn build(
        sample_rate: u32,
        channels: u16,
        preroll_ms: u32,
        capture_capacity: usize,
        initial_mode: u8,
        device_key: Option<String>,
    ) -> Result<(Self, CallbackIngress, CaptureErrorSink)> {
        let resampler = StreamingResampler::new(sample_rate, 1)?;
        let preroll_samples = preroll_capacity_samples(preroll_ms, sample_rate);
        let shared = Arc::new(CaptureShared {
            mode: AtomicU8::new(initial_mode),
            cb_seq: AtomicU64::new(0),
            fault: AtomicU8::new(FAULT_NONE),
            xruns: AtomicU64::new(0),
            level: LevelMeter::new(),
            preroll: PrerollRing::new(preroll_samples),
        });
        let (tx, rx) = spsc_ring(capture_capacity);
        let ingress = CallbackIngress {
            shared: Arc::clone(&shared),
            tx,
            channels: usize::from(channels),
        };
        let error_sink = CaptureErrorSink {
            shared: Arc::clone(&shared),
        };
        let stream = Self {
            shared,
            rx,
            resampler,
            raw_scratch: Vec::with_capacity(4_096),
            pending_16k: Vec::new(),
            device_key,
            device_sample_rate: sample_rate,
            kind: MicrophoneKind::Other,
            _stream: Box::new(NoopStreamHandle),
        };
        Ok((stream, ingress, error_sink))
    }

    fn attach_handle(&mut self, handle: Box<dyn StreamHandle>) {
        self._stream = handle;
    }

    fn fault(&self) -> StreamFault {
        StreamFault::from_code(self.shared.fault.load(Ordering::Acquire))
    }

    fn microphone(&self) -> Microphone {
        Microphone {
            kind: self.kind,
            sample_rate: self.device_sample_rate,
        }
    }

    fn matches_device(&self, device: Option<&str>) -> bool {
        self.device_key.as_deref() == device
    }

    fn wait_callback_quiescent(&self) {
        let mut spins = 0u32;
        let deadline = Instant::now() + Duration::from_millis(50);
        while self.shared.cb_seq.load(Ordering::SeqCst) & 1 != 0 {
            if spins < 1_000 {
                std::hint::spin_loop();
                spins += 1;
            } else if Instant::now() >= deadline {
                break;
            } else {
                std::thread::yield_now();
            }
        }
    }

    fn transition_preroll_to_recording(&mut self) {
        self.shared.mode.store(MODE_RECORDING, Ordering::SeqCst);
        self.wait_callback_quiescent();

        self.raw_scratch.clear();
        let _ = self.rx.drain_into(&mut self.raw_scratch);
        self.raw_scratch.clear();
        self.pending_16k.clear();
        self.resampler.reset();

        self.shared.preroll.take_into(&mut self.raw_scratch);
        if !self.raw_scratch.is_empty() {
            self.resampler
                .process_mono(&self.raw_scratch, &mut self.pending_16k);
            self.raw_scratch.clear();
        }
    }

    fn drain_available(&mut self, out: &mut Vec<f32>) -> usize {
        let before = out.len();
        if !self.pending_16k.is_empty() {
            out.extend_from_slice(&self.pending_16k);
            self.pending_16k.clear();
        }
        self.raw_scratch.clear();
        let drained = self.rx.drain_into(&mut self.raw_scratch);
        if drained > 0 {
            self.resampler.process_mono(&self.raw_scratch, out);
            self.raw_scratch.clear();
        }
        out.len() - before
    }

    fn finish_recording_into(&mut self, out: &mut Vec<f32>) {
        self.drain_available(out);
        self.resampler.flush(out);
    }

    fn stop_hardware(&mut self) {
        self.shared.mode.store(MODE_STOPPED, Ordering::SeqCst);
        self._stream = Box::new(NoopStreamHandle);
        self.wait_callback_quiescent();
        self.shared.level.reset();
    }
}

struct NoopStreamHandle;
impl StreamHandle for NoopStreamHandle {}

trait CaptureBackend: Send {
    fn list_devices(&self) -> Result<Vec<AudioDevice>>;
    fn open_stream(
        &self,
        device: Option<&str>,
        preroll_ms: u32,
        initial_mode: u8,
    ) -> Result<ActiveStream>;
}

struct CpalBackend;

impl CaptureBackend for CpalBackend {
    fn list_devices(&self) -> Result<Vec<AudioDevice>> {
        let host = cpal::default_host();
        let default_id = host.default_input_device().and_then(|d| d.id().ok());
        let devices = host.input_devices().map_err(map_cpal_error)?;

        let mut list = Vec::new();
        for device in devices {
            let Ok(id) = device.id() else {
                continue;
            };
            let name = device
                .description()
                .map(|desc| desc.name().to_owned())
                .unwrap_or_else(|_| id.to_string());
            let is_default = default_id.as_ref() == Some(&id);
            list.push(AudioDevice {
                id: id.to_string(),
                name,
                is_default,
            });
        }
        Ok(list)
    }

    fn open_stream(
        &self,
        device_selector: Option<&str>,
        preroll_ms: u32,
        initial_mode: u8,
    ) -> Result<ActiveStream> {
        let host = cpal::default_host();
        let device = resolve_input_device(&host, device_selector)?;
        let supported = match device.default_input_config() {
            Ok(cfg) => cfg,
            Err(err) => {
                let mapped = map_cpal_error(err);
                if matches!(mapped, InflectError::Permission(_)) {
                    return Err(mapped);
                }
                if device_selector.is_none() && device.id().is_err() {
                    return Err(InflectError::Audio(copy::MIC_NONE.to_owned()));
                }
                return Err(mapped);
            }
        };
        let sample_format = supported.sample_format();
        let sample_rate = supported.sample_rate();
        let capture_capacity = (sample_rate as usize)
            .saturating_mul(DEFAULT_RING_SECONDS)
            .max(16_384);
        let preferred = preferred_stream_config(&supported);
        let fallback = supported.config();

        let (mut active, stream) = match open_cpal_stream_with_config(
            &device,
            preferred,
            sample_format,
            preroll_ms,
            capture_capacity,
            initial_mode,
            device_selector,
        ) {
            Ok(pair) => pair,
            Err(err)
                if err.kind() == cpal::ErrorKind::UnsupportedConfig
                    && preferred.buffer_size != fallback.buffer_size =>
            {
                open_cpal_stream_with_config(
                    &device,
                    fallback,
                    sample_format,
                    preroll_ms,
                    capture_capacity,
                    initial_mode,
                    device_selector,
                )
                .map_err(map_cpal_error)?
            }
            Err(err) => return Err(map_cpal_error(err)),
        };

        stream.play().map_err(map_cpal_error)?;
        active.attach_handle(Box::new(stream));
        // After the start, so that no sound waits for it.
        if let Ok(id) = device.id() {
            active.kind = crate::transport::kind_of(id.id());
        }
        Ok(active)
    }
}

fn open_cpal_stream_with_config(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    preroll_ms: u32,
    capture_capacity: usize,
    initial_mode: u8,
    device_selector: Option<&str>,
) -> std::result::Result<(ActiveStream, cpal::Stream), cpal::Error> {
    let (active, ingress, error_sink) = ActiveStream::build(
        config.sample_rate,
        config.channels,
        preroll_ms,
        capture_capacity,
        initial_mode,
        device_selector.map(str::to_owned),
    )
    .map_err(|err| cpal::Error::with_message(cpal::ErrorKind::InvalidInput, err.to_string()))?;

    let stream = build_stream_for_format(device, config, sample_format, ingress, error_sink)?;
    Ok((active, stream))
}

fn resolve_input_device(host: &cpal::Host, selector: Option<&str>) -> Result<cpal::Device> {
    let Some(query) = selector else {
        return host
            .default_input_device()
            .ok_or_else(|| InflectError::Audio(copy::MIC_NONE.to_owned()));
    };

    let devices: Vec<cpal::Device> = host.input_devices().map_err(map_cpal_error)?.collect();

    if let Some(dev) = devices
        .iter()
        .find(|d| d.id().ok().is_some_and(|id| id.to_string() == query))
    {
        return Ok(dev.clone());
    }
    if let Some(dev) = devices.iter().find(|d| {
        d.description()
            .ok()
            .is_some_and(|desc| desc.name() == query)
    }) {
        return Ok(dev.clone());
    }
    if let Some(dev) = devices.iter().find(|d| {
        d.description()
            .ok()
            .is_some_and(|desc| desc.name().eq_ignore_ascii_case(query))
    }) {
        return Ok(dev.clone());
    }

    // Another microphone is never used in its place without a word.
    Err(InflectError::Audio(copy::MIC_CHOSEN_GONE.to_owned()))
}

fn preferred_stream_config(supported: &cpal::SupportedStreamConfig) -> cpal::StreamConfig {
    let mut config = supported.config();
    if let cpal::SupportedBufferSize::Range { min, max } = *supported.buffer_size() {
        config.buffer_size = cpal::BufferSize::Fixed(PREFERRED_BUFFER_FRAMES.clamp(min, max));
    }
    config
}

fn build_stream_for_format(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    format: cpal::SampleFormat,
    mut ingress: CallbackIngress,
    error_sink: CaptureErrorSink,
) -> std::result::Result<cpal::Stream, cpal::Error> {
    macro_rules! build_typed {
        ($sample_ty:ty) => {
            device.build_input_stream(
                config,
                move |data: &[$sample_ty], _| ingress.push_interleaved(data),
                move |err| error_sink.on_cpal_error(err),
                None,
            )
        };
    }

    match format {
        cpal::SampleFormat::F32 => build_typed!(f32),
        cpal::SampleFormat::F64 => build_typed!(f64),
        cpal::SampleFormat::I16 => build_typed!(i16),
        cpal::SampleFormat::U16 => build_typed!(u16),
        cpal::SampleFormat::I32 => build_typed!(i32),
        cpal::SampleFormat::U32 => build_typed!(u32),
        cpal::SampleFormat::I24 => build_typed!(cpal::I24),
        cpal::SampleFormat::U24 => build_typed!(cpal::U24),
        cpal::SampleFormat::I8 => build_typed!(i8),
        cpal::SampleFormat::U8 => build_typed!(u8),
        other => Err(cpal::Error::with_message(
            cpal::ErrorKind::UnsupportedConfig,
            format!("unsupported input sample format: {other:?}"),
        )),
    }
}

const WINDOWS_ERROR_ACCESS_DENIED_TAG: &str = "(os error 5)";
const WINDOWS_E_ACCESSDENIED_DEC_TAG: &str = "(os error -2147024891)";
const WINDOWS_E_ACCESSDENIED_HEX: &str = "0x80070005";

fn is_windows_access_denied_error(err: &cpal::Error, is_windows: bool) -> bool {
    if !is_windows || err.kind() != cpal::ErrorKind::BackendError {
        return false;
    }
    let Some(message) = err.message() else {
        return false;
    };
    message.contains(WINDOWS_E_ACCESSDENIED_DEC_TAG)
        || message.contains(WINDOWS_ERROR_ACCESS_DENIED_TAG)
        || contains_ascii_hex_token(message, WINDOWS_E_ACCESSDENIED_HEX)
}

fn contains_ascii_hex_token(haystack: &str, token: &str) -> bool {
    let h = haystack.as_bytes();
    let t = token.as_bytes();
    if t.is_empty() || t.len() > h.len() {
        return false;
    }
    for start in 0..=h.len() - t.len() {
        if !h[start..start + t.len()].eq_ignore_ascii_case(t) {
            continue;
        }
        let before_ok = start == 0 || !h[start - 1].is_ascii_alphanumeric();
        let end = start + t.len();
        let after_ok = end == h.len() || !h[end].is_ascii_hexdigit();
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

fn map_cpal_error(err: cpal::Error) -> InflectError {
    map_cpal_error_for_platform(err, cfg!(windows))
}

fn map_cpal_error_for_platform(err: cpal::Error, is_windows: bool) -> InflectError {
    if err.kind() == cpal::ErrorKind::PermissionDenied
        || is_windows_access_denied_error(&err, is_windows)
    {
        return InflectError::Permission(PermissionKind::Microphone);
    }
    InflectError::Audio(match err.kind() {
        cpal::ErrorKind::DeviceNotAvailable => copy::MIC_DISCONNECTED.to_owned(),
        cpal::ErrorKind::DeviceBusy => copy::MIC_BUSY.to_owned(),
        _ => format!("{}. {err}", copy::MIC_FAILED),
    })
}

fn preroll_capacity_samples(preroll_ms: u32, sample_rate: u32) -> usize {
    if preroll_ms == 0 {
        return 0;
    }
    ((u64::from(preroll_ms) * u64::from(sample_rate)) / 1_000).max(1) as usize
}

enum MicState {
    Idle,
    PreRoll(ActiveStream),
    Recording(ActiveStream),
}

pub struct MicAudioSource {
    warm_policy: WarmPolicy,
    state: MicState,
    /// What the last recording was made with.
    used: Option<Microphone>,
    backend: Box<dyn CaptureBackend>,
}

impl fmt::Debug for MicAudioSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let phase = match &self.state {
            MicState::Idle => "Idle",
            MicState::PreRoll(_) => "PreRoll",
            MicState::Recording(_) => "Recording",
        };
        f.debug_struct("MicAudioSource")
            .field("warm_policy", &self.warm_policy)
            .field("phase", &phase)
            .finish()
    }
}

impl Default for MicAudioSource {
    fn default() -> Self {
        Self::new()
    }
}

impl MicAudioSource {
    pub fn new() -> Self {
        Self::with_warm_policy(WarmPolicy {
            unload_after_idle_secs: None,
            preroll_ms: 0,
        })
    }

    pub fn with_warm_policy(warm_policy: WarmPolicy) -> Self {
        Self {
            warm_policy,
            state: MicState::Idle,
            used: None,
            backend: Box::new(CpalBackend),
        }
    }

    pub fn with_preroll_ms(preroll_ms: u32) -> Self {
        Self::with_warm_policy(WarmPolicy {
            unload_after_idle_secs: None,
            preroll_ms,
        })
    }

    pub fn warm_policy(&self) -> WarmPolicy {
        self.warm_policy
    }

    pub fn set_warm_policy(&mut self, warm_policy: WarmPolicy) -> Result<()> {
        let prev_preroll = self.warm_policy.preroll_ms;
        self.warm_policy = warm_policy;

        if let MicState::PreRoll(active) = &self.state {
            if warm_policy.preroll_ms == 0 {
                self.disarm();
            } else if warm_policy.preroll_ms != prev_preroll {
                let device = active.device_key.clone();
                self.disarm();
                self.arm(device.as_deref())?;
            }
        }
        Ok(())
    }

    pub fn arm(&mut self, device: Option<&str>) -> Result<()> {
        if self.warm_policy.preroll_ms == 0 {
            if matches!(self.state, MicState::PreRoll(_)) {
                self.disarm();
            }
            return Ok(());
        }

        match &self.state {
            MicState::Recording(_) => return Ok(()),
            MicState::PreRoll(active)
                if active.matches_device(device) && active.fault() == StreamFault::None =>
            {
                return Ok(());
            }
            MicState::PreRoll(_) => {
                self.disarm();
            }
            MicState::Idle => {}
        }

        let active = self
            .backend
            .open_stream(device, self.warm_policy.preroll_ms, MODE_PREROLL)?;
        self.state = MicState::PreRoll(active);
        Ok(())
    }

    pub fn disarm(&mut self) {
        if let MicState::PreRoll(active) = &mut self.state {
            active.stop_hardware();
            self.state = MicState::Idle;
        }
    }

    pub fn is_armed(&self) -> bool {
        matches!(self.state, MicState::PreRoll(_))
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.state, MicState::Recording(_))
    }

    pub fn dropped_samples(&self) -> u64 {
        match &self.state {
            MicState::Idle => 0,
            MicState::PreRoll(active) | MicState::Recording(active) => active.rx.dropped(),
        }
    }

    pub fn xrun_count(&self) -> u64 {
        match &self.state {
            MicState::Idle => 0,
            MicState::PreRoll(active) | MicState::Recording(active) => {
                active.shared.xruns.load(Ordering::Relaxed)
            }
        }
    }
}

impl Drop for MicAudioSource {
    fn drop(&mut self) {
        match std::mem::replace(&mut self.state, MicState::Idle) {
            MicState::Idle => {}
            MicState::PreRoll(mut active) | MicState::Recording(mut active) => {
                active.stop_hardware();
            }
        }
    }
}

impl AudioSource for MicAudioSource {
    fn start(&mut self, device: Option<&str>) -> Result<()> {
        self.used = None;
        let active = match std::mem::replace(&mut self.state, MicState::Idle) {
            MicState::PreRoll(mut active)
                if active.matches_device(device) && active.fault() == StreamFault::None =>
            {
                active.transition_preroll_to_recording();
                active
            }
            MicState::PreRoll(mut stale) | MicState::Recording(mut stale) => {
                stale.stop_hardware();
                self.backend
                    .open_stream(device, self.warm_policy.preroll_ms, MODE_RECORDING)?
            }
            MicState::Idle => {
                self.backend
                    .open_stream(device, self.warm_policy.preroll_ms, MODE_RECORDING)?
            }
        };
        self.used = Some(active.microphone());
        self.state = MicState::Recording(active);
        Ok(())
    }

    fn microphone(&self) -> Option<Microphone> {
        self.used
    }

    fn drain(&mut self, out: &mut Vec<f32>) -> Result<usize> {
        let MicState::Recording(active) = &mut self.state else {
            return Ok(0);
        };

        let written = active.drain_available(out);
        if written > 0 {
            return Ok(written);
        }

        let fault = active.fault();
        if fault != StreamFault::None {
            let tail = active.resampler.flush(out);
            if tail > 0 {
                return Ok(tail);
            }
            if let MicState::Recording(mut dead) =
                std::mem::replace(&mut self.state, MicState::Idle)
            {
                dead.stop_hardware();
            }
            return Err(fault.into_error());
        }

        Ok(0)
    }

    fn stop(&mut self) -> Result<Vec<f32>> {
        match std::mem::replace(&mut self.state, MicState::Idle) {
            MicState::Idle => Ok(Vec::new()),
            MicState::PreRoll(active) => {
                self.state = MicState::PreRoll(active);
                Ok(Vec::new())
            }
            MicState::Recording(mut active) => {
                let fault = active.fault();
                let desired_preroll = preroll_capacity_samples(
                    self.warm_policy.preroll_ms,
                    active.device_sample_rate,
                );
                let keep_warm = self.warm_policy.preroll_ms > 0
                    && fault == StreamFault::None
                    && active.shared.preroll.capacity() == desired_preroll;

                let mut remainder = Vec::new();
                if keep_warm {
                    active.shared.mode.store(MODE_PREROLL, Ordering::SeqCst);
                    active.wait_callback_quiescent();
                    active.finish_recording_into(&mut remainder);
                    self.state = MicState::PreRoll(active);
                    return Ok(remainder);
                }

                let device_key = active.device_key.clone();
                active.stop_hardware();
                active.finish_recording_into(&mut remainder);

                if self.warm_policy.preroll_ms > 0 && fault == StreamFault::None {
                    let _ = self.arm(device_key.as_deref());
                }

                if remainder.is_empty() && fault != StreamFault::None {
                    return Err(fault.into_error());
                }
                Ok(remainder)
            }
        }
    }

    fn level(&self) -> AudioLevel {
        match &self.state {
            MicState::Idle => AudioLevel::default(),
            MicState::PreRoll(active) | MicState::Recording(active) => {
                active.shared.level.current()
            }
        }
    }

    fn list_devices(&self) -> Result<Vec<AudioDevice>> {
        self.backend.list_devices()
    }

    fn set_warm_policy(&mut self, policy: WarmPolicy) -> Result<()> {
        MicAudioSource::set_warm_policy(self, policy)
    }

    fn disarm(&mut self) {
        MicAudioSource::disarm(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::SAMPLE_RATE;
    use std::f32::consts::PI;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;
    use std::thread;

    struct FlagStreamHandle(Arc<AtomicBool>);

    impl StreamHandle for FlagStreamHandle {}

    impl Drop for FlagStreamHandle {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }

    struct OpenedSim {
        ingress: CallbackIngress,
        errors: CaptureErrorSink,
        alive: Arc<AtomicBool>,
    }

    #[derive(Clone)]
    struct SimBackend {
        sample_rate: u32,
        channels: u16,
        capture_capacity: usize,
        opened: Arc<Mutex<Vec<OpenedSim>>>,
    }

    impl SimBackend {
        fn new(sample_rate: u32, channels: u16, capture_capacity: usize) -> Self {
            Self {
                sample_rate,
                channels,
                capture_capacity,
                opened: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn take_latest(&self) -> OpenedSim {
            self.opened
                .lock()
                .expect("lock")
                .pop()
                .expect("stream should have been opened")
        }

        fn open_count(&self) -> usize {
            self.opened.lock().expect("lock").len()
        }
    }

    impl CaptureBackend for SimBackend {
        fn list_devices(&self) -> Result<Vec<AudioDevice>> {
            Ok(vec![AudioDevice {
                id: "sim:default".to_owned(),
                name: "Simulated Mic".to_owned(),
                is_default: true,
            }])
        }

        fn open_stream(
            &self,
            device: Option<&str>,
            preroll_ms: u32,
            initial_mode: u8,
        ) -> Result<ActiveStream> {
            let (mut active, ingress, errors) = ActiveStream::build(
                self.sample_rate,
                self.channels,
                preroll_ms,
                self.capture_capacity,
                initial_mode,
                device.map(str::to_owned),
            )?;
            let alive = Arc::new(AtomicBool::new(true));
            active.attach_handle(Box::new(FlagStreamHandle(Arc::clone(&alive))));
            self.opened.lock().expect("lock").push(OpenedSim {
                ingress,
                errors,
                alive,
            });
            Ok(active)
        }
    }

    fn simulated_mic(backend: SimBackend, preroll_ms: u32) -> MicAudioSource {
        MicAudioSource {
            warm_policy: WarmPolicy {
                unload_after_idle_secs: None,
                preroll_ms,
            },
            state: MicState::Idle,
            used: None,
            backend: Box::new(backend),
        }
    }

    #[test]
    fn real_cpal_list_devices_succeeds_and_unknown_device_returns_audio_error() {
        let mut mic = MicAudioSource::new();
        mic.list_devices().expect("list_devices");

        let err = mic
            .start(Some("inflect-nonexistent-mic-device-99999"))
            .expect_err("unknown device must fail");
        assert!(matches!(err, InflectError::Audio(_)), "got {err:?}");
    }

    #[test]
    fn idle_stop_and_drain_are_noops() {
        let mut mic = MicAudioSource::new();
        let mut out = Vec::new();
        assert_eq!(mic.drain(&mut out).expect("idle drain"), 0);
        assert!(mic.stop().expect("idle stop").is_empty());
        assert_eq!(mic.level(), AudioLevel::default());
        assert!(!mic.is_armed());
        assert!(!mic.is_recording());
    }

    #[test]
    fn default_policy_closes_the_microphone_when_recording_stops() {
        let backend = SimBackend::new(SAMPLE_RATE, 1, 64_000);
        let mut mic = MicAudioSource {
            warm_policy: WarmPolicy::default(),
            state: MicState::Idle,
            used: None,
            backend: Box::new(backend.clone()),
        };

        mic.start(None).expect("start");
        let sim = backend.take_latest();
        assert!(
            sim.alive.load(Ordering::SeqCst),
            "stream is open while recording"
        );

        mic.stop().expect("stop");
        assert!(
            !sim.alive.load(Ordering::SeqCst),
            "the microphone must close when the dictation ends"
        );
        assert!(!mic.is_armed());
        assert!(!mic.is_recording());
    }

    #[test]
    fn preroll_returns_audio_from_before_start_without_gap_or_duplicate() {
        let backend = SimBackend::new(SAMPLE_RATE, 1, 64_000);
        let mut mic = simulated_mic(backend.clone(), 100);
        mic.arm(None).expect("arm");
        assert!(mic.is_armed());

        let mut sim = backend.take_latest();
        let preroll_len = (100 * SAMPLE_RATE as usize) / 1_000;

        let before: Vec<f32> = (0..4_800).map(|i| i as f32).collect();
        for chunk in before.chunks(320) {
            sim.ingress.push_interleaved(chunk);
        }

        mic.start(None).expect("hot start from preroll");
        assert!(mic.is_recording());
        assert_eq!(
            backend.open_count(),
            0,
            "hot start must reuse armed stream without reopening"
        );

        let mut immediate = Vec::new();
        let n_pre = mic.drain(&mut immediate).expect("immediate drain");
        assert_eq!(n_pre, preroll_len);
        assert_eq!(immediate[0], (4_800 - preroll_len) as f32);
        assert_eq!(immediate[n_pre - 1], 4_799.0);

        let after: Vec<f32> = (4_800..5_440).map(|i| i as f32).collect();
        sim.ingress.push_interleaved(&after);

        let remainder = mic.stop().expect("stop");
        assert_eq!(remainder.len(), after.len());
        assert_eq!(remainder[0], 4_800.0);
        assert_eq!(remainder[remainder.len() - 1], 5_439.0);
        assert!(sim.alive.load(Ordering::Acquire), "warm stream stays open");
        assert!(mic.is_armed(), "warm mic returns to armed preroll state");
    }

    #[test]
    fn stop_returns_remainder_exactly_once_and_does_not_leak_between_sessions() {
        for preroll_ms in [0u32, 100u32] {
            let backend = SimBackend::new(SAMPLE_RATE, 1, 64_000);
            let mut mic = simulated_mic(backend.clone(), preroll_ms);
            if preroll_ms > 0 {
                mic.arm(None).expect("arm");
            }
            mic.start(None).expect("start 1");
            let mut sim = backend.take_latest();

            let s1: Vec<f32> = (1..=640).map(|i| i as f32).collect();
            sim.ingress.push_interleaved(&s1);

            let mut part = Vec::new();
            assert_eq!(mic.drain(&mut part).expect("drain 1"), 640);

            let tail: Vec<f32> = (641..=960).map(|i| i as f32).collect();
            sim.ingress.push_interleaved(&tail);

            let rem = mic.stop().expect("stop 1");
            assert_eq!(rem, tail);
            assert!(
                mic.stop().expect("stop 2").is_empty(),
                "second stop must return empty (preroll_ms={preroll_ms})"
            );

            if preroll_ms == 0 {
                assert!(
                    !sim.alive.load(Ordering::Acquire),
                    "preroll_ms=0 must close stream on stop"
                );
            } else {
                assert!(sim.alive.load(Ordering::Acquire));
                mic.start(None).expect("start 2");
                let session2 = mic.stop().expect("stop session 2");
                assert!(
                    session2.is_empty(),
                    "session 2 leaked {} stale samples",
                    session2.len()
                );
                mic.disarm();
                assert!(
                    !sim.alive.load(Ordering::Acquire),
                    "disarm must close warm stream"
                );
            }
        }
    }

    // Failure mode: a call to close the idle microphone ends a recording and loses its sound.
    #[test]
    fn disarm_leaves_a_recording_alone() {
        let backend = SimBackend::new(SAMPLE_RATE, 1, 64_000);
        let mut mic = simulated_mic(backend.clone(), 100);
        mic.start(None).expect("start");
        let mut sim = backend.take_latest();
        sim.ingress.push_interleaved(&[0.25f32; 800]);
        mic.disarm();
        assert!(mic.is_recording());
        assert!(sim.alive.load(Ordering::Acquire));
        assert_eq!(mic.stop().expect("stop").len(), 800);
    }

    #[test]
    fn mid_recording_device_disconnect_drains_buffered_audio_then_errors_cleanly() {
        let backend = SimBackend::new(SAMPLE_RATE, 1, 64_000);
        let mut mic = simulated_mic(backend.clone(), 0);
        mic.start(None).expect("start");
        let mut sim = backend.take_latest();

        let captured = vec![0.25f32; 800];
        sim.ingress.push_interleaved(&captured);
        sim.errors.record_fault(StreamFault::DeviceDisconnected);

        let mut out = Vec::new();
        let n = mic.drain(&mut out).expect("drain pre-disconnect audio");
        assert_eq!(n, 800);

        let err = mic
            .drain(&mut out)
            .expect_err("must report device disconnect");
        assert!(matches!(err, InflectError::Audio(_)), "got {err:?}");
        assert!(!sim.alive.load(Ordering::Acquire), "dead stream must drop");
        assert!(!mic.is_recording());

        assert!(mic.stop().expect("stop after disconnect").is_empty());
    }

    #[test]
    fn ring_overflow_drops_newest_and_reports_dropped_count() {
        let backend = SimBackend::new(SAMPLE_RATE, 1, 64);
        let mut mic = simulated_mic(backend.clone(), 0);
        mic.start(None).expect("start");
        let mut sim = backend.take_latest();

        let burst: Vec<f32> = (0..100).map(|i| i as f32).collect();
        sim.ingress.push_interleaved(&burst);

        assert_eq!(mic.dropped_samples(), 36);
        let captured = mic.stop().expect("stop");
        assert_eq!(captured.len(), 64);
        assert_eq!(captured[0], 0.0);
        assert_eq!(captured[63], 63.0);
    }

    #[test]
    fn i16_stereo_callback_folds_and_resamples_to_16k_mono() {
        let backend = SimBackend::new(48_000, 2, 128_000);
        let mut mic = simulated_mic(backend.clone(), 0);
        mic.start(None).expect("start");
        let mut sim = backend.take_latest();

        let frames = 48_000 / 4;
        let mut stereo_i16 = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = 0.6 * (2.0 * PI * 440.0 * i as f32 / 48_000.0).sin();
            let q = (s * f32::from(i16::MAX)).round() as i16;
            stereo_i16.push(q);
            stereo_i16.push(0);
        }

        for chunk in stereo_i16.chunks(512 * 2) {
            sim.ingress.push_interleaved(chunk);
        }

        let level = mic.level();
        assert!(level.rms > 0.15 && level.rms < 0.30, "rms={}", level.rms);
        assert!(
            level.peak > 0.25 && level.peak < 0.35,
            "peak={}",
            level.peak
        );

        let samples = mic.stop().expect("stop");
        assert!(
            (samples.len() as isize - 4_000).abs() <= 4,
            "expected ~4000 16k samples, got {}",
            samples.len()
        );
    }

    #[test]
    fn concurrent_rt_producer_and_warm_start_stop_cycles_never_deadlock_or_drop_handoff() {
        let backend = SimBackend::new(48_000, 2, 240_000);
        let mut mic = simulated_mic(backend.clone(), 100);
        mic.arm(None).expect("arm");
        let mut sim = backend.take_latest();

        let stop_producer = Arc::new(AtomicBool::new(false));
        let producer_flag = Arc::clone(&stop_producer);
        let pushes = Arc::new(AtomicU64::new(0));
        let producer_pushes = Arc::clone(&pushes);
        let producer = thread::spawn(move || {
            let mut stereo = vec![0.0f32; 512 * 2];
            let mut frame_idx = 0u64;
            while !producer_flag.load(Ordering::Acquire) {
                for frame in stereo.as_chunks_mut::<2>().0 {
                    let s = 0.5 * (2.0 * PI * 440.0 * frame_idx as f32 / 48_000.0).sin();
                    frame[0] = s;
                    frame[1] = s;
                    frame_idx += 1;
                }
                sim.ingress.push_interleaved(&stereo);
                producer_pushes.fetch_add(1, Ordering::Release);
                thread::sleep(Duration::from_millis(2));
            }
        });

        // A busy machine can pause the producer for longer than any fixed sleep. The first push
        // may have started before the call, so the second is the one known to come after it.
        let wait_for_audio = || {
            let seen = pushes.load(Ordering::Acquire);
            let deadline = Instant::now() + Duration::from_secs(10);
            while pushes.load(Ordering::Acquire) < seen + 2 {
                assert!(Instant::now() < deadline, "producer stopped pushing audio");
                thread::sleep(Duration::from_millis(1));
            }
        };
        wait_for_audio();

        for cycle in 0..15 {
            mic.start(None).expect("start cycle");
            let mut out = Vec::new();
            let pre = mic.drain(&mut out).expect("drain cycle");
            assert!(pre > 0, "cycle {cycle}: expected preroll samples on start");
            wait_for_audio();
            let rem = mic.stop().expect("stop cycle");
            assert!(
                out.len() + rem.len() > pre,
                "cycle {cycle}: expected post-start audio"
            );
            wait_for_audio();
        }

        stop_producer.store(true, Ordering::Release);
        producer.join().expect("producer join");
        mic.set_warm_policy(WarmPolicy {
            unload_after_idle_secs: None,
            preroll_ms: 0,
        })
        .expect("disable preroll");
        assert!(!mic.is_armed());
        assert!(!sim.alive.load(Ordering::Acquire));
    }

    // Failure modes covered:
    // 1. WASAPI E_ACCESSDENIED formatted by windows-result (`(os error -2147024891)`) in English or
    //    non-English Windows locales surfaces as generic Audio instead of Permission(Microphone).
    // 2. Win32 ERROR_ACCESS_DENIED (`(os error 5)`) or hex HRESULT (`0x80070005`) fails to map.
    // 3. Similar error codes (`(os error 50)`, `0x800700050`, non-BackendError kinds) falsely map
    //    to Permission(Microphone).
    // 4. macOS/Unix path changes behavior on BackendError messages.
    // 5. Mid-stream WASAPI E_ACCESSDENIED callback reports BackendError instead of Permission.
    #[test]
    fn windows_wasapi_access_denied_maps_to_microphone_permission_without_false_positives() {
        for msg in [
            "Access is denied. (os error -2147024891)",
            "Failed to initialize audio client: Zugriff verweigert (os error -2147024891)",
            "Failed to build audio client: Access is denied. (os error 5)",
            "Failed to get audio client: Access is denied. (0x80070005)",
            "Failed to get audio client: 0X80070005",
        ] {
            let err = cpal::Error::with_message(cpal::ErrorKind::BackendError, msg);
            assert_eq!(
                map_cpal_error_for_platform(err.clone(), true),
                InflectError::Permission(PermissionKind::Microphone),
                "expected Permission(Microphone) on Windows for {msg:?}"
            );
            assert!(
                matches!(
                    map_cpal_error_for_platform(err, false),
                    InflectError::Audio(_)
                ),
                "non-Windows must keep BackendError as Audio for {msg:?}"
            );
        }

        // PermissionDenied maps to Permission(Microphone) on every OS.
        assert_eq!(
            map_cpal_error_for_platform(cpal::Error::new(cpal::ErrorKind::PermissionDenied), false),
            InflectError::Permission(PermissionKind::Microphone)
        );
        assert_eq!(
            map_cpal_error_for_platform(cpal::Error::new(cpal::ErrorKind::PermissionDenied), true),
            InflectError::Permission(PermissionKind::Microphone)
        );

        // False-positive protection on Windows.
        for (kind, msg) in [
            (
                cpal::ErrorKind::BackendError,
                Some("The request is not supported. (os error 50)"),
            ),
            (
                cpal::ErrorKind::BackendError,
                Some("Access denied appdata (os error 502)"),
            ),
            (
                cpal::ErrorKind::BackendError,
                Some("Unexpected (os error -21470248910)"),
            ),
            (
                cpal::ErrorKind::BackendError,
                Some("Unexpected code 0x800700050"),
            ),
            (
                cpal::ErrorKind::BackendError,
                Some("Unexpected token A0x80070005"),
            ),
            (
                cpal::ErrorKind::BackendError,
                Some("AUDCLNT failure (os error -2004287484)"),
            ),
            (cpal::ErrorKind::BackendError, None),
            (
                cpal::ErrorKind::DeviceBusy,
                Some("Device busy (os error 5)"),
            ),
            (
                cpal::ErrorKind::DeviceNotAvailable,
                Some("No endpoint (os error -2147024891)"),
            ),
        ] {
            let err = match msg {
                Some(m) => cpal::Error::with_message(kind, m),
                None => cpal::Error::new(kind),
            };
            assert!(
                matches!(
                    map_cpal_error_for_platform(err, true),
                    InflectError::Audio(_)
                ),
                "must not misclassify ({kind:?}, {msg:?}) as Permission"
            );
        }
    }

    // Failure mode: a chosen microphone that is unplugged shows its device id, or Onset records
    // with another microphone without a word.
    #[test]
    fn a_chosen_microphone_that_is_gone_is_said_in_plain_words() {
        let id = "wasapi:{0.0.1.00000000}.{f2c1a0de-0000-4000-8000-000000000000}";
        let message = match resolve_input_device(&cpal::default_host(), Some(id)) {
            Ok(_) => panic!("no such microphone"),
            Err(err) => err.to_string(),
        };
        assert!(!message.contains("0.0.1"), "{message}");
        assert!(
            message.contains("The chosen microphone is not connected"),
            "{message}"
        );
        assert!(message.contains("Settings"), "{message}");
    }

    #[test]
    fn what_the_audio_system_says_comes_after_a_sentence_for_the_person() {
        for (kind, expected) in [
            (cpal::ErrorKind::DeviceNotAvailable, copy::MIC_DISCONNECTED),
            (cpal::ErrorKind::DeviceBusy, copy::MIC_BUSY),
            (
                cpal::ErrorKind::BackendError,
                "Could not open the microphone. AUDCLNT failure",
            ),
        ] {
            let err = cpal::Error::with_message(kind, "AUDCLNT failure");
            let InflectError::Audio(message) = map_cpal_error(err) else {
                panic!("{kind:?} is an audio error");
            };
            assert!(message.starts_with(expected), "{kind:?}: {message}");
        }
    }

    #[test]
    fn windows_mid_stream_wasapi_access_denied_surfaces_as_microphone_permission() {
        let backend = SimBackend::new(SAMPLE_RATE, 1, 64_000);
        let mut mic = simulated_mic(backend.clone(), 0);
        mic.start(None).expect("start");
        let sim = backend.take_latest();

        sim.errors.on_cpal_error_for_platform(
            cpal::Error::with_message(
                cpal::ErrorKind::BackendError,
                "Failed to start audio client: Access is denied. (os error -2147024891)",
            ),
            true,
        );

        let mut out = Vec::new();
        let err = mic
            .drain(&mut out)
            .expect_err("mid-stream E_ACCESSDENIED must surface permission error");
        assert_eq!(err, InflectError::Permission(PermissionKind::Microphone));
    }
}
