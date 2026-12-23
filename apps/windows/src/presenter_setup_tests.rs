use super::tests::ready_presenter;
use super::*;
use crate::BarButton;
use crate::tray_model::{TrayCommand, TrayMenuItem};
use crate::ui::host::WindowCommand;
use inflect_models::SpaceShort;

// Failure modes covered:
// 1. A dialog comes over a dictation, two come at once, or one that waited is forgotten.
// 2. The question about the speech model comes though the model is there by now.
// 3. The first words come while the shortcut does not work, or name an old shortcut.
// 4. A key press without a model says nothing about where to get it or how far it is.
// 5. The window, the status line or the icon's tooltip does not follow a download, or a download
//    changes the bar or the status during a dictation.
// 6. A dialog that could not be shown counts as a No.
// 7. A microphone that Windows blocks at the moment of recording shows "Ready" at once, or stays
//    "off" after it works again, or the window does not offer Windows' page.
// 8. A new shortcut is not named by the bar.

const NOW: Duration = Duration::from_millis(10);

fn states(speech: ModelState, rewrite: ModelState) -> ModelStates {
    ModelStates {
        speech,
        rewrite,
        speech_bytes: 527_797_280,
        ..ModelStates::default()
    }
}

fn news(p: &mut AppPresenter, news: News) -> PresenterEffects {
    let event = AppEvent::Models {
        news,
        no_microphone: false,
    };
    p.handle(event, NOW)
}

fn speech(p: &mut AppPresenter, state: ModelState) -> PresenterEffects {
    news(p, News::States(states(state, ModelState::Missing(None))))
}

fn status(p: &mut AppPresenter, status: EngineStatus) -> PresenterEffects {
    p.handle(AppEvent::StatusChanged(status), NOW)
}

/// Onset at its first start on a fresh PC, with the shortcut armed.
fn fresh_pc() -> AppPresenter {
    let mut p = ready_presenter();
    let effects = status(&mut p, EngineStatus::NoModel);
    assert_eq!(effects.bar, BarAction::Unchanged, "the question says it");
    speech(&mut p, ModelState::Missing(None));
    p
}

fn recording() -> EngineStatus {
    EngineStatus::Recording {
        trigger: RecordingTrigger::Hold,
    }
}

/// The status line of the menu, and what the window says to do about it.
fn head(p: &AppPresenter) -> Vec<String> {
    let menu = &p.tray_snapshot().menu;
    let [TrayMenuItem::Status(status), TrayMenuItem::Separator, ..] = menu.as_slice() else {
        panic!("{menu:?}");
    };
    let mut lines = vec![format!("({status})")];
    if let Some(notice) = host(p).notice {
        lines.push(format!("({})", notice.words));
        lines.extend(
            notice
                .action
                .map(|(label, command)| format!("{label} {command:?}")),
        );
    }
    lines
}

fn host(p: &AppPresenter) -> HostState {
    p.host_state(&Settings::default(), false, UpdateState::Idle)
}

#[test]
fn a_fresh_pc_asks_and_the_answer_reaches_the_download() {
    let mut p = fresh_pc();
    let asked = news(&mut p, News::AskForSpeech);
    let question = Dialog::SpeechQuestion { bytes: 527_797_280 };
    assert_eq!(asked.dialog, Some(question.clone()));

    let closed = |yes| AppEvent::DialogClosed {
        dialog: question.clone(),
        yes,
    };
    assert_eq!(p.handle(closed(None), NOW).models, None);
    let no = p.handle(closed(Some(false)), NOW);
    assert_eq!(no.models, Some(Msg::Answered(ModelRole::Speech, false)));
    let yes = p.handle(closed(Some(true)), NOW);
    assert_eq!(yes.models, Some(Msg::Answered(ModelRole::Speech, true)));
}

#[test]
fn dialogs_come_one_at_a_time_and_never_over_a_dictation() {
    let mut p = ready_presenter();
    speech(&mut p, ModelState::Installed);
    status(&mut p, recording());
    assert_eq!(news(&mut p, News::Welcome).dialog, None);
    assert_eq!(
        p.handle(AppEvent::ProcessorTooOld, NOW).dialog,
        None,
        "another one that waits"
    );
    let done = status(&mut p, EngineStatus::Ready);
    let welcome = done
        .dialog
        .expect("the first words come after the dictation");
    assert!(matches!(welcome, Dialog::Welcome { .. }));
    assert_eq!(status(&mut p, EngineStatus::Ready).dialog, None);
    let closed = p.handle(
        AppEvent::DialogClosed {
            dialog: welcome,
            yes: Some(true),
        },
        NOW,
    );
    assert_eq!(closed.models, Some(Msg::Welcomed));
    assert_eq!(closed.dialog, Some(Dialog::ProcessorTooOld));
}

