//! The recording sounds and the thread that plays them. An audio call can take as long as the
//! audio system likes, so nothing that has a dictation to do waits for this thread.

use inflect_core::RecordingCue;
use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;

/// The most cues that wait while the audio system is busy.
const MAX_WAITING: usize = 4;

/// Aligned as `PlaySoundW` reads the WAVE headers.
#[repr(align(4))]
struct Wav<const N: usize>([u8; N]);

static START: Wav<{ include_bytes!("../../macos/Resources/RecordingStart.wav").len() }> =
    Wav(*include_bytes!("../../macos/Resources/RecordingStart.wav"));
static STOP: Wav<{ include_bytes!("../../macos/Resources/RecordingStop.wav").len() }> =
    Wav(*include_bytes!("../../macos/Resources/RecordingStop.wav"));

/// Plays `cue` with `play`, which is given the WAV file and says whether the system took it. Logs
/// that the cue was asked for and, on a line of its own, that the system refused it.
pub fn play_logged(
    cue: RecordingCue,
    play: impl FnOnce(&'static [u8]) -> bool,
    log: impl Fn(&str),
) {
    let (name, wav): (_, &'static [u8]) = match cue {
        RecordingCue::Start => ("start", &START.0),
        RecordingCue::Stop => ("stop", &STOP.0),
    };
    log(&format!("cue={name}"));
    if !play(wav) {
        log(&format!("play_failed={name}"));
    }
}

#[derive(Default)]
struct Waiting {
    cues: VecDeque<RecordingCue>,
    quit: bool,
}

#[derive(Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    changed: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Asks for sounds from any thread.
#[derive(Clone)]
pub struct SoundHandle(Arc<Queue>);

impl SoundHandle {
    /// Never waits. The engine's observer thread asks, in the middle of a dictation, so a cue is
    /// dropped when the sound thread has the queue at this moment or the queue is full.
    pub fn play(&self, cue: RecordingCue) {
        let Ok(mut waiting) = self.0.waiting.try_lock() else {
            return;
        };
        if waiting.cues.len() < MAX_WAITING {
            waiting.cues.push_back(cue);
        }
        drop(waiting);
        self.0.changed.notify_one();
    }
}

/// Owns the sound thread. Dropping it tells the thread to end and does not wait for a sound.
pub struct SoundWorker(Arc<Queue>);

impl SoundWorker {
    pub fn spawn(play: impl Fn(RecordingCue) + Send + 'static) -> io::Result<Self> {
        Self::spawn_on(Arc::default(), play)
    }

    /// Returns without waiting for the thread to run: a cue asked for before that waits in `queue`.
    fn spawn_on(
        queue: Arc<Queue>,
        play: impl Fn(RecordingCue) + Send + 'static,
    ) -> io::Result<Self> {
        let worker = Arc::clone(&queue);
        thread::Builder::new()
            .name("inflect-sounds".to_owned())
            .spawn(move || run(&worker, &play))?;
        Ok(Self(queue))
    }

    pub fn handle(&self) -> SoundHandle {
        SoundHandle(Arc::clone(&self.0))
    }
}

impl Drop for SoundWorker {
    fn drop(&mut self) {
        self.0.lock().quit = true;
        self.0.changed.notify_one();
    }
}

fn run(queue: &Queue, play: &impl Fn(RecordingCue)) {
    loop {
        let mut waiting = queue
            .changed
            .wait_while(queue.lock(), |waiting| {
                !waiting.quit && waiting.cues.is_empty()
            })
            .unwrap_or_else(|e| e.into_inner());
        if waiting.quit {
            return;
        }
        let cue = waiting.cues.pop_front();
        drop(waiting);
        if let Some(cue) = cue {
            play(cue);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RecordingCue::{Start, Stop};
    use std::cell::RefCell;
    use std::sync::mpsc;
    use std::time::Duration;

    // Failure modes covered:
    // 1. The embedded WAV files are empty, malformed, unaligned or the same.
    // 2. A sound the system refused leaves no trace, or reads in the log as one that played.
    // 3. Start-up waits for the sound thread to run before it arms the shortcut, or a cue asked
    //    for before the thread runs is lost.
    // 4. Asking for a cue waits while the sound thread holds the queue or is inside an audio call.
    // 5. The queue grows without end while the audio system hangs.
    // 6. Quitting waits for a sound, or the thread stays behind.

    const LONG: Duration = Duration::from_secs(10);

    /// Runs `action` on its own thread and says whether it finished. The thread is left behind
    /// when it did not, so a wait fails the test and does not hang it.
    fn finishes<T: Send + 'static>(action: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (done_tx, done_rx) = mpsc::channel();
        thread::spawn(move || done_tx.send(action()));
        done_rx.recv_timeout(Duration::from_secs(2)).ok()
    }

    #[test]
    fn the_embedded_sounds_are_two_wave_files() {
        let wavs = RefCell::new(Vec::new());
        for cue in [Start, Stop] {
            play_logged(
                cue,
                |wav| {
                    wavs.borrow_mut().push(wav);
                    true
                },
                |_| {},
            );
        }
        let wavs = wavs.into_inner();
        for wav in &wavs {
            assert!(wav.len() > 44);
            assert_eq!((&wav[0..4], &wav[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
            assert_eq!(wav.as_ptr().align_offset(4), 0);
        }
        assert_ne!(wavs[0], wavs[1]);
    }

    #[test]
    fn a_sound_the_system_refused_is_logged_on_its_own_line() {
        let lines = |cue, taken| {
            let lines = RefCell::new(Vec::new());
            play_logged(
                cue,
                |_| taken,
                |line| lines.borrow_mut().push(line.to_owned()),
            );
            lines.into_inner()
        };
        assert_eq!(lines(Start, true), ["cue=start"]);
        assert_eq!(lines(Stop, true), ["cue=stop"]);
        assert_eq!(lines(Start, false), ["cue=start", "play_failed=start"]);
        assert_eq!(lines(Stop, false), ["cue=stop", "play_failed=stop"]);
    }

    #[test]
    fn starting_does_not_wait_for_the_thread_and_keeps_a_cue_asked_for_before_it_runs() {
        let queue = Arc::<Queue>::default();
        SoundHandle(Arc::clone(&queue)).play(Start);
        // The thread cannot get anywhere while this is held, as when it has not run yet.
        let held = queue.lock();
        let (played_tx, played_rx) = mpsc::channel();
        let spawned = Arc::clone(&queue);
        let worker = finishes(move || {
            SoundWorker::spawn_on(spawned, move |cue| played_tx.send(cue).unwrap()).unwrap()
        });
        drop(held);
        let worker = worker.expect("starting waits for the sound thread");
        assert_eq!(played_rx.recv_timeout(LONG), Ok(Start));
        drop(worker);
    }

    #[test]
    fn a_cue_that_cannot_be_queued_at_once_is_dropped() {
        let queue = Arc::<Queue>::default();
        let handle = SoundHandle(Arc::clone(&queue));
        // Held as by a sound thread that lost the processor in the middle of taking a cue.
        let held = queue.lock();
        let asked = finishes(move || handle.play(Start));
        assert!(held.cues.is_empty());
        drop(held);
        assert!(
            asked.is_some(),
            "asking for a cue waits for the sound thread"
        );
    }

    #[test]
    fn an_audio_call_that_hangs_holds_up_no_one() {
        let (playing_tx, playing_rx) = mpsc::channel();
        let (go_on_tx, go_on_rx) = mpsc::channel::<()>();
        let worker = SoundWorker::spawn(move |cue| {
            playing_tx.send((cue, thread::current().id())).unwrap();
            let _ = go_on_rx.recv();
        })
        .unwrap();
        let handle = worker.handle();
        handle.play(Start);
        let (cue, thread_id) = playing_rx.recv_timeout(LONG).unwrap();
        assert_eq!(cue, Start);
        assert_ne!(thread_id, thread::current().id());

        let asking = handle.clone();
        finishes(move || (0..100).for_each(|_| asking.play(Stop))).expect("asking waits");
        assert_eq!(handle.0.lock().cues.len(), MAX_WAITING);

        finishes(move || drop(worker)).expect("quitting waits for the sound");
        // The call returns, and the thread ends with its closure instead of playing the rest.
        drop(go_on_tx);
        assert_eq!(
            playing_rx.recv_timeout(LONG),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }
}
