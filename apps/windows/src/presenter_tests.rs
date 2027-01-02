use super::*;
use crate::tray_model::{TrayCommand, TrayMenuItem};
use inflect_core::{
    AppContext, HistoryId, HistoryStatus, ModeId, ModelId, NotPastedReason, Settings, Timings,
};

fn sample_entry(app: Option<AppContext>) -> HistoryEntry {
    HistoryEntry {
        id: HistoryId::new("h1"),
        created_at: 1_000,
        raw_text: "hello".to_owned(),
        final_text: "Hello.".to_owned(),
        mode: ModeId::clean(),
        model: ModelId::new("cohere"),
        app,
        audio_ms: 900,
        timings: Timings::default(),
        status: HistoryStatus::Delivered,
        sensitive: false,
        blocked_by: None,
        style: None,
        rewrite: None,
        made: None,
    }
}

fn timer_set_id(effects: &PresenterEffects, want: AppTimer) -> TimerId {
    effects
        .timers
        .iter()
        .find_map(|action| match action {
            TimerAction::Set { id, kind, .. } if *kind == want => Some(*id),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected timer {want:?} to be set in {:?}", effects.timers))
}

fn timer_set_delay(effects: &PresenterEffects, want: AppTimer) -> Duration {
    effects
        .timers
        .iter()
        .find_map(|action| match action {
            TimerAction::Set { kind, delay, .. } if *kind == want => Some(*delay),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected timer {want:?} to be set in {:?}", effects.timers))
}

fn bar_without_model() -> BarState {
    BarState::NoModel("No speech model selected".to_owned())
}

fn editable(p: &AppPresenter) -> bool {
    p.host_state(&Settings::default(), false, UpdateState::Idle)
        .editable
}

pub(super) fn ready_presenter() -> AppPresenter {
    let mut p = AppPresenter::default();
    let ready = p.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    assert_eq!(ready.bar, BarAction::Unchanged);
    assert_eq!(p.tray_snapshot().status_label, "Starting…");

    let arm = p.handle(AppEvent::HotkeyArmSucceeded, Duration::from_millis(1));
    assert_eq!(arm.bar, BarAction::Unchanged);
    assert!(p.hotkey_armed);
    // Still "Starting…" until the initial status from engine.start() arrives.
    assert_eq!(p.tray_snapshot().status_label, "Starting…");

    let status = p.handle(
        AppEvent::StatusChanged(EngineStatus::Ready),
        Duration::from_millis(2),
    );
    assert_eq!(status.bar, BarAction::Unchanged);
    assert!(p.visible_bar().is_none());
    assert!(p.active_timer_ids().is_empty());
    assert_eq!(p.tray_snapshot().status_label, "Ready");
    p
}

// Failure modes covered:
// 1. Fast (<150 ms) dictation flashes Working before Inserted, or trailing Ready hides Inserted early.
// 2. Slow (>150 ms) dictation fails to show Working(Transcribing -> Rewriting -> Inserting/Copying).
// 3. Clipboard fallback during Delivering (Deliver error followed by DictationFinished) wrongly
//    shows Inserted instead of Copied.
// 4. Secure field or blank app name leaks into "Added to <app>" instead of "Text inserted".
// 5. Cancelling during Recording or before the 150 ms processing delay leaves the bar stuck open
//    or lets a stale ProcessingDelay timer re-open Working after Idle.
// 6. Double-tap upgrade (Hold -> HandsFree) resets elapsed seconds or wipes waveform levels.
// 7. Audio levels delivered faster than 30 Hz reach the bar more than 30 times per second, or
//    stale post-release levels mutate the bar while Transcribing.
// 8. Startup failures (NoModel, Microphone denied, shortcut hook refused, engine init failure)
//    stay hidden or fail to persist in the tray tooltip after the bar auto-dismisses.
// 9. A stale Dismiss timer from an earlier completion hides a newly started recording or newer error.
// 10. Pause leaves the bar open or timers running; Resume fails to restore hotkey/status.
// 11. 30 Hz audio levels or 2 Hz recording ticks rebuild the tray snapshot.
// 12. ActionError during a live recording wipes the recording bar or cancels its tick timer
//     instead of showing in the tray status line.
// 13. Dictation errors vanish from the tray after the 4 s bar notice instead of staying visible
//     until the next recording starts or a dictation finishes.
// 14. A non-delivery error (such as a history write I/O error) during Delivering turns a
//     successful paste into "Copied" or gets wiped by DictationFinished.
// 15. Tray advertises "Ready" before shortcut arming resolves and initial status arrives.
// 16. A failed SetTimer leaves a phantom timer ID, fails to fire one-shots immediately, or loops.
// 17. Bar creation/draw failures hide recording stop control or fail to clear on recovery.
// 18. A second launch request wipes an active recording instead of showing a Hint/status when idle.
// 19. A failed shortcut arm is never retried, retries past the 2s/5s/15s schedule, or leaves a
//     timer armed after succeeding, pausing, or giving up.
// 20. The sign-in item keeps a state from start-up instead of the one read as the menu opens,
//     disturbs the bar or the tray status, or a failed change of it shows no notice.
// 21. A dictation History saved without pasting it, or one that was delivered, does not ask for
//     a fresh list of recent dictations, so the menu can open without it; a saved one disturbs
//     the bar or the tray; or other events ask for reads of History for nothing.

#[test]
fn fast_dictation_skips_working_flash_and_survives_trailing_ready_until_dismiss() {
    let mut p = ready_presenter();

    let rec = p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(100),
    );
    let tick_id = timer_set_id(&rec, AppTimer::RecordingTick);
    assert!(matches!(
        rec.bar,
        BarAction::Show(BarState::Recording {
            trigger: RecordingTrigger::Hold,
            seconds: 0,
            ..
        })
    ));
    assert!(rec.tray_changed);
    assert_eq!(p.tray_snapshot().status_label, "Listening");
    assert!(p.tray_snapshot().menu.contains(&TrayMenuItem::Action {
        command: TrayCommand::StopDictation,
        label: "Stop dictation",
        enabled: true,
    }));

    // Release at 600ms -> arms 150ms ProcessingDelay without hiding or flashing Working yet.
    let trans = p.handle(
        AppEvent::StatusChanged(EngineStatus::Transcribing),
        Duration::from_millis(600),
    );
    let proc_id = timer_set_id(&trans, AppTimer::ProcessingDelay);
    assert_eq!(trans.bar, BarAction::Unchanged);
    assert!(trans.timers.contains(&TimerAction::Cancel(tick_id)));

    let pol = p.handle(
        AppEvent::StatusChanged(EngineStatus::Polishing),
        Duration::from_millis(610),
    );
    assert_eq!(pol.bar, BarAction::Unchanged);

    let del = p.handle(
        AppEvent::StatusChanged(EngineStatus::Delivering),
        Duration::from_millis(620),
    );
    assert_eq!(del.bar, BarAction::Unchanged);

    // Finished at 640ms (40ms after release, well under 150ms) -> straight to Inserted.
    let done = p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(Some(AppContext {
            bundle_id: None,
            app_name: "Notepad".to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        })))),
        Duration::from_millis(640),
    );
    let dismiss_id = timer_set_id(&done, AppTimer::Dismiss);
    assert_eq!(
        done.bar,
        BarAction::Show(BarState::Inserted(Some("Notepad".to_owned())))
    );
    assert!(done.timers.contains(&TimerAction::Cancel(proc_id)));
    assert_eq!(p.tray_snapshot().status_label, "Added to Notepad");

    // Engine immediately emits Ready after DictationFinished -> MUST NOT hide confirmation.
    let ready = p.handle(
        AppEvent::StatusChanged(EngineStatus::Ready),
        Duration::from_millis(642),
    );
    assert_eq!(ready.bar, BarAction::Unchanged);
    assert_eq!(
        p.visible_bar(),
        Some(&BarState::Inserted(Some("Notepad".to_owned())))
    );

    // Stale ProcessingDelay firing after completion must be ignored.
    let stale_proc = p.handle(AppEvent::TimerFired(proc_id), Duration::from_millis(750));
    assert_eq!(stale_proc.bar, BarAction::Unchanged);

    // Dismiss hides cleanly.
    let dismiss = p.handle(
        AppEvent::TimerFired(dismiss_id),
        Duration::from_millis(1540),
    );
    assert_eq!(dismiss.bar, BarAction::Hide);
    assert!(p.visible_bar().is_none());
    assert!(p.active_timer_ids().is_empty());
    assert_eq!(p.tray_snapshot().status_label, "Ready");
}

