//! Non-blocking bridge from the engine observer thread to the Win32 GUI thread,
//! plus deferred signal flags shared between `tray_wnd_proc` and the outer loop.

use crate::level::LevelRateLimiter;
use crate::model_setup::SpeakerDownload;
use crate::presenter::AppEvent;
use crate::tray_model::TrayMenuTrigger;
use inflect_core::{
    AudioLevel, DownloadProgress, EngineObserver, EngineStatus, HistoryEntry, InflectError,
    LearnedWord, RecordingCue, RecordingSoundEvent, RecordingSounds,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
use windows_sys::Win32::Foundation::HWND;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

#[cfg(windows)]
pub(crate) const WM_APP_OBSERVER: u32 = WM_APP + 20;

pub struct QueuedEvent {
    pub event: AppEvent,
    pub at: Duration,
}

type WakeFn = Box<dyn Fn(usize) -> bool + Send + Sync>;

/// Non-blocking bridge from the engine observer thread to the Win32 GUI thread.
pub struct UiMailbox {
    queue: Mutex<VecDeque<QueuedEvent>>,
    wake_posted: AtomicBool,
    closed: AtomicBool,
    hwnd: AtomicUsize,
    wake: WakeFn,
}

impl UiMailbox {
    #[cfg(windows)]
    pub fn new() -> Self {
        Self::with_waker(|raw| {
            // SAFETY: `PostMessageW` is thread-safe and non-blocking. `TrayHostWindow::drop`
            // and shutdown clear `hwnd` before `DestroyWindow`, but a push that already read
            // the handle can still post just after. That post fails on a dead handle, and it
            // carries no pointer or state, only this wake.
            unsafe { PostMessageW(raw as HWND, WM_APP_OBSERVER, 0, 0) != 0 }
        })
    }

    pub fn with_waker(wake: impl Fn(usize) -> bool + Send + Sync + 'static) -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            wake_posted: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            hwnd: AtomicUsize::new(0),
            wake: Box::new(wake),
        }
    }

    #[cfg(windows)]
    pub fn set_hwnd(&self, hwnd: HWND) {
        self.set_hwnd_raw(hwnd as usize);
    }

    pub fn set_hwnd_raw(&self, raw: usize) {
        if !self.closed.load(Ordering::Acquire) {
            self.hwnd.store(raw, Ordering::Release);
        }
    }

    pub fn clear_hwnd(&self) {
        self.hwnd.store(0, Ordering::Release);
    }

    /// Stop accepting new events and clear the window handle before teardown.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.hwnd.store(0, Ordering::Release);
        self.wake_posted.store(false, Ordering::Release);
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.clear();
    }

    pub fn is_empty(&self) -> bool {
        let queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.is_empty()
    }

    pub fn push(&self, item: QueuedEvent) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        {
            let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            if self.closed.load(Ordering::Acquire) {
                return;
            }
            queue.push_back(item);
        }
        if !self.wake_posted.swap(true, Ordering::AcqRel) {
            let raw = self.hwnd.load(Ordering::Acquire);
            if raw != 0 && !self.closed.load(Ordering::Acquire) {
                if !(self.wake)(raw) {
                    self.wake_posted.store(false, Ordering::Release);
                }
            } else {
                self.wake_posted.store(false, Ordering::Release);
            }
        }
    }

    /// Swap pending events into `out`, reusing both buffers across wakes.
    pub fn drain_into(&self, out: &mut VecDeque<QueuedEvent>) {
        out.clear();
        self.wake_posted.store(false, Ordering::Release);
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::swap(&mut *queue, out);
    }
}

#[cfg(windows)]
impl Default for UiMailbox {
    fn default() -> Self {
        Self::new()
    }
}

/// `EngineObserver` implementation that rate-limits audio levels and posts events to the UI thread
/// without blocking the engine or touching any Win32 window directly.
pub struct WindowObserver {
    mailbox: Arc<UiMailbox>,
    now: Box<dyn Fn() -> Duration + Send + Sync>,
    was_recording: AtomicBool,
    dictating: Arc<AtomicBool>,
    level_limiter: Mutex<LevelRateLimiter>,
    /// What was told last of the speaker model.
    speaker: Mutex<SpeakerDownload>,
    /// Locked on the engine's observer thread only.
    sounds: Mutex<RecordingSounds>,
    /// `Settings::sounds`. The window thread sets it without waiting for the observer thread.
    sounds_enabled: AtomicBool,
    /// Asks for a cue. Called on the engine's observer thread, so it must not wait.
    play: Box<dyn Fn(RecordingCue) + Send + Sync>,
}