#[test]
fn a_question_that_waited_too_long_is_not_asked() {
    let mut p = fresh_pc();
    p.handle(AppEvent::ProcessorTooOld, NOW);
    assert_eq!(news(&mut p, News::AskForSpeech).dialog, None);
    speech(&mut p, ModelState::Installed);
    let closed = p.handle(
        AppEvent::DialogClosed {
            dialog: Dialog::ProcessorTooOld,
            yes: Some(true),
        },
        NOW,
    );
    assert_eq!(closed.dialog, None);
}

#[test]
fn the_first_words_wait_for_the_shortcut_and_name_the_one_that_is_set() {
    let mut p = ready_presenter();
    p.handle(AppEvent::HotkeyArmFailed("in use".to_owned()), NOW);
    speech(&mut p, ModelState::Installed);
    assert_eq!(news(&mut p, News::Welcome).dialog, None);
    p.handle(
        AppEvent::MenuSettingsRead {
            menu: MenuSettings::default(),
            paste_at_cursor: true,
            hotkey_label: "F8".to_owned(),
        },
        NOW,
    );
    let armed = p.handle(AppEvent::HotkeyArmSucceeded, NOW);
    assert_eq!(
        armed.dialog,
        Some(Dialog::Welcome {
            shortcut: "F8".to_owned(),
            microphone: Microphone::Ready,
        })
    );

    let mut p = ready_presenter();
    let effects = p.handle(
        AppEvent::Models {
            news: News::Welcome,
            no_microphone: true,
        },
        NOW,
    );
    assert!(matches!(
        effects.dialog,
        Some(Dialog::Welcome {
            microphone: Microphone::None,
            ..
        })
    ));

    let mut p = ready_presenter();
    status(
        &mut p,
        EngineStatus::NeedsPermission(PermissionKind::Microphone),
    );
    assert!(matches!(
        news(&mut p, News::Welcome).dialog,
        Some(Dialog::Welcome {
            microphone: Microphone::Blocked,
            ..
        })
    ));
}

#[test]
fn a_new_shortcut_is_named_by_the_bar() {
    let mut p = ready_presenter();
    p.handle(
        AppEvent::MenuSettingsRead {
            menu: MenuSettings::default(),
            paste_at_cursor: true,
            hotkey_label: "F8".to_owned(),
        },
        NOW,
    );
    assert_eq!(
        p.handle(AppEvent::ShortcutChanged, NOW).bar,
        BarAction::Show(BarState::Hint("F8".to_owned()))
    );
}

#[test]
fn a_key_press_without_a_model_says_where_it_is_or_how_far() {
    for (state, expected) in [
        (ModelState::Missing(None), BarState::ModelMissing),
        (
            ModelState::Downloading(Some(43)),
            BarState::Notice("Downloading speech model: 43%".to_owned()),
        ),
        (
            ModelState::Checking,
            BarState::Notice("Checking the speech model…".to_owned()),
        ),
        (
            ModelState::NotChosen,
            BarState::NoModel("Choose a speech model in Settings".to_owned()),
        ),
    ] {
        let mut p = fresh_pc();
        speech(&mut p, state);
        let pressed = p.handle(AppEvent::EngineError(InflectError::NoModel), NOW);
        assert_eq!(pressed.bar, BarAction::Show(expected));
    }
    let mut p = fresh_pc();
    assert!(matches!(
        news(&mut p, News::StillMissing).bar,
        BarAction::Show(BarState::ModelMissing)
    ));
}

// Failure mode: Windows Settings open, and the bar goes on asking for what the person now does. Or
// a late answer takes down the bar of a dictation.
#[test]
fn a_notice_leaves_when_its_button_was_used_and_a_dictation_stays() {
    let mut p = fresh_pc();
    let refused = InflectError::Permission(PermissionKind::Microphone);
    p.handle(AppEvent::EngineError(refused), NOW);
    assert_eq!(
        p.visible_bar().and_then(BarState::button),
        Some(BarButton::OpenMicrophoneSettings)
    );
    assert_eq!(p.handle(AppEvent::NoticeAnswered, NOW).bar, BarAction::Hide);

    let trigger = RecordingTrigger::Hold;
    let recording = AppEvent::StatusChanged(EngineStatus::Recording { trigger });
    p.handle(recording, NOW);
    assert_eq!(
        p.handle(AppEvent::NoticeAnswered, NOW).bar,
        BarAction::Unchanged
    );
}

