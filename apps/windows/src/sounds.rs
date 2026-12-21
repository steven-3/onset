//! Recording start/stop cues: pure decision rules and a dedicated playback thread so no audio
//! call ever runs on the window thread, the keyboard hook thread, or the engine observer thread.

use inflect_core::EngineStatus;
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

/// A recording shorter than this is a tap. The first tap of a double-tap is one.
pub const TAP_DURATION: Duration = Duration::from_millis(350);

/// A recording that starts this soon after a tap continues it without repeating the start cue.
pub const REJOIN_DURATION: Duration = Duration::from_millis(600);

/// Maximum cues kept waiting while the audio system is busy.
const MAX_PENDING_CUES: usize = 4;

/// 4-byte-aligned wrapper so embedded RIFF/WAVE bytes can be handed directly to `PlaySoundW`.
#[repr(align(4))]
struct AlignedWav<const N: usize>([u8; N]);

const START_WAV: AlignedWav<{ include_bytes!("../../macos/Resources/RecordingStart.wav").len() }> =
    AlignedWav(*include_bytes!("../../macos/Resources/RecordingStart.wav"));
const STOP_WAV: AlignedWav<{ include_bytes!("../../macos/Resources/RecordingStop.wav").len() }> =
    AlignedWav(*include_bytes!("../../macos/Resources/RecordingStop.wav"));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    Start,
    Stop,
}