impl WindowObserver {
    pub fn new(
        mailbox: Arc<UiMailbox>,
        now: impl Fn() -> Duration + Send + Sync + 'static,
        sounds_enabled: bool,
        play: impl Fn(RecordingCue) + Send + Sync + 'static,
    ) -> Self {
        Self {
            mailbox,
            now: Box::new(now),
            was_recording: AtomicBool::new(false),
            dictating: Arc::default(),
            level_limiter: Mutex::new(LevelRateLimiter::new()),
            speaker: Mutex::default(),
            sounds: Mutex::new(RecordingSounds::default()),
            sounds_enabled: AtomicBool::new(sounds_enabled),
            play: Box::new(play),
        }
    }

    /// Whether a dictation is recorded, transcribed, rewritten or delivered, for the updater to
    /// read without waiting for anyone.
    pub fn dictating(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.dictating)
    }

    /// Applies `Settings::sounds` from the next cue on, also in the middle of a recording.
    pub fn set_sounds_enabled(&self, enabled: bool) {
        self.sounds_enabled.store(enabled, Ordering::Release);
    }

    fn sound(&self, event: RecordingSoundEvent, at: Duration) {
        let enabled = self.sounds_enabled.load(Ordering::Acquire);
        let cue = self
            .sounds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .receive(event, at, enabled);
        if let Some(cue) = cue {
            (self.play)(cue);
        }
    }
}

impl EngineObserver for WindowObserver {
    fn on_status_changed(&self, status: EngineStatus) {
        let is_recording = matches!(status, EngineStatus::Recording { .. });
        let prev_recording = self.was_recording.swap(is_recording, Ordering::AcqRel);
        if is_recording && !prev_recording {
            self.level_limiter
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reset();
        }
        self.dictating.store(
            matches!(
                status,
                EngineStatus::Recording { .. }
                    | EngineStatus::Transcribing
                    | EngineStatus::Polishing
                    | EngineStatus::Delivering
            ),
            Ordering::Release,
        );
        let at = (self.now)();
        self.sound(RecordingSoundEvent::from(&status), at);
        self.mailbox.push(QueuedEvent {
            event: AppEvent::StatusChanged(status),
            at,
        });
    }

    fn on_audio_level(&self, level: AudioLevel) {
        if !self.was_recording.load(Ordering::Acquire) {
            return;
        }
        let at = (self.now)();
        self.sound(RecordingSoundEvent::AudioLevel, at);
        let accepted = self
            .level_limiter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .accept_raw(at, level.rms);
        if let Some(peak_raw) = accepted {
            self.mailbox.push(QueuedEvent {
                event: AppEvent::AudioLevel { rms: peak_raw },
                at,
            });
        }
    }

    fn on_partial_text(&self, _text: String) {}

    fn on_dictation_finished(&self, entry: HistoryEntry) {
        self.was_recording.store(false, Ordering::Release);
        self.mailbox.push(QueuedEvent {
            event: AppEvent::DictationFinished(Box::new(entry)),
            at: (self.now)(),
        });
    }

    /// Posts that History changed and nothing more: the menu reads what it shows from History.
    fn on_dictation_saved(&self, _entry: HistoryEntry) {
        self.mailbox.push(QueuedEvent {
            event: AppEvent::DictationSaved,
            at: (self.now)(),
        });
    }

    fn on_dictation_unsaved(&self, entry: HistoryEntry) {
        self.mailbox.push(QueuedEvent {
            event: AppEvent::DictationUnsaved(Box::new(entry)),
            at: (self.now)(),
        });
    }

    fn on_word_learned(&self, word: LearnedWord) {
        self.mailbox.push(QueuedEvent {
            event: AppEvent::WordLearned(word),
            at: (self.now)(),
        });
    }