#[test]
fn the_menu_and_the_tooltip_follow_the_speech_model() {
    let mut p = fresh_pc();
    assert_eq!(
        head(&p),
        [
            "(No speech model)",
            "(No speech model)",
            "Download speech model (528 MB) Download(Speech)"
        ]
    );
    let first = speech(&mut p, ModelState::Downloading(None));
    assert!(first.tray_changed && first.bar == BarAction::Unchanged);
    assert_eq!(
        head(&p),
        [
            "(Getting the speech model…)",
            "(Getting the speech model…)",
            "Cancel download CancelDownload(Speech)"
        ]
    );
    speech(&mut p, ModelState::Downloading(Some(43)));
    assert_eq!(
        p.tray_snapshot().tooltip,
        "Onset · Downloading speech model: 43%"
    );
    speech(&mut p, ModelState::Checking);
    assert_eq!(
        head(&p),
        [
            "(Checking the speech model…)",
            "(Checking the speech model…)",
            "Cancel download CancelDownload(Speech)"
        ]
    );
    let problem = Problem::NoSpace(SpaceShort {
        needed: 544_000_000,
        free: 120_000_000,
    });
    speech(&mut p, ModelState::Missing(Some(problem)));
    assert_eq!(
        head(&p),
        [
            "(No speech model)",
            "(Not enough disk space. 544 MB needed, 120 MB free.)",
            "Download speech model (528 MB) Download(Speech)"
        ]
    );
    speech(&mut p, ModelState::Installed);
    status(&mut p, EngineStatus::Ready);
    assert_eq!(head(&p), ["(Ready)"]);
}

#[test]
fn a_download_that_ends_says_so_and_never_during_a_dictation() {
    let mut p = fresh_pc();
    status(&mut p, EngineStatus::Ready);
    speech(&mut p, ModelState::Installed);
    assert_eq!(
        news(&mut p, News::SpeechReady).bar,
        BarAction::Show(BarState::Hint("Right Ctrl".to_owned()))
    );
    let failed = |problem, answer| News::Failed {
        role: ModelRole::Speech,
        problem,
        answer,
    };
    let stopped = news(&mut p, failed(Problem::Interrupted, false));
    assert_eq!(stopped.dialog, None);
    assert!(matches!(stopped.bar, BarAction::Show(BarState::Error(_))));
    assert_eq!(
        news(&mut p, failed(Problem::Unreachable, true)).dialog,
        Some(Dialog::DownloadFailed {
            problem: Problem::Unreachable,
        })
    );

    let mut p = ready_presenter();
    status(&mut p, recording());
    for event in [
        failed(Problem::Interrupted, false),
        News::States(states(
            ModelState::Installed,
            ModelState::Downloading(Some(9)),
        )),
    ] {
        assert_eq!(news(&mut p, event).bar, BarAction::Unchanged);
        assert_eq!(p.tray_snapshot().status_label, "Listening");
    }
    status(&mut p, EngineStatus::Ready);
    assert_eq!(
        p.tray_snapshot().status_label,
        "Ready. Downloading rewriting model: 9%"
    );
}

#[test]
fn choosing_a_model_starts_it_and_only_the_speech_model_shows_on_the_bar() {
    let mut p = fresh_pc();
    let chosen = p.handle(AppEvent::ModelChosen(ModelRole::Speech), NOW);
    assert_eq!(chosen.models, Some(Msg::Get(ModelRole::Speech)));
    assert_eq!(
        chosen.bar,
        BarAction::Show(BarState::Notice("Getting the speech model…".to_owned()))
    );
    for role in [ModelRole::Rewrite, ModelRole::Other(3)] {
        let chosen = p.handle(AppEvent::ModelChosen(role), NOW);
        assert_eq!(chosen.models, Some(Msg::Get(role)));
        assert_eq!((chosen.dialog, chosen.bar), (None, BarAction::Unchanged));
    }
}

// Failure mode: the bar still says "Getting the speech model…" beside the dialog that says it failed.
#[test]
fn a_download_that_fails_at_once_ends_the_notice_that_it_is_on_its_way() {
    let mut p = fresh_pc();
    let failed = || News::Failed {
        role: ModelRole::Speech,
        problem: Problem::Unreachable,
        answer: true,
    };
    p.handle(AppEvent::ModelChosen(ModelRole::Speech), NOW);
    let ended = news(&mut p, failed());
    assert_eq!(ended.bar, BarAction::Hide);
    assert!(matches!(ended.dialog, Some(Dialog::DownloadFailed { .. })));
    assert_eq!(news(&mut p, failed()).bar, BarAction::Unchanged);
}