impl SoundCue {
    pub const fn log_name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
        }
    }

    pub fn wav_bytes(self) -> &'static [u8] {
        match self {
            Self::Start => &START_WAV.0,
            Self::Stop => &STOP_WAV.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundEvent {
    StatusChanged(EngineStatus),
    AudioLevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    WaitingForAudio,
    Recording { since: Duration },
}

/// Pure state machine deciding when to request a start or stop recording cue.
pub struct RecordingSounds<N, P> {
    enabled: bool,
    phase: Phase,
    tap_ended: Option<Duration>,
    now: N,
    play: P,
}

impl<N, P> RecordingSounds<N, P>
where
    N: FnMut() -> Duration,
    P: FnMut(SoundCue),
{
    pub fn new(enabled: bool, now: N, play: P) -> Self {
        Self {
            enabled,
            phase: Phase::Idle,
            tap_ended: None,
            now,
            play,
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn receive(&mut self, event: &SoundEvent) {
        match event {
            SoundEvent::StatusChanged(EngineStatus::Recording { .. }) => {
                if self.phase == Phase::Idle {
                    self.phase = Phase::WaitingForAudio;
                }
            }
            SoundEvent::AudioLevel => {
                // The pump sends levels only after the first sample, even on a silent input.
                if self.phase != Phase::WaitingForAudio {
                    return;
                }
                let time = (self.now)();
                self.phase = Phase::Recording { since: time };
                // Double-tap to lock is a tap and then a recording. It gets one start and one
                // stop, not start, stop, start on top of each other.
                let continued = self
                    .tap_ended
                    .take()
                    .and_then(|ended| time.checked_sub(ended))
                    .is_some_and(|dt| dt < REJOIN_DURATION);
                if self.enabled && !continued {
                    (self.play)(SoundCue::Start);
                }
            }
            SoundEvent::StatusChanged(EngineStatus::Transcribing) => {
                if let Phase::Recording { since } = self.phase {
                    let time = (self.now)();
                    if time.checked_sub(since).is_some_and(|dt| dt < TAP_DURATION) {
                        self.tap_ended = Some(time);
                    } else if self.enabled {
                        (self.play)(SoundCue::Stop);
                    }
                }
                self.phase = Phase::Idle;
            }
            SoundEvent::StatusChanged(_) => {
                // Leaving Recording without Transcribing is a cancel, pause, or failure: play
                // no stop cue and do not treat a cancelled short recording as the first tap of
                // a double-tap. When already Idle (such as Ready right after a tap's brief
                // Transcribing), keep `tap_ended` so the second tap still rejoins it.
                if self.phase != Phase::Idle {
                    self.tap_ended = None;
                    self.phase = Phase::Idle;
                }
            }
        }
    }
}

#[derive(Default)]
struct WorkerState {
    ready: bool,
    quit: bool,
    pending: VecDeque<SoundCue>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<WorkerState>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, WorkerState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Non-blocking handle for requesting sound cues from any thread.
#[derive(Clone)]
pub struct SoundHandle {
    shared: Arc<Shared>,
}

impl SoundHandle {
    pub fn play(&self, cue: SoundCue) {
        let mut state = self.shared.lock();
        if state.quit {
            return;
        }
        if state.pending.len() >= MAX_PENDING_CUES {
            state.pending.pop_front();
        }
        state.pending.push_back(cue);
        drop(state);
        self.shared.changed.notify_one();
    }
}

/// Owns the dedicated sound playback thread. Dropping it tells the thread to stop and returns
/// immediately without waiting on an in-flight audio call.
pub struct SoundWorker {
    shared: Arc<Shared>,
}

impl SoundWorker {
    pub fn spawn(play: impl Fn(SoundCue) + Send + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        thread::Builder::new()
            .name("inflect-sounds".to_owned())
            .spawn(move || run_worker(&worker, &play))?;
        let mut state = shared.lock();
        while !state.ready && !state.quit {
            state = shared
                .changed
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
        drop(state);
        Ok(Self { shared })
    }

    pub fn handle(&self) -> SoundHandle {
        SoundHandle {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl Drop for SoundWorker {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.quit = true;
        state.pending.clear();
        drop(state);
        self.shared.changed.notify_all();
    }
}

fn run_worker(shared: &Shared, play: &impl Fn(SoundCue)) {
    {
        let mut state = shared.lock();
        state.ready = true;
        drop(state);
        shared.changed.notify_all();
    }
    loop {
        let cue = {
            let mut state = shared.lock();
            loop {
                if state.quit {
                    return;
                }
                if let Some(cue) = state.pending.pop_front() {
                    break cue;
                }
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(|e| e.into_inner());
            }
        };
        play(cue);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{ModelId, PermissionKind, RecordingTrigger};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Instant;

    // Failure modes covered:
    // 1. Start cue plays before first audio, repeats on Hold->HandsFree upgrade or extra levels,
    //    or stop cue fails to play on normal release.
    // 2. Disabled switch still plays cues, or toggling enabled mid-recording does not take effect
    //    immediately.
    // 3. Failed start before audio (permission/no-model/error) plays start or stop, or lets a
    //    stale AudioLevel trigger start.
    // 4. Cancelling an active recording (>350 ms) plays a stop cue or arms tap_ended so the next
    //    recording within 600 ms misses its start cue.
    // 5. Double-tap to lock plays start-stop-start instead of one start and one stop, or boundary
    //    durations (349 vs 350 ms tap, 599 vs 600 ms rejoin) are off by one.
    // 6. Embedded WAV buffers from apps/macos/Resources are empty, malformed, or identical.
    // 7. SoundWorker blocks the caller during a slow audio call, fails to be ready before spawn
    //    returns, grows an unbounded queue when wedged, or blocks shutdown on drop.

    type TestClock = Box<dyn FnMut() -> Duration>;
    type TestPlay = Box<dyn FnMut(SoundCue)>;

    struct Harness {
        clock: Rc<Cell<Duration>>,
        cues: Rc<RefCell<Vec<SoundCue>>>,
        sounds: RecordingSounds<TestClock, TestPlay>,
    }

    impl Harness {
        fn new(enabled: bool) -> Self {
            let clock = Rc::new(Cell::new(Duration::ZERO));
            let cues = Rc::new(RefCell::new(Vec::new()));
            let clock_c = Rc::clone(&clock);
            let cues_c = Rc::clone(&cues);
            let sounds = RecordingSounds::new(
                enabled,
                Box::new(move || clock_c.get()) as Box<dyn FnMut() -> Duration>,
                Box::new(move |cue| cues_c.borrow_mut().push(cue)) as Box<dyn FnMut(SoundCue)>,
            );
            Self {
                clock,
                cues,
                sounds,
            }
        }

        fn advance(&self, delta: Duration) {
            self.clock.set(self.clock.get() + delta);
        }

        fn status(&mut self, status: EngineStatus) {
            self.sounds.receive(&SoundEvent::StatusChanged(status));
        }

        fn audio(&mut self) {
            self.sounds.receive(&SoundEvent::AudioLevel);
        }

        fn take_cues(&self) -> Vec<SoundCue> {
            std::mem::take(&mut *self.cues.borrow_mut())
        }

        fn record_normal(&mut self) {
            self.status(EngineStatus::Recording {
                trigger: RecordingTrigger::Hold,
            });
            self.audio();
            self.status(EngineStatus::Recording {
                trigger: RecordingTrigger::HandsFree,
            });
            self.audio();
            self.advance(Duration::from_secs(2));
            self.status(EngineStatus::Transcribing);
            self.status(EngineStatus::Ready);
            self.advance(Duration::from_secs(2));
        }
    }

    #[test]
    fn normal_recording_plays_start_on_first_audio_and_stop_on_release() {
        let mut h = Harness::new(true);
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        assert_eq!(h.take_cues(), vec![], "no start before first audio");

        h.audio();
        assert_eq!(h.take_cues(), vec![SoundCue::Start]);

        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::HandsFree,
        });
        h.audio();
        assert_eq!(
            h.take_cues(),
            vec![],
            "upgrade and extra levels do not repeat start"
        );

        h.advance(Duration::from_secs(2));
        h.status(EngineStatus::Transcribing);
        assert_eq!(h.take_cues(), vec![SoundCue::Stop]);

        h.status(EngineStatus::Polishing);
        h.status(EngineStatus::Delivering);
        h.status(EngineStatus::Ready);
        assert_eq!(h.take_cues(), vec![]);
    }

    #[test]
    fn switch_off_plays_nothing_and_applies_immediately_when_flipped() {
        let mut h = Harness::new(false);
        assert!(!h.sounds.enabled());
        h.record_normal();
        assert_eq!(h.take_cues(), vec![]);

        // Turn on, start recording, turn off before release -> only start plays.
        h.sounds.set_enabled(true);
        assert!(h.sounds.enabled());
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.audio();
        assert_eq!(h.take_cues(), vec![SoundCue::Start]);
        h.sounds.set_enabled(false);
        h.advance(Duration::from_secs(2));
        h.status(EngineStatus::Transcribing);
        assert_eq!(h.take_cues(), vec![]);
        h.status(EngineStatus::Ready);

        // Turn on mid-recording -> stop plays at release.
        h.advance(Duration::from_secs(2));
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.audio();
        assert_eq!(h.take_cues(), vec![]);
        h.sounds.set_enabled(true);
        h.advance(Duration::from_secs(2));
        h.status(EngineStatus::Transcribing);
        assert_eq!(h.take_cues(), vec![SoundCue::Stop]);
    }

    #[test]
    fn failed_start_before_audio_plays_nothing() {
        let mut h = Harness::new(true);
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.status(EngineStatus::NeedsPermission(PermissionKind::Microphone));
        h.audio();
        assert_eq!(h.take_cues(), vec![]);

        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.status(EngineStatus::NoModel);
        h.audio();
        assert_eq!(h.take_cues(), vec![]);

        // Release before any audio arrived (NoAudio -> Idle -> Ready).
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.status(EngineStatus::Ready);
        h.audio();
        assert_eq!(h.take_cues(), vec![]);

        // A normal recording afterwards still works cleanly.
        h.record_normal();
        assert_eq!(h.take_cues(), vec![SoundCue::Start, SoundCue::Stop]);
    }

    #[test]
    fn cancel_during_recording_plays_no_stop_and_does_not_suppress_next_start() {
        let mut h = Harness::new(true);
        for abort_status in [
            EngineStatus::Ready,
            EngineStatus::NeedsPermission(PermissionKind::Microphone),
            EngineStatus::NoModel,
            EngineStatus::LoadingModel(ModelId::new("cohere")),
        ] {
            h.status(EngineStatus::Recording {
                trigger: RecordingTrigger::Hold,
            });
            h.audio();
            assert_eq!(h.take_cues(), vec![SoundCue::Start]);
            h.advance(Duration::from_secs(2));
            h.status(abort_status);
            assert_eq!(h.take_cues(), vec![], "cancel/abort must not play stop");

            // A short cancel (<350 ms) followed quickly by a new recording still gets start.
            h.advance(Duration::from_millis(100));
            h.status(EngineStatus::Recording {
                trigger: RecordingTrigger::Hold,
            });
            h.audio();
            assert_eq!(h.take_cues(), vec![SoundCue::Start]);
            h.advance(Duration::from_millis(100));
            h.status(EngineStatus::Ready);
            assert_eq!(h.take_cues(), vec![]);

            h.advance(Duration::from_millis(100));
            h.status(EngineStatus::Recording {
                trigger: RecordingTrigger::Hold,
            });
            h.audio();
            assert_eq!(
                h.take_cues(),
                vec![SoundCue::Start],
                "cancelled short recording must not act as a double-tap"
            );
            h.advance(Duration::from_secs(1));
            h.status(EngineStatus::Transcribing);
            assert_eq!(h.take_cues(), vec![SoundCue::Stop]);
            h.status(EngineStatus::Ready);
            h.advance(Duration::from_secs(2));
        }
    }

    #[test]
    fn double_tap_sounds_one_start_and_one_stop_and_respects_exact_thresholds() {
        let mut h = Harness::new(true);

        // Standard double-tap: 150 ms first tap, 150 ms gap, 3 s hands-free recording.
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.audio();
        h.advance(Duration::from_millis(150));
        h.status(EngineStatus::Transcribing);
        h.status(EngineStatus::Ready);
        h.advance(Duration::from_millis(150));
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::HandsFree,
        });
        h.audio();
        h.advance(Duration::from_secs(3));
        h.status(EngineStatus::Transcribing);
        h.status(EngineStatus::Ready);
        assert_eq!(h.take_cues(), vec![SoundCue::Start, SoundCue::Stop]);

        // Exact tap threshold: 349 ms suppresses stop; 599 ms rejoin suppresses start.
        h.advance(Duration::from_secs(2));
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.audio();
        h.advance(Duration::from_millis(349));
        h.status(EngineStatus::Transcribing);
        h.status(EngineStatus::Ready);
        assert_eq!(h.take_cues(), vec![SoundCue::Start]);

        h.advance(Duration::from_millis(599));
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::HandsFree,
        });
        h.audio();
        assert_eq!(h.take_cues(), vec![], "599 ms rejoins the tap");

        // Exact 350 ms recording plays stop.
        h.advance(Duration::from_millis(350));
        h.status(EngineStatus::Transcribing);
        h.status(EngineStatus::Ready);
        assert_eq!(h.take_cues(), vec![SoundCue::Stop]);

        // Tap followed by exact 600 ms gap does NOT rejoin: plays fresh start.
        h.advance(Duration::from_secs(2));
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.audio();
        h.advance(Duration::from_millis(100));
        h.status(EngineStatus::Transcribing);
        h.status(EngineStatus::Ready);
        assert_eq!(h.take_cues(), vec![SoundCue::Start]);

        h.advance(Duration::from_millis(600));
        h.status(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        h.audio();
        assert_eq!(
            h.take_cues(),
            vec![SoundCue::Start],
            "600 ms starts a fresh recording"
        );
    }

    #[test]
    fn embedded_wav_files_are_valid_distinct_riff_wave_assets() {
        let start = SoundCue::Start.wav_bytes();
        let stop = SoundCue::Stop.wav_bytes();
        for (name, bytes) in [("start", start), ("stop", stop)] {
            assert!(bytes.len() > 44, "{name} wav too short: {}", bytes.len());
            assert_eq!(&bytes[0..4], b"RIFF", "{name} missing RIFF header");
            assert_eq!(&bytes[8..12], b"WAVE", "{name} missing WAVE header");
            assert_eq!(
                bytes.as_ptr().align_offset(4),
                0,
                "{name} wav bytes must be 4-byte aligned"
            );
        }
        assert_ne!(start, stop, "start and stop cues must differ");
        assert_eq!(SoundCue::Start.log_name(), "start");
        assert_eq!(SoundCue::Stop.log_name(), "stop");
    }

    #[test]
    fn worker_plays_on_its_own_thread_without_blocking_caller_or_drop() {
        let caller_tid = thread::current().id();
        let played = Arc::new(Mutex::new(Vec::<(SoundCue, thread::ThreadId)>::new()));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let started = Arc::new(AtomicUsize::new(0));

        let played_c = Arc::clone(&played);
        let gate_c = Arc::clone(&gate);
        let started_c = Arc::clone(&started);
        let worker = SoundWorker::spawn(move |cue| {
            started_c.fetch_add(1, Ordering::SeqCst);
            let mut open = gate_c.0.lock().unwrap();
            while !*open {
                open = gate_c.1.wait(open).unwrap();
            }
            drop(open);
            played_c.lock().unwrap().push((cue, thread::current().id()));
        })
        .unwrap();

        let handle = worker.handle();

        // Caller returns immediately even while worker is blocked on the gate.
        let t0 = Instant::now();
        handle.play(SoundCue::Start);
        assert!(t0.elapsed() < Duration::from_millis(100));

        // Wait until worker enters the blocked play call for Start.
        let deadline = Instant::now() + Duration::from_secs(2);
        while started.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < deadline, "worker did not start playing");
            thread::sleep(Duration::from_millis(1));
        }

        // Enqueue more than MAX_PENDING_CUES while wedged: caller stays non-blocking and queue
        // stays bounded (keeps the newest cues).
        let t1 = Instant::now();
        for _ in 0..8 {
            handle.play(SoundCue::Start);
        }
        handle.play(SoundCue::Stop);
        assert!(t1.elapsed() < Duration::from_millis(100));

        // Open gate and let queued cues drain.
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();

        let deadline = Instant::now() + Duration::from_secs(2);
        while played.lock().unwrap().last().map(|(c, _)| *c) != Some(SoundCue::Stop) {
            assert!(Instant::now() < deadline, "queued stop cue never ran");
            thread::sleep(Duration::from_millis(1));
        }
        let log = played.lock().unwrap().clone();
        assert!(
            log.len() <= 1 + MAX_PENDING_CUES,
            "queue exceeded bound: {} items",
            log.len()
        );
        assert!(log.iter().all(|(_, tid)| *tid != caller_tid));

        // Block the worker again, then drop it: drop must NOT wait on the blocked audio call.
        *gate.0.lock().unwrap() = false;
        let before = started.load(Ordering::SeqCst);
        handle.play(SoundCue::Start);
        let deadline = Instant::now() + Duration::from_secs(2);
        while started.load(Ordering::SeqCst) == before {
            assert!(Instant::now() < deadline, "worker did not pick up cue");
            thread::sleep(Duration::from_millis(1));
        }

        let drop_start = Instant::now();
        drop(worker);
        assert!(drop_start.elapsed() < Duration::from_millis(200));

        // Unblock so the worker thread can exit cleanly and release its Arc clones.
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Arc::strong_count(&played) > 1 {
            assert!(Instant::now() < deadline, "worker thread did not exit");
            thread::sleep(Duration::from_millis(1));
        }
    }
}