    /// The window thread downloads the other models itself.
    fn on_download_progress(&self, progress: DownloadProgress) {
        let Some(now) = SpeakerDownload::of(&progress) else {
            return;
        };
        let mut last = self.speaker.lock().unwrap_or_else(|e| e.into_inner());
        // Each piece that comes is told, and the window shows whole percents.
        if *last != now {
            last.clone_from(&now);
            self.mailbox.push(QueuedEvent {
                event: AppEvent::SpeakerDownload(now),
                at: (self.now)(),
            });
        }
    }

    fn on_error(&self, error: InflectError) {
        self.mailbox.push(QueuedEvent {
            event: AppEvent::EngineError(error),
            at: (self.now)(),
        });
    }
}

/// Deferred host window signals recorded by `tray_wnd_proc` during outer and nested loops.
#[derive(Debug, Default)]
pub struct HostSignals {
    observer_wake: AtomicBool,
    open_menu: AtomicBool,
    taskbar_created: AtomicBool,
    theme_changed: AtomicBool,
    dpi_changed: AtomicBool,
    show_existing: AtomicBool,
    menu_trigger: Mutex<Option<TrayMenuTrigger>>,
    fired_timers: Mutex<Vec<usize>>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct DrainedSignals {
    pub observer_wake: bool,
    pub open_menu: bool,
    pub menu_trigger: Option<TrayMenuTrigger>,
    pub taskbar_created: bool,
    pub theme_changed: bool,
    pub dpi_changed: bool,
    pub show_existing: bool,
    pub fired_timers: Vec<usize>,
}

impl HostSignals {
    pub fn mark_observer_wake(&self) {
        self.observer_wake.store(true, Ordering::Release);
    }

    pub fn mark_open_menu(&self, trigger: TrayMenuTrigger) {
        *self.menu_trigger.lock().unwrap_or_else(|e| e.into_inner()) = Some(trigger);
        self.open_menu.store(true, Ordering::Release);
    }

    pub fn mark_taskbar_created(&self) {
        self.taskbar_created.store(true, Ordering::Release);
    }

    pub fn mark_theme_changed(&self) {
        self.theme_changed.store(true, Ordering::Release);
    }

    pub fn mark_dpi_changed(&self) {
        self.dpi_changed.store(true, Ordering::Release);
    }

    pub fn mark_show_existing(&self) {
        self.show_existing.store(true, Ordering::Release);
    }

    pub fn mark_timer(&self, id: usize) {
        let mut guard = self.fired_timers.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.contains(&id) {
            guard.push(id);
        }
    }

    pub fn has_pending(&self, include_menu: bool) -> bool {
        self.observer_wake.load(Ordering::Acquire)
            || self.taskbar_created.load(Ordering::Acquire)
            || self.theme_changed.load(Ordering::Acquire)
            || self.dpi_changed.load(Ordering::Acquire)
            || self.show_existing.load(Ordering::Acquire)
            || (include_menu && self.open_menu.load(Ordering::Acquire))
            || !self
                .fired_timers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
    }