#[test]
fn slow_dictation_shows_working_stages_and_respects_copy_only_setting() {
    let mut p = AppPresenter::default();
    p.handle(
        AppEvent::EngineReady {
            paste_at_cursor: false,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    p.handle(AppEvent::HotkeyArmSucceeded, Duration::ZERO);
    p.handle(AppEvent::StatusChanged(EngineStatus::Ready), Duration::ZERO);

    p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(100),
    );
    let trans = p.handle(
        AppEvent::StatusChanged(EngineStatus::Transcribing),
        Duration::from_millis(200),
    );
    let proc_id = timer_set_id(&trans, AppTimer::ProcessingDelay);

    let show_work = p.handle(AppEvent::TimerFired(proc_id), Duration::from_millis(350));
    assert_eq!(
        show_work.bar,
        BarAction::Show(BarState::Working(Stage::Transcribing))
    );

    let pol = p.handle(
        AppEvent::StatusChanged(EngineStatus::Polishing),
        Duration::from_millis(400),
    );
    assert_eq!(
        pol.bar,
        BarAction::Show(BarState::Working(Stage::Rewriting))
    );

    let del = p.handle(
        AppEvent::StatusChanged(EngineStatus::Delivering),
        Duration::from_millis(450),
    );
    assert_eq!(del.bar, BarAction::Show(BarState::Working(Stage::Copying)));

    let done = p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(None))),
        Duration::from_millis(500),
    );
    assert_eq!(done.bar, BarAction::Show(BarState::Copied));
}

#[test]
fn clipboard_fallback_during_delivering_shows_copied_and_secure_field_hides_app_name() {
    let mut p = ready_presenter();
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(10),
    );
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Delivering),
        Duration::from_millis(200),
    );
    let err = p.handle(
        AppEvent::EngineError(InflectError::Deliver(
            "paste unavailable; text left on clipboard".to_owned(),
        )),
        Duration::from_millis(220),
    );
    assert!(matches!(err.bar, BarAction::Show(BarState::Error(_))));

    let done = p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(Some(AppContext {
            bundle_id: None,
            app_name: "Task Manager".to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        })))),
        Duration::from_millis(221),
    );
    assert_eq!(done.bar, BarAction::Show(BarState::Copied));
    // Fallback completion clears last_error once confirmation dismisses.
    let dismiss_id = timer_set_id(&done, AppTimer::Dismiss);
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Ready),
        Duration::from_millis(222),
    );
    p.handle(
        AppEvent::TimerFired(dismiss_id),
        Duration::from_millis(1200),
    );
    assert_eq!(p.tray_snapshot().status_label, "Ready");

    assert_eq!(
        destination_name(&sample_entry(Some(AppContext {
            bundle_id: None,
            app_name: "1Password".to_owned(),
            window_title: None,
            is_secure_field: true,
            secret: None,
            page: None,
        }))),
        None
    );
    assert_eq!(
        destination_name(&sample_entry(Some(AppContext {
            bundle_id: None,
            app_name: "   ".to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        }))),
        None
    );
}

