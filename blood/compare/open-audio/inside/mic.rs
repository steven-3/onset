use std::sync::Mutex;

/// What becomes of the microphones that a comparison opens.
#[derive(Default)]
pub struct Opened {
    last: Option<(CallbackIngress, CaptureErrorSink)>,
    pub now: u64,
    pub ever: u64,
    pub refuses: bool,
}

/// Microphones that no device feeds.
struct Pretend {
    rate: u32,
    channels: u16,
    room: usize,
    all: Arc<Mutex<Opened>>,
}

struct Handle(Arc<Mutex<Opened>>);

impl StreamHandle for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.lock().unwrap().now -= 1;
    }
}

impl CaptureBackend for Pretend {
    fn list_devices(&self) -> Result<Vec<AudioDevice>> {
        Ok(Vec::new())
    }

    fn open_stream(&self, device: Option<&str>, preroll_ms: u32, mode: u8) -> Result<ActiveStream> {
        if self.all.lock().unwrap().refuses {
            return Err(InflectError::Audio("refused".to_owned()));
        }
        let (mut active, ingress, errors) = ActiveStream::build(
            self.rate,
            self.channels,
            preroll_ms,
            self.room,
            mode,
            device.map(str::to_owned),
        )?;
        active.attach_handle(Box::new(Handle(self.all.clone())));
        let mut all = self.all.lock().unwrap();
        all.last = Some((ingress, errors));
        all.now += 1;
        all.ever += 1;
        Ok(active)
    }
}

pub fn pretend(rate: u32, channels: u16, room: usize, preroll_ms: u32) -> (MicAudioSource, Arc<Mutex<Opened>>) {
    let all = Arc::new(Mutex::new(Opened::default()));
    let backend = Box::new(Pretend { rate, channels, room, all: all.clone() });
    let warm_policy = WarmPolicy { unload_after_idle_secs: None, preroll_ms };
    (MicAudioSource { warm_policy, state: MicState::Idle, used: None, backend }, all)
}

pub fn play(all: &Mutex<Opened>, samples: &[f32], whole_numbers: bool) {
    let Some((ingress, _)) = &mut all.lock().unwrap().last else { return };
    if whole_numbers {
        let samples: Vec<i16> = samples.iter().map(|s| (s * 32_768.0) as i16).collect();
        ingress.push_interleaved(&samples);
    } else {
        ingress.push_interleaved(samples);
    }
}

pub fn fault(all: &Mutex<Opened>, code: u8) {
    let Some((_, errors)) = &all.lock().unwrap().last else { return };
    let kind = match code {
        0 => cpal::ErrorKind::Xrun,
        1 => cpal::ErrorKind::DeviceNotAvailable,
        2 => cpal::ErrorKind::StreamInvalidated,
        3 => cpal::ErrorKind::PermissionDenied,
        _ => cpal::ErrorKind::BackendError,
    };
    errors.on_cpal_error(kind.into());
}