    pub fn take_all(&self, include_menu: bool) -> DrainedSignals {
        let (open_menu, menu_trigger) = if include_menu {
            let triggered = self.open_menu.swap(false, Ordering::AcqRel);
            let trigger = if triggered {
                self.menu_trigger
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
            } else {
                None
            };
            (triggered, trigger)
        } else {
            (false, None)
        };
        let fired_timers = {
            let mut guard = self.fired_timers.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *guard)
        };
        DrainedSignals {
            observer_wake: self.observer_wake.swap(false, Ordering::AcqRel),
            open_menu,
            menu_trigger,
            taskbar_created: self.taskbar_created.swap(false, Ordering::AcqRel),
            theme_changed: self.theme_changed.swap(false, Ordering::AcqRel),
            dpi_changed: self.dpi_changed.swap(false, Ordering::AcqRel),
            show_existing: self.show_existing.swap(false, Ordering::AcqRel),
            fired_timers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_setup::ModelState;
    use crate::tray_model::{TrayAsk, TrayMenuTrigger, TrayTriggerSource};
    use inflect_core::{
        AudioLevel, DownloadPhase, EngineObserver, EngineStatus, HistoryId, HistoryStatus, ModeId,
        ModelId, RecordingTrigger, SPEAKER_MODEL, Timings,
    };
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    // Failure modes covered:
    // 1. Multiple pushes before drain post multiple wakes instead of coalescing into one.
    // 2. A failed PostMessageW leaves wake_posted stuck true, stranding subsequent events,
    //    or leaves is_empty() false undetected before blocking in GetMessageW.
    // 3. Closing the mailbox still posts to a stale HWND or queues events after shutdown.
    // 4. WindowObserver forwards audio levels while not recording, exceeds 30 Hz, or forgets
    //    to reset the rate limiter on a new recording.
    // 5. Nested modal loops lose the menu trigger or other flags
    //    when draining non-menu signals, or duplicate fired timer IDs.
    // 6. A dictation History saved without pasting it posts nothing, so the menu misses a
    //    cancelled or unpasted dictation; or its words ride along to the window thread. One that
    //    nothing holds loses its last copy.
    // 7. WindowObserver does not tell the sound rules about the first audio, a release or a
    //    cancel, or does not apply the sounds switch at once.
    // 9. Every piece of the speaker model's download wakes the window, or another model's does.
    // 8. Setting the sounds switch on the window thread waits for the observer thread.

    fn silent_observer(mailbox: &Arc<UiMailbox>) -> WindowObserver {
        let origin = Instant::now();
        WindowObserver::new(Arc::clone(mailbox), move || origin.elapsed(), false, |_| {})
    }

    const LEVEL: AudioLevel = AudioLevel {
        rms: 0.2,
        peak: 0.2,
    };
    const RECORDING: EngineStatus = EngineStatus::Recording {
        trigger: RecordingTrigger::Hold,
    };

    #[test]
    fn only_news_of_the_speaker_models_download_reaches_the_window() {
        let mailbox = Arc::new(UiMailbox::with_waker(|_| true));
        let observer = silent_observer(&mailbox);
        let tell = |id: &str, bytes, phase| {
            observer.on_download_progress(DownloadProgress {
                model_id: ModelId::new(id),
                downloaded_bytes: bytes,
                total_bytes: Some(1_000),
                phase,
            });
        };
        tell("another", 500, DownloadPhase::Downloading);
        for bytes in [100, 101, 109, 110] {
            tell(SPEAKER_MODEL, bytes, DownloadPhase::Downloading);
        }
        let message = "no internet".to_owned();
        tell(SPEAKER_MODEL, 0, DownloadPhase::Failed { message });
        let message = "cancelled".to_owned();
        tell(SPEAKER_MODEL, 0, DownloadPhase::Failed { message });
        let mut told = VecDeque::new();
        mailbox.drain_into(&mut told);
        let told: Vec<_> = told
            .into_iter()
            .map(|it| match it.event {
                AppEvent::SpeakerDownload(now) => now,
                other => panic!("{other:?}"),
            })
            .collect();
        let share = |share| SpeakerDownload::Runs(ModelState::Downloading(Some(share)));
        assert_eq!(
            told,
            [
                share(10),
                share(11),
                SpeakerDownload::Failed("no internet".to_owned()),
                SpeakerDownload::None,
            ]
        );
    }

    #[test]
    fn mailbox_coalesces_wakes_recovers_failed_post_and_stops_on_close() {
        let posts = Arc::new(AtomicUsize::new(0));
        let allow_post = Arc::new(AtomicBool::new(true));
        let posts_c = Arc::clone(&posts);
        let allow_c = Arc::clone(&allow_post);
        let mailbox = UiMailbox::with_waker(move |_hwnd| {
            posts_c.fetch_add(1, Ordering::AcqRel);
            allow_c.load(Ordering::Acquire)
        });
        mailbox.set_hwnd_raw(0x1234);

        // Two pushes coalesce into one wake.
        mailbox.push(QueuedEvent {
            event: AppEvent::StatusChanged(EngineStatus::Ready),
            at: Duration::from_millis(1),
        });
        mailbox.push(QueuedEvent {
            event: AppEvent::StatusChanged(EngineStatus::Transcribing),
            at: Duration::from_millis(2),
        });
        assert_eq!(posts.load(Ordering::Acquire), 1);
        assert!(!mailbox.is_empty());

        // Draining takes every queued event.
        let mut buf = VecDeque::new();
        mailbox.drain_into(&mut buf);
        assert_eq!(buf.len(), 2);
        assert!(mailbox.is_empty());

        // Push again after drain -> new wake posted, and only the new event is drained.
        mailbox.push(QueuedEvent {
            event: AppEvent::StatusChanged(EngineStatus::Ready),
            at: Duration::from_millis(3),
        });
        assert_eq!(posts.load(Ordering::Acquire), 2);
        mailbox.drain_into(&mut buf);
        assert_eq!(buf.len(), 1);

        // Failed PostMessageW leaves event queued (is_empty == false) and clears wake_posted
        // so the next push can wake again.
        allow_post.store(false, Ordering::Release);
        mailbox.push(QueuedEvent {
            event: AppEvent::StatusChanged(EngineStatus::Polishing),
            at: Duration::from_millis(4),
        });
        assert_eq!(posts.load(Ordering::Acquire), 3);
        assert!(!mailbox.is_empty());

        allow_post.store(true, Ordering::Release);
        mailbox.push(QueuedEvent {
            event: AppEvent::StatusChanged(EngineStatus::Delivering),
            at: Duration::from_millis(5),
        });
        assert_eq!(posts.load(Ordering::Acquire), 4);
        mailbox.drain_into(&mut buf);
        assert_eq!(buf.len(), 2);

        // Closing clears hwnd and prevents any further posts or queued items.
        mailbox.close();
        mailbox.push(QueuedEvent {
            event: AppEvent::StatusChanged(EngineStatus::Ready),
            at: Duration::from_millis(6),
        });
        assert_eq!(posts.load(Ordering::Acquire), 4);
        assert!(mailbox.is_empty());
    }

    #[test]
    fn window_observer_ignores_idle_levels_and_forwards_recording_levels() {
        let mailbox = Arc::new(UiMailbox::with_waker(|_| true));
        let observer = silent_observer(&mailbox);

        // Audio levels while idle are ignored.
        observer.on_audio_level(AudioLevel {
            rms: 0.5,
            peak: 0.5,
        });
        assert!(mailbox.is_empty());

        // Recording enables level forwarding and resets rate limiter.
        observer.on_status_changed(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        });
        observer.on_audio_level(AudioLevel {
            rms: 0.3,
            peak: 0.3,
        });

        let mut buf = VecDeque::new();
        mailbox.drain_into(&mut buf);
        assert_eq!(buf.len(), 2);
        assert!(matches!(
            buf[0].event,
            AppEvent::StatusChanged(EngineStatus::Recording { .. })
        ));
        assert!(matches!(buf[1].event, AppEvent::AudioLevel { .. }));
    }