// Failure mode: the menu names the error of an earlier dictation above what is wrong now.
#[test]
fn what_stops_dictation_now_replaces_an_older_error() {
    for (error, label) in [
        (
            InflectError::Permission(PermissionKind::Microphone),
            "Microphone access is off",
        ),
        (InflectError::NoModel, "No speech model"),
    ] {
        let mut p = ready_presenter();
        let older = InflectError::Audio("No microphone found. Connect one.".to_owned());
        p.handle(AppEvent::EngineError(older), NOW);
        assert_eq!(p.tray_snapshot().status_label, "Error: No microphone found");
        p.handle(AppEvent::EngineError(error), NOW);
        assert_eq!(p.tray_snapshot().status_label, label);
    }
}

#[test]
fn a_blocked_microphone_offers_windows_page_until_it_works() {
    let offers = |p: &AppPresenter| {
        head(p)
            .iter()
            .any(|line| line.ends_with("OpenMicrophoneSettings"))
    };
    let blocked = || AppEvent::EngineError(InflectError::Permission(PermissionKind::Microphone));

    // Windows' switches say no.
    let mut p = ready_presenter();
    assert!(!offers(&p));
    status(
        &mut p,
        EngineStatus::NeedsPermission(PermissionKind::Microphone),
    );
    assert!(offers(&p));
    assert_eq!(p.tray_snapshot().status_label, "Microphone access is off");
    p.handle(blocked(), NOW);
    // The menu that opens names the switch that is off.
    for (switch, advice) in [
        (MicrophoneSwitch::Device, "\"Microphone access\""),
        (
            MicrophoneSwitch::Apps,
            "\"Let apps access your microphone\"",
        ),
        (
            MicrophoneSwitch::DesktopApps,
            "\"Let desktop apps access your microphone\"",
        ),
        (MicrophoneSwitch::Policy, "administrator"),
    ] {
        let status = EngineStatus::NeedsPermission(PermissionKind::Microphone);
        let mic_switch = Some(switch);
        p.handle(AppEvent::StatusRead { status, mic_switch }, NOW);
        assert!(head(&p)[1].contains(advice), "{switch:?}: {:?}", head(&p));
    }
    p.handle(blocked(), NOW);
    let read = p.handle(
        AppEvent::StatusRead {
            status: EngineStatus::Ready,
            mic_switch: None,
        },
        NOW,
    );
    assert_eq!(read.bar, BarAction::Unchanged);
    assert!(!offers(&p));
    assert_eq!(p.tray_snapshot().status_label, "Ready");

    // They say yes, and opening it fails all the same.
    let mut p = ready_presenter();
    status(&mut p, recording());
    p.handle(blocked(), NOW);
    let ready = status(&mut p, EngineStatus::Ready);
    assert_eq!(
        ready.bar,
        BarAction::Unchanged,
        "the reason stays on the bar"
    );
    assert!(offers(&p));
    assert_eq!(p.tray_snapshot().status_label, "Microphone access is off");
    status(&mut p, recording());
    status(&mut p, EngineStatus::Ready);
    assert!(!offers(&p));
}

#[test]
fn a_pc_that_cannot_run_onset_says_so_and_offers_no_download() {
    let mut p = AppPresenter::default();
    let effects = p.handle(AppEvent::ProcessorTooOld, NOW);
    assert_eq!(effects.dialog, Some(Dialog::ProcessorTooOld));
    assert_eq!(
        head(&p),
        [
            "(Error: This PC's processor cannot run Onset)",
            "(This PC's processor cannot run Onset)"
        ],
        "and nothing to download"
    );
    assert!(p.tray_snapshot().menu.iter().any(|item| matches!(
        item,
        TrayMenuItem::Action {
            command: TrayCommand::Quit,
            enabled: true,
            ..
        }
    )));
}

#[test]
fn a_model_that_does_not_load_is_offered_again() {
    let mut p = fresh_pc();
    status(&mut p, EngineStatus::Ready);
    let states = |speech| {
        News::States(ModelStates {
            speech,
            speech_bytes: 527_797_280,
            ..ModelStates::default()
        })
    };
    let broken = ModelState::Missing(Some(Problem::DoesNotLoad));
    news(&mut p, states(broken));
    assert_eq!(p.tray_snapshot().status_label, "Not ready");
    let again = "Download speech model again (528 MB)".to_owned();
    let notice = host(&p).notice.unwrap();
    assert_eq!(notice.words, "The speech model did not load");
    assert_eq!(
        notice.action,
        Some((again, WindowCommand::Download(ModelRole::Speech)))
    );
    news(&mut p, states(ModelState::Downloading(Some(7))));
    assert_eq!(
        p.tray_snapshot().status_label,
        "Downloading speech model: 7%"
    );
    news(&mut p, states(ModelState::Installed));
    assert_eq!(p.tray_snapshot().status_label, "Ready");
}