#[test]
fn cancel_before_processing_delay_hides_immediately_and_blocks_stale_timer() {
    let mut p = ready_presenter();
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(100),
    );
    let trans = p.handle(
        AppEvent::StatusChanged(EngineStatus::Transcribing),
        Duration::from_millis(500),
    );
    let proc_id = timer_set_id(&trans, AppTimer::ProcessingDelay);

    let cancelled = p.handle(
        AppEvent::StatusChanged(EngineStatus::Ready),
        Duration::from_millis(530),
    );
    assert_eq!(cancelled.bar, BarAction::Hide);
    assert!(cancelled.timers.contains(&TimerAction::Cancel(proc_id)));
    assert!(p.visible_bar().is_none());
    assert!(p.active_timer_ids().is_empty());

    let late = p.handle(AppEvent::TimerFired(proc_id), Duration::from_millis(700));
    assert_eq!(late.bar, BarAction::Unchanged);
    assert!(p.visible_bar().is_none());
}

#[test]
fn hold_to_handsfree_preserves_levels_and_clock_and_skips_tray_rebuilds_on_levels_and_ticks() {
    let mut p = ready_presenter();
    let rec = p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::ZERO,
    );
    let tick_id = timer_set_id(&rec, AppTimer::RecordingTick);
    let rebuilds_before_levels = p.tray_rebuilds;

    let mut shows = 0usize;
    let mut tray_updates = 0usize;
    for step in 0..100u64 {
        let eff = p.handle(
            AppEvent::AudioLevel { rms: 0.15 },
            Duration::from_millis(step * 10),
        );
        if matches!(eff.bar, BarAction::Show(BarState::Recording { .. })) {
            shows += 1;
        }
        if eff.tray_changed {
            tray_updates += 1;
        }
    }
    assert!(
        shows > 0 && shows <= 30,
        "expected 1..=30 shows, got {shows}"
    );
    assert_eq!(
        tray_updates, 0,
        "live level ticks must never trigger tray tooltip updates"
    );
    assert_eq!(
        p.tray_rebuilds, rebuilds_before_levels,
        "AudioLevel must not rebuild the tray snapshot"
    );

    let tick = p.handle(AppEvent::TimerFired(tick_id), Duration::from_millis(1000));
    assert!(matches!(
        tick.bar,
        BarAction::Show(BarState::Recording {
            trigger: RecordingTrigger::Hold,
            seconds: 1,
            ..
        })
    ));
    assert!(!tick.tray_changed);
    assert_eq!(
        p.tray_rebuilds, rebuilds_before_levels,
        "live RecordingTick must not rebuild the tray snapshot"
    );

    let upgrade = p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::HandsFree,
        }),
        Duration::from_millis(1100),
    );
    match upgrade.bar {
        BarAction::Show(BarState::Recording {
            trigger,
            seconds,
            levels,
            mode,
        }) => {
            assert_eq!(trigger, RecordingTrigger::HandsFree);
            assert_eq!(mode, "Clean");
            assert_eq!(seconds, 1);
            assert_ne!(levels, Levels::default(), "levels must be preserved");
        }
        other => panic!("expected Recording upgrade, got {other:?}"),
    }

    p.handle(
        AppEvent::StatusChanged(EngineStatus::Transcribing),
        Duration::from_millis(1200),
    );
    let stale = p.handle(
        AppEvent::AudioLevel { rms: 0.5 },
        Duration::from_millis(1260),
    );
    assert_eq!(stale.bar, BarAction::Unchanged);
}

#[test]
fn startup_problems_show_in_bar_temporarily_and_persist_in_tray_tooltip() {
    let mut no_model = AppPresenter::default();
    assert_eq!(no_model.tray_snapshot().tooltip, "Onset · Starting…");
    no_model.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    assert_eq!(no_model.tray_snapshot().tooltip, "Onset · Starting…");

    // Status arrives before arm result: tooltip still says Starting… until arm resolves.
    let status = no_model.handle(
        AppEvent::StatusChanged(EngineStatus::NoModel),
        Duration::from_millis(1),
    );
    // The first-run question or its reminder says it. The bar answers a key press.
    assert_eq!(status.bar, BarAction::Unchanged);
    assert_eq!(no_model.tray_snapshot().tooltip, "Onset · Starting…");

    let armed = no_model.handle(AppEvent::HotkeyArmSucceeded, Duration::from_millis(5));
    assert_eq!(armed.bar, BarAction::Unchanged);
    assert_eq!(no_model.tray_snapshot().tooltip, "Onset · No speech model");
    let pressed = no_model.handle(
        AppEvent::EngineError(InflectError::NoModel),
        Duration::from_millis(6),
    );
    let dismiss_id = timer_set_id(&pressed, AppTimer::Dismiss);
    assert_eq!(pressed.bar, BarAction::Show(bar_without_model()));

    let hide = no_model.handle(AppEvent::TimerFired(dismiss_id), NOTICE_DURATION);
    assert_eq!(hide.bar, BarAction::Hide);
    assert!(no_model.active_timer_ids().is_empty());
    assert_eq!(no_model.tray_snapshot().tooltip, "Onset · No speech model");

    let mut mic = AppPresenter::default();
    mic.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    mic.handle(AppEvent::HotkeyArmSucceeded, Duration::from_millis(1));
    let start = mic.handle(
        AppEvent::StatusChanged(EngineStatus::NeedsPermission(PermissionKind::Microphone)),
        Duration::from_millis(2),
    );
    assert_eq!(
        start.bar,
        BarAction::Show(BarState::Permission(PermissionKind::Microphone))
    );
    assert_eq!(
        mic.tray_snapshot().tooltip,
        "Onset · Microphone access is off"
    );

    let mut hook = AppPresenter::default();
    hook.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    let fail = hook.handle(
        AppEvent::HotkeyArmFailed("SetWindowsHookExW failed (code 5). Try restarting.".to_owned()),
        Duration::from_millis(10),
    );
    assert_eq!(
        fail.bar,
        BarAction::Show(BarState::Error(
            "SetWindowsHookExW failed (code 5). Try restarting.".to_owned()
        ))
    );
    assert_eq!(
        hook.tray_snapshot().tooltip,
        "Onset · Shortcut unavailable: SetWindowsHookExW failed (code 5)"
    );
    assert!(!hook.is_listening());

    let mut fatal = AppPresenter::default();
    let err = fatal.handle(
        AppEvent::StartupError("APPDATA environment variable is not set".to_owned()),
        Duration::ZERO,
    );
    assert!(matches!(err.bar, BarAction::Show(BarState::Error(_))));
    assert!(!fatal.engine_available);
    assert_eq!(
        fatal.tray_snapshot().tooltip,
        "Onset · Error: APPDATA environment variable is not set"
    );
}