    #[test]
    fn window_observer_posts_the_words_of_a_dictation_only_when_nothing_else_has_them() {
        let mailbox = Arc::new(UiMailbox::with_waker(|_| true));
        let observer = silent_observer(&mailbox);

        let entry = HistoryEntry {
            id: HistoryId::new("h1"),
            created_at: 1_000,
            raw_text: "the words".to_owned(),
            final_text: "the words".to_owned(),
            mode: ModeId::clean(),
            model: ModelId::new("cohere"),
            app: None,
            audio_ms: 900,
            timings: Timings::default(),
            status: HistoryStatus::Cancelled,
            sensitive: false,
            blocked_by: None,
            style: None,
            rewrite: None,
            made: None,
        };
        observer.on_dictation_saved(entry.clone());
        observer.on_dictation_unsaved(entry);

        let mut buf = VecDeque::new();
        mailbox.drain_into(&mut buf);
        assert_eq!(buf.len(), 2);
        assert!(matches!(buf[0].event, AppEvent::DictationSaved));
        assert!(matches!(
            &buf[1].event,
            AppEvent::DictationUnsaved(entry) if entry.final_text == "the words"
        ));
    }

    #[test]
    fn window_observer_asks_for_the_recording_sounds() {
        let now_ms = Arc::new(AtomicUsize::new(0));
        let (cue_tx, cue_rx) = mpsc::channel();
        let clock = Arc::clone(&now_ms);
        let observer = WindowObserver::new(
            Arc::new(UiMailbox::with_waker(|_| true)),
            move || Duration::from_millis(clock.load(Ordering::Acquire) as u64),
            true,
            move |cue| cue_tx.send(cue).unwrap(),
        );
        let record = |end: EngineStatus| {
            observer.on_status_changed(RECORDING);
            assert_eq!(
                cue_rx.try_iter().count(),
                0,
                "no sound before the first audio"
            );
            observer.on_audio_level(LEVEL);
            now_ms.fetch_add(1000, Ordering::AcqRel);
            observer.on_status_changed(end);
            now_ms.fetch_add(1000, Ordering::AcqRel);
            cue_rx.try_iter().collect::<Vec<_>>()
        };

        let both = [RecordingCue::Start, RecordingCue::Stop];
        assert_eq!(record(EngineStatus::Transcribing), both, "a release");
        assert_eq!(record(EngineStatus::Ready), both, "a cancel");
        observer.set_sounds_enabled(false);
        assert_eq!(record(EngineStatus::Transcribing), []);
        observer.set_sounds_enabled(true);
        assert_eq!(record(EngineStatus::Transcribing), both);
    }

    #[test]
    fn setting_the_sounds_switch_does_not_wait_for_the_observer_thread() {
        let (asked_tx, asked_rx) = mpsc::channel();
        let (go_on_tx, go_on_rx) = mpsc::channel::<()>();
        let go_on_rx = Mutex::new(go_on_rx);
        let observer = Arc::new(WindowObserver::new(
            Arc::new(UiMailbox::with_waker(|_| true)),
            || Duration::ZERO,
            true,
            move |_| {
                asked_tx.send(()).unwrap();
                let _ = go_on_rx.lock().unwrap().recv();
            },
        ));
        let engine_side = Arc::clone(&observer);
        let engine_side = thread::spawn(move || {
            engine_side.on_status_changed(RECORDING);
            engine_side.on_audio_level(LEVEL);
        });
        asked_rx.recv().unwrap();

        // The observer thread stands still in the middle of a cue.
        let (set_tx, set_rx) = mpsc::channel();
        thread::spawn(move || {
            observer.set_sounds_enabled(false);
            set_tx.send(()).unwrap();
        });
        let set = set_rx.recv_timeout(Duration::from_secs(2));
        drop(go_on_tx);
        engine_side.join().unwrap();
        assert_eq!(set, Ok(()), "the window thread waits for the observer");
    }

    #[test]
    fn host_signals_preserve_menu_trigger_dedup_timers_and_separate_non_menu_drains() {
        let signals = HostSignals::default();
        let kb_trigger = TrayMenuTrigger {
            ask: TrayAsk::Menu,
            source: TrayTriggerSource::Keyboard,
            anchor: Some((-100, 900)),
        };

        signals.mark_observer_wake();
        signals.mark_taskbar_created();
        signals.mark_open_menu(kb_trigger);
        signals.mark_timer(7);
        signals.mark_timer(7);
        signals.mark_timer(9);
        signals.mark_show_existing();

        assert!(signals.has_pending(false));
        assert!(signals.has_pending(true));

        // Draining without menu takes everything else and leaves open_menu + trigger intact.
        let non_menu = signals.take_all(false);
        assert!(non_menu.observer_wake);
        assert!(non_menu.taskbar_created);
        assert!(non_menu.show_existing);
        assert!(!non_menu.open_menu);
        assert_eq!(non_menu.menu_trigger, None);
        assert_eq!(non_menu.fired_timers, vec![7, 9]);

        assert!(!signals.has_pending(false));
        assert!(signals.has_pending(true));

        // Draining with menu returns the preserved keyboard trigger.
        let menu = signals.take_all(true);
        assert!(menu.open_menu);
        assert_eq!(menu.menu_trigger, Some(kb_trigger));
        assert!(!signals.has_pending(true));
    }

    // Failure mode: the updater downloads or closes Onset while a dictation is worked on.
    #[test]
    fn a_dictation_counts_from_the_key_press_to_the_delivery() {
        let observer = silent_observer(&Arc::new(UiMailbox::with_waker(|_| true)));
        let dictating = observer.dictating();
        for (status, expected) in [
            (EngineStatus::Ready, false),
            (RECORDING, true),
            (EngineStatus::Transcribing, true),
            (EngineStatus::Polishing, true),
            (EngineStatus::Delivering, true),
            (EngineStatus::LoadingModel(ModelId::new("m")), false),
            (EngineStatus::Ready, false),
        ] {
            observer.on_status_changed(status.clone());
            assert_eq!(dictating.load(Ordering::Acquire), expected, "{status:?}");
        }
    }
}