#[test]
fn stale_dismiss_timer_cannot_hide_newer_error_or_recording_and_pause_cleans_up() {
    let mut p = ready_presenter();
    let done = p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(None))),
        Duration::from_millis(100),
    );
    let old_dismiss = timer_set_id(&done, AppTimer::Dismiss);

    let err = p.handle(
        AppEvent::ActionError("Could not open log folder".to_owned()),
        Duration::from_millis(950),
    );
    let new_dismiss = timer_set_id(&err, AppTimer::Dismiss);
    assert_ne!(old_dismiss, new_dismiss);
    assert!(err.timers.contains(&TimerAction::Cancel(old_dismiss)));

    // Stale Dismiss ID from earlier completion must NOT hide the newer Error.
    let early = p.handle(
        AppEvent::TimerFired(old_dismiss),
        Duration::from_millis(1000),
    );
    assert_eq!(early.bar, BarAction::Unchanged);
    assert!(matches!(p.visible_bar(), Some(BarState::Error(_))));

    // Starting a recording cancels the newer Dismiss too.
    let rec = p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(2000),
    );
    let tick_id = timer_set_id(&rec, AppTimer::RecordingTick);
    assert!(rec.timers.contains(&TimerAction::Cancel(new_dismiss)));

    let stale_during_rec = p.handle(
        AppEvent::TimerFired(new_dismiss),
        Duration::from_millis(5000),
    );
    assert_eq!(stale_during_rec.bar, BarAction::Unchanged);
    assert!(matches!(p.visible_bar(), Some(BarState::Recording { .. })));

    // Pause hides the active recording, cancels all timers, and switches tray to Paused.
    let paused = p.handle(AppEvent::Paused, Duration::from_millis(5100));
    assert_eq!(paused.bar, BarAction::Hide);
    assert!(paused.timers.contains(&TimerAction::Cancel(tick_id)));
    assert!(p.active_timer_ids().is_empty());
    assert!(p.paused);
    assert!(!p.is_listening());
    assert_eq!(p.tray_snapshot().status_label, "Paused");

    let resumed = p.handle(
        AppEvent::Resumed {
            status: EngineStatus::Ready,
            paste_at_cursor: true,
        },
        Duration::from_millis(6000),
    );
    assert_eq!(resumed.bar, BarAction::Unchanged);
    assert!(!p.paused);
    assert!(p.hotkey_armed);
    assert_eq!(p.tray_snapshot().status_label, "Ready");
}

#[test]
fn action_error_during_recording_keeps_bar_and_timers_intact_and_shows_in_tray() {
    let mut p = ready_presenter();
    let rec = p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::HandsFree,
        }),
        Duration::from_millis(100),
    );
    let tick_id = timer_set_id(&rec, AppTimer::RecordingTick);

    let err = p.handle(
        AppEvent::ActionError("Could not open log folder".to_owned()),
        Duration::from_millis(250),
    );
    assert_eq!(err.bar, BarAction::Unchanged);
    assert!(err.timers.is_empty(), "must not cancel recording tick");
    assert!(matches!(
        p.visible_bar(),
        Some(BarState::Recording {
            trigger: RecordingTrigger::HandsFree,
            ..
        })
    ));
    assert_eq!(p.active_timer_ids(), vec![tick_id]);
    assert!(err.tray_changed);
    assert_eq!(
        p.tray_snapshot().status_label,
        "Error: Could not open log folder"
    );
    assert_eq!(
        p.tray_snapshot().tooltip,
        "Onset · Error: Could not open log folder"
    );

    // Subsequent audio levels still update the recording bar cleanly.
    let lvl = p.handle(
        AppEvent::AudioLevel { rms: 0.4 },
        Duration::from_millis(300),
    );
    assert!(matches!(
        lvl.bar,
        BarAction::Show(BarState::Recording { .. })
    ));
}

#[test]
fn dictation_error_persists_in_tray_after_bar_dismiss_until_next_recording_or_completion() {
    let mut p = ready_presenter();
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(10),
    );
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Transcribing),
        Duration::from_millis(100),
    );
    let err = p.handle(
        AppEvent::EngineError(InflectError::Stt("STT helper timed out".to_owned())),
        Duration::from_millis(200),
    );
    let dismiss_id = timer_set_id(&err, AppTimer::Dismiss);
    assert_eq!(
        err.bar,
        BarAction::Show(BarState::Error("STT helper timed out".to_owned()))
    );
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Ready),
        Duration::from_millis(205),
    );

    // Bar hides after 4 s, but the error remains in tray status and tooltip.
    let hide = p.handle(
        AppEvent::TimerFired(dismiss_id),
        Duration::from_millis(4200),
    );
    assert_eq!(hide.bar, BarAction::Hide);
    assert!(p.visible_bar().is_none());
    assert_eq!(
        p.tray_snapshot().status_label,
        "Error: STT helper timed out"
    );
    assert_eq!(
        p.tray_snapshot().tooltip,
        "Onset · Error: STT helper timed out"
    );

    // Next recording clears the error.
    let rec = p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(5000),
    );
    assert!(rec.tray_changed);
    assert_eq!(p.tray_snapshot().status_label, "Listening");
}

/// A presenter whose dictation is being delivered.
fn delivering() -> AppPresenter {
    let mut p = ready_presenter();
    let trigger = RecordingTrigger::Hold;
    for status in [
        EngineStatus::Recording { trigger },
        EngineStatus::Delivering,
    ] {
        p.handle(AppEvent::StatusChanged(status), Duration::from_millis(10));
    }
    p
}

// Failure mode: "Added to Notepad" gives way at once to an error about History.
#[test]
fn a_history_that_cannot_be_written_leaves_the_confirmation_on_the_bar() {
    let mut p = delivering();
    let at = Duration::from_millis(220);
    p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(None))),
        at,
    );
    let failed = InflectError::Io("history rename denied".to_owned());
    let effects = p.handle(AppEvent::EngineError(failed), at);
    assert_eq!(effects.bar, BarAction::Unchanged);
    assert_eq!(p.visible_bar(), Some(&BarState::Inserted(None)));
    let dismiss = p.active_timer_ids()[0];
    p.handle(AppEvent::TimerFired(dismiss), Duration::from_secs(2));
    assert_eq!(
        p.tray_snapshot().status_label,
        "Error: history rename denied"
    );
}

// Failure modes: a learned word takes the place of a dictation or a message on the bar, is never
// told, or offers no way back.
#[test]
fn a_learned_word_waits_for_the_bar_to_be_free() {
    let word = |term: &str| LearnedWord {
        entry_id: inflect_core::VocabId::new(term),
        term: term.to_owned(),
        heard: "Katelyn".to_owned(),
        created: true,
    };
    let at = Duration::from_millis(220);
    let mut p = delivering();
    let early = p.handle(AppEvent::WordLearned(word("Kaitlyn")), at);
    assert_eq!(early.bar, BarAction::Unchanged, "a dictation is under way");

    let done = p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(None))),
        at,
    );
    p.handle(AppEvent::StatusChanged(EngineStatus::Ready), at);
    assert!(matches!(p.visible_bar(), Some(BarState::Inserted(_))));
    p.handle(AppEvent::WordLearned(word("Jonas")), at);

    let free = p.handle(
        AppEvent::TimerFired(timer_set_id(&done, AppTimer::Dismiss)),
        at,
    );
    let first = BarState::Learned(word("Kaitlyn"));
    assert_eq!(first.button(), Some(crate::BarButton::Undo));
    assert_eq!(free.bar, BarAction::Show(first));
    assert_eq!(timer_set_delay(&free, AppTimer::Dismiss), NOTICE_DURATION);

    let undone = p.handle(AppEvent::NoticeAnswered, at);
    assert_eq!(
        undone.bar,
        BarAction::Show(BarState::Learned(word("Jonas")))
    );
    let closed = p.handle(AppEvent::NoticeAnswered, at);
    assert_eq!(closed.bar, BarAction::Hide);
}

// Failure modes: words that were not pasted, with History off, are gone without a word; or they
// stay in memory once the bar no longer offers them.
#[test]
fn words_that_nothing_else_holds_are_offered_on_the_bar() {
    let entry = |reason| {
        Box::new(HistoryEntry {
            status: HistoryStatus::NotPasted(reason),
            ..sample_entry(None)
        })
    };
    let at = Duration::from_millis(220);
    for (reason, line) in [
        (NotPastedReason::DeliveryFailed, "Not pasted"),
        (NotPastedReason::SecureField, "Password field"),
    ] {
        let mut p = delivering();
        let failed = InflectError::Deliver("clipboard is busy".to_owned());
        p.handle(AppEvent::EngineError(failed), at);
        p.handle(AppEvent::StatusChanged(EngineStatus::Ready), at);
        let shown = p.handle(AppEvent::DictationUnsaved(entry(reason)), at);
        let bar = BarState::NotPasted(line.to_owned());
        assert_eq!(bar.button(), Some(crate::BarButton::CopyWords));
        assert_eq!(shown.bar, BarAction::Show(bar));
        assert_eq!(
            timer_set_delay(&shown, AppTimer::Dismiss),
            NOT_PASTED_DURATION
        );
        assert_eq!(p.unsaved().unwrap().final_text, "Hello.");
        let copied = p.handle(AppEvent::UnsavedCopied, at);
        assert_eq!(copied.bar, BarAction::Show(BarState::Copied));
        assert_eq!(p.unsaved(), None);
    }

    // The next dictation has started: its bar stays.
    let mut p = delivering();
    let late = p.handle(
        AppEvent::DictationUnsaved(entry(NotPastedReason::DeliveryFailed)),
        at,
    );
    assert_eq!(late.bar, BarAction::Unchanged);
}

#[test]
fn history_write_error_during_delivering_keeps_inserted_bar_and_preserves_tray_warning() {
    let mut p = ready_presenter();
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(10),
    );
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Delivering),
        Duration::from_millis(200),
    );

    // History I/O failure happens right before DictationFinished after paste succeeded.
    let hist_err = p.handle(
        AppEvent::EngineError(InflectError::Io("history rename denied".to_owned())),
        Duration::from_millis(220),
    );
    assert_eq!(hist_err.bar, BarAction::Unchanged);

    let done = p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(Some(AppContext {
            bundle_id: None,
            app_name: "Notepad".to_owned(),
            window_title: None,
            is_secure_field: false,
            secret: None,
            page: None,
        })))),
        Duration::from_millis(221),
    );
    let dismiss_id = timer_set_id(&done, AppTimer::Dismiss);
    assert_eq!(
        done.bar,
        BarAction::Show(BarState::Inserted(Some("Notepad".to_owned()))),
        "history I/O failure must not turn a successful paste into Copied"
    );

    p.handle(
        AppEvent::StatusChanged(EngineStatus::Ready),
        Duration::from_millis(222),
    );
    // After the 900 ms confirmation hides, the history error remains visible in the tray.
    p.handle(
        AppEvent::TimerFired(dismiss_id),
        Duration::from_millis(1200),
    );
    assert_eq!(
        p.tray_snapshot().status_label,
        "Error: history rename denied"
    );
    assert_eq!(
        p.tray_snapshot().tooltip,
        "Onset · Error: history rename denied"
    );
}

#[test]
fn failed_set_timer_fires_one_shots_immediately_and_clears_tick_without_phantom_ids() {
    let mut p = ready_presenter();

    // Failed RecordingTick clears its ID with no retry loop.
    let rec = p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }),
        Duration::from_millis(10),
    );
    let tick_id = timer_set_id(&rec, AppTimer::RecordingTick);
    let tick_fail = p.handle(
        AppEvent::TimerSetupFailed(tick_id),
        Duration::from_millis(10),
    );
    assert_eq!(tick_fail.bar, BarAction::Unchanged);
    assert!(tick_fail.timers.is_empty());
    assert!(p.active_timer_ids().is_empty());

    // Failed ProcessingDelay immediately transitions to Working without emitting a new SetTimer.
    let trans = p.handle(
        AppEvent::StatusChanged(EngineStatus::Transcribing),
        Duration::from_millis(100),
    );
    let proc_id = timer_set_id(&trans, AppTimer::ProcessingDelay);
    let proc_fail = p.handle(
        AppEvent::TimerSetupFailed(proc_id),
        Duration::from_millis(100),
    );
    assert_eq!(
        proc_fail.bar,
        BarAction::Show(BarState::Working(Stage::Transcribing))
    );
    assert!(proc_fail.timers.is_empty());
    assert!(p.active_timer_ids().is_empty());

    // Failed Dismiss immediately hides the confirmation instead of leaving it stuck forever.
    let done = p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(None))),
        Duration::from_millis(200),
    );
    let dismiss_id = timer_set_id(&done, AppTimer::Dismiss);
    let dismiss_fail = p.handle(
        AppEvent::TimerSetupFailed(dismiss_id),
        Duration::from_millis(200),
    );
    assert_eq!(dismiss_fail.bar, BarAction::Hide);
    assert!(dismiss_fail.timers.is_empty());
    assert!(p.visible_bar().is_none());
    assert!(p.active_timer_ids().is_empty());
}

#[test]
fn bar_failure_exposes_degraded_tray_status_and_clears_on_recovery() {
    let mut p = ready_presenter();
    let fail = p.handle(
        AppEvent::BarFailed("UpdateLayeredWindow failed".to_owned()),
        Duration::from_millis(10),
    );
    assert_eq!(fail.bar, BarAction::Unchanged);
    assert!(fail.tray_changed);
    assert_eq!(
        p.tray_snapshot().status_label,
        "Bar unavailable: UpdateLayeredWindow failed"
    );

    // Recording still shows Stop dictation and keeps degraded notice in tray.
    p.handle(
        AppEvent::StatusChanged(EngineStatus::Recording {
            trigger: RecordingTrigger::HandsFree,
        }),
        Duration::from_millis(20),
    );
    assert_eq!(
        p.tray_snapshot().status_label,
        "Listening (bar unavailable)"
    );
    assert!(p.tray_snapshot().menu.contains(&TrayMenuItem::Action {
        command: TrayCommand::StopDictation,
        label: "Stop dictation",
        enabled: true,
    }));

    let recovered = p.handle(AppEvent::BarRecovered, Duration::from_millis(30));
    assert!(recovered.tray_changed);
    assert_eq!(p.tray_snapshot().status_label, "Listening");
}

#[test]
fn failed_hotkey_arm_retries_at_2s_5s_15s_then_stops_with_zero_idle_timers() {
    let mut p = AppPresenter::default();
    p.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );

    // Initial failure schedules 2 s retry.
    let f0 = p.handle(
        AppEvent::HotkeyArmFailed("hook failed".to_owned()),
        Duration::ZERO,
    );
    let r1 = timer_set_id(&f0, AppTimer::HotkeyRetry);
    assert_eq!(
        timer_set_delay(&f0, AppTimer::HotkeyRetry),
        Duration::from_secs(2)
    );
    let d0 = timer_set_id(&f0, AppTimer::Dismiss);
    p.handle(AppEvent::TimerFired(d0), NOTICE_DURATION);

    // Retry 1 fires -> asks host to retry; failure schedules 5 s retry without re-flashing bar.
    let fire1 = p.handle(AppEvent::TimerFired(r1), Duration::from_secs(2));
    assert!(fire1.retry_hotkey_arm);
    assert!(fire1.timers.contains(&TimerAction::Cancel(r1)));
    let f1 = p.handle(
        AppEvent::HotkeyArmRetryFailed("hook failed".to_owned()),
        Duration::from_secs(2),
    );
    assert_eq!(f1.bar, BarAction::Unchanged);
    let r2 = timer_set_id(&f1, AppTimer::HotkeyRetry);
    assert_eq!(
        timer_set_delay(&f1, AppTimer::HotkeyRetry),
        Duration::from_secs(5)
    );

    // Retry 2 fires -> failure schedules 15 s retry.
    let fire2 = p.handle(AppEvent::TimerFired(r2), Duration::from_secs(7));
    assert!(fire2.retry_hotkey_arm);
    let f2 = p.handle(
        AppEvent::HotkeyArmRetryFailed("hook failed".to_owned()),
        Duration::from_secs(7),
    );
    let r3 = timer_set_id(&f2, AppTimer::HotkeyRetry);
    assert_eq!(
        timer_set_delay(&f2, AppTimer::HotkeyRetry),
        Duration::from_secs(15)
    );

    // Retry 3 fires -> failure stops retrying and leaves zero active timers.
    let fire3 = p.handle(AppEvent::TimerFired(r3), Duration::from_secs(22));
    assert!(fire3.retry_hotkey_arm);
    let f3 = p.handle(
        AppEvent::HotkeyArmRetryFailed("hook failed".to_owned()),
        Duration::from_secs(22),
    );
    assert!(f3.timers.is_empty());
    assert!(p.active_timer_ids().is_empty());

    // Succeeding on an earlier retry cancels the retry sequence and leaves zero timers.
    let mut p2 = AppPresenter::default();
    p2.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    let fail = p2.handle(
        AppEvent::HotkeyArmFailed("hook busy".to_owned()),
        Duration::ZERO,
    );
    let retry_id = timer_set_id(&fail, AppTimer::HotkeyRetry);
    let dismiss_id = timer_set_id(&fail, AppTimer::Dismiss);
    p2.handle(AppEvent::TimerFired(dismiss_id), NOTICE_DURATION);
    let ok = p2.handle(AppEvent::HotkeyArmSucceeded, Duration::from_secs(1));
    assert!(ok.timers.contains(&TimerAction::Cancel(retry_id)));
    assert!(p2.active_timer_ids().is_empty());
}

// Failure mode: Windows refuses the retry timer once and every remaining retry is thrown away.
// The retries must still happen, and still stop after the same three attempts.
#[test]
fn a_retry_timer_that_cannot_be_set_retries_at_once_within_the_same_limit() {
    let mut p = AppPresenter::default();
    p.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    let mut effects = p.handle(
        AppEvent::HotkeyArmFailed("hook busy".to_owned()),
        Duration::ZERO,
    );
    let notice = timer_set_id(&effects, AppTimer::Dismiss);

    let mut retries = 0;
    while let Some(id) = effects.timers.iter().find_map(|action| match action {
        TimerAction::Set {
            id,
            kind: AppTimer::HotkeyRetry,
            ..
        } => Some(*id),
        _ => None,
    }) {
        let unset = p.handle(AppEvent::TimerSetupFailed(id), Duration::ZERO);
        assert!(unset.retry_hotkey_arm, "retry {retries} is attempted");
        retries += 1;
        effects = p.handle(
            AppEvent::HotkeyArmRetryFailed("hook busy".to_owned()),
            Duration::ZERO,
        );
    }

    assert_eq!(retries, HOTKEY_RETRY_DELAYS.len());
    assert_eq!(p.active_timer_ids(), vec![notice], "no retry timer is left");
}

// Failure mode: the shortcut arms on the first retry, two seconds in, but the four second
// failure notice stays on screen and keeps its timer although the problem is gone.
#[test]
fn arming_on_a_retry_takes_the_failure_notice_down_at_once() {
    let mut p = AppPresenter::default();
    p.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    p.handle(
        AppEvent::HotkeyArmFailed("hook busy".to_owned()),
        Duration::ZERO,
    );
    assert_eq!(
        p.visible_bar(),
        Some(&BarState::Error("hook busy".to_owned()))
    );

    let armed = p.handle(AppEvent::HotkeyArmSucceeded, Duration::from_secs(2));

    assert_eq!(armed.bar, BarAction::Hide);
    assert_eq!(p.visible_bar(), None);
    assert!(p.active_timer_ids().is_empty());
}

// Failure mode: taking the arm failure down also removes a newer, unrelated notice.
#[test]
fn arming_on_a_retry_leaves_a_newer_notice_alone() {
    let mut p = AppPresenter::default();
    p.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    p.handle(
        AppEvent::HotkeyArmFailed("hook busy".to_owned()),
        Duration::ZERO,
    );
    p.handle(
        AppEvent::ActionError("Could not open the log folder".to_owned()),
        Duration::from_secs(1),
    );

    let armed = p.handle(AppEvent::HotkeyArmSucceeded, Duration::from_secs(2));

    assert_eq!(armed.bar, BarAction::Unchanged);
    assert_eq!(
        p.visible_bar(),
        Some(&BarState::Error("Could not open the log folder".to_owned()))
    );
}

// Failure mode: the user does not wait for the retry and chooses Resume. It works, the tray
// says Ready, and the bar still says the shortcut is unavailable.
#[test]
fn resuming_by_hand_takes_the_shortcut_error_down() {
    let mut p = AppPresenter::default();
    p.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    p.handle(
        AppEvent::HotkeyArmFailed("hook busy".to_owned()),
        Duration::ZERO,
    );

    let resumed = p.handle(
        AppEvent::Resumed {
            status: EngineStatus::Ready,
            paste_at_cursor: true,
        },
        Duration::from_secs(1),
    );

    assert_eq!(resumed.bar, BarAction::Hide);
    assert_eq!(p.visible_bar(), None);
    assert!(p.active_timer_ids().is_empty());
    assert!(p.is_listening());
}

// Failure mode: Resume takes down whatever notice is on screen, not only the shortcut error.
#[test]
fn resuming_by_hand_leaves_a_newer_notice_alone() {
    let mut p = AppPresenter::default();
    p.handle(
        AppEvent::EngineReady {
            paste_at_cursor: true,
            hotkey_label: "Right Ctrl".to_owned(),
        },
        Duration::ZERO,
    );
    p.handle(
        AppEvent::HotkeyArmFailed("hook busy".to_owned()),
        Duration::ZERO,
    );
    p.handle(
        AppEvent::ActionError("Could not open the log folder".to_owned()),
        Duration::from_secs(1),
    );

    let resumed = p.handle(
        AppEvent::Resumed {
            status: EngineStatus::Ready,
            paste_at_cursor: true,
        },
        Duration::from_secs(2),
    );

    assert_eq!(resumed.bar, BarAction::Unchanged);
    assert_eq!(
        p.visible_bar(),
        Some(&BarState::Error("Could not open the log folder".to_owned()))
    );
}

#[test]
fn a_saved_or_delivered_dictation_asks_for_a_fresh_recent_list() {
    let mut p = ready_presenter();
    let rebuilds = p.tray_rebuilds;

    let saved = p.handle(AppEvent::DictationSaved, Duration::from_millis(10));
    assert!(saved.refresh_recent);
    assert_eq!(saved.bar, BarAction::Unchanged);
    assert!(saved.timers.is_empty());
    assert!(!saved.tray_changed);
    assert_eq!(p.tray_rebuilds, rebuilds, "a save leaves the tray alone");

    let delivered = p.handle(
        AppEvent::DictationFinished(Box::new(sample_entry(None))),
        Duration::from_millis(20),
    );
    assert!(delivered.refresh_recent);

    for event in [
        AppEvent::StatusChanged(EngineStatus::Ready),
        AppEvent::AudioLevel { rms: 0.4 },
        AppEvent::MenuSettingsRead {
            hotkey_label: "Right Ctrl".to_owned(),
            menu: MenuSettings::default(),
            paste_at_cursor: true,
        },
        AppEvent::ActionError("Could not copy the dictation".to_owned()),
    ] {
        let effects = p.handle(event.clone(), Duration::from_millis(30));
        assert!(!effects.refresh_recent, "{event:?} asked for a read");
    }
}

#[test]
fn the_menu_takes_the_read_mode_and_settings_are_not_editable_during_a_dictation() {
    let mut p = ready_presenter();
    let settings = Settings {
        mode: ModeId::prompt(),
        ..Settings::default()
    };

    let read = p.handle(
        AppEvent::MenuSettingsRead {
            hotkey_label: "Right Ctrl".to_owned(),
            menu: MenuSettings::from_settings(&settings),
            paste_at_cursor: false,
        },
        Duration::from_secs(1),
    );
    assert_eq!(read.bar, BarAction::Unchanged);
    assert!(read.timers.is_empty());
    assert!(!read.refresh_recent);
    assert_eq!(p.tray_snapshot().status_label, "Ready");
    assert_eq!(p.menu_settings().mode, ModeId::prompt());
    let mode_enabled = |p: &AppPresenter| {
        p.tray_snapshot()
            .menu
            .iter()
            .any(|item| matches!(item, TrayMenuItem::Submenu { enabled: true, .. }))
    };
    assert!(editable(&p) && mode_enabled(&p));

    for status in [
        EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        },
        EngineStatus::Transcribing,
        EngineStatus::Polishing,
        EngineStatus::Delivering,
    ] {
        p.handle(AppEvent::StatusChanged(status), Duration::from_secs(2));
        assert!(!editable(&p) && !mode_enabled(&p));
    }

    p.handle(
        AppEvent::StatusChanged(EngineStatus::Ready),
        Duration::from_secs(3),
    );
    assert!(editable(&p) && mode_enabled(&p));
}

// Failure modes: while setup closes Onset, the menu or a retry turns the shortcut back on, and a
// dictation that starts then is cut off; a setting changed then is lost; the menu says "Ready".
// When setup did not close Onset, the shortcut stays off, or a pause ends.
#[test]
fn installing_an_update_leaves_the_shortcut_alone_until_it_ends() {
    let at = Duration::from_secs(1);
    let pause_enabled = |p: &AppPresenter| {
        p.tray_snapshot().menu.iter().any(|item| {
            matches!(
                item,
                TrayMenuItem::Action {
                    command: TrayCommand::Pause | TrayCommand::Resume,
                    enabled: true,
                    ..
                }
            )
        })
    };
    let mut p = ready_presenter();
    assert!(pause_enabled(&p) && editable(&p));
    p.handle(AppEvent::UpdateInstalling, at);
    assert!(!pause_enabled(&p) && !editable(&p));
    assert_eq!(p.tray_snapshot().status_label, "Installing update…");

    let ended = p.handle(AppEvent::UpdateNotInstalled { shortcut_off: true }, at);
    assert!(ended.retry_hotkey_arm);
    assert!(pause_enabled(&p) && editable(&p));
    assert_eq!(p.tray_snapshot().status_label, "Ready");

    p.handle(AppEvent::Paused, at);
    p.handle(AppEvent::UpdateInstalling, at);
    let ended = p.handle(AppEvent::UpdateNotInstalled { shortcut_off: true }, at);
    assert!(!ended.retry_hotkey_arm);
    assert!(p.paused);

    let failed = p.handle(AppEvent::HotkeyArmFailed("hook busy".to_owned()), at);
    let retry = timer_set_id(&failed, AppTimer::HotkeyRetry);
    let installing = p.handle(AppEvent::UpdateInstalling, at);
    assert!(installing.timers.contains(&TimerAction::Cancel(retry)));
}

// Failure mode: a dictation refuses the update, and Onset turns on a shortcut that was never off,
// which makes the window and the engine wait on each other during that dictation.
#[test]
fn an_update_refused_by_a_dictation_leaves_the_shortcut_alone() {
    let at = Duration::from_secs(1);
    let refused = AppEvent::UpdateNotInstalled {
        shortcut_off: false,
    };
    let mut p = ready_presenter();
    p.handle(AppEvent::UpdateInstalling, at);
    let ended = p.handle(refused.clone(), at);
    assert!(!ended.retry_hotkey_arm);
    assert!(p.is_listening());

    // A retry that the update cancelled is planned again.
    p.handle(AppEvent::HotkeyArmFailed("hook busy".to_owned()), at);
    p.handle(AppEvent::UpdateInstalling, at);
    let ended = p.handle(refused, at);
    assert!(!ended.retry_hotkey_arm);
    timer_set_id(&ended, AppTimer::HotkeyRetry);
}
