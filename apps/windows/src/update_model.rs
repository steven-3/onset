//! What the tray menu says about updates, when a check may start, and which copy of Onset an
//! update can replace. No network, no files and no Win32: `updater.rs` acts on what this decides.

use crate::recent::{escape_mnemonics, one_line_preview};
use crate::tray_model::{TrayCommand, TrayMenuItem};
pub use inflect_core::copy::UPDATE_DICTATION_UNSAVED as DICTATION_WAITS;
use inflect_core::copy::{
    UPDATE_CHECK, UPDATE_CHECKING, UPDATE_NEWER_FORMAT, UPDATE_OPEN_RELEASES, UPDATE_RESTART,
    UPDATE_UP_TO_DATE, update_check_failed, update_downloading, update_installing, update_ready,
};
use inflect_core::{UpdateSettings, WebFault};
use inflect_update::{UpdateError, retry_delay};
use std::path::Path;
use std::time::Duration;

/// How long after its start Onset first checks on its own, and how long until it does again.
pub const INITIAL_DELAY: Duration = Duration::from_secs(15);
pub const DAILY_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// When a check that a dictation holds up looks again.
pub const DICTATION_RETRY: Duration = Duration::from_secs(5);
/// The longest sleep. Windows does not count the time a PC sleeps towards a wait, so a wait for
/// a whole day would come late.
pub const MAX_SLEEP: Duration = Duration::from_secs(60 * 60);

pub const SETUP_NOT_STARTED: &str = "Could not start setup.";
pub const SETUP_FAILED: &str = "Setup did not install the update.";
pub const DOWNLOAD_CHANGED: &str = "The downloaded update is damaged. Check for updates again.";

/// `UPDATE_CHECK` and `UPDATE_UP_TO_DATE`, which the menu aligns right.
const CHECK_UP_TO_DATE: &str = "Check for updates\tUp to date.";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Downloading {
        version: String,
    },
    /// Downloaded. `problem` says why it is not installed after "Restart to update" was chosen.
    Ready {
        version: String,
        problem: Option<&'static str>,
    },
    /// There is an update, and setup would not replace the copy that runs.
    Elsewhere {
        version: String,
    },
    Installing {
        version: String,
    },
    NewerFormat,
    /// A whole line that says what went wrong.
    Failed(String),
}

/// The update part of the tray menu.
pub fn update_menu_items(state: &UpdateState, dictating: bool) -> Vec<TrayMenuItem> {
    let action = |command, label| TrayMenuItem::Action {
        command,
        label,
        // A check or a browser costs the dictation time, and a restart would end it.
        enabled: !dictating,
    };
    let check = || action(TrayCommand::CheckForUpdates, UPDATE_CHECK);
    let releases = || action(TrayCommand::OpenReleases, UPDATE_OPEN_RELEASES);
    let note = |text: &str| TrayMenuItem::Note(escape_mnemonics(text));
    match state {
        UpdateState::Idle => vec![check()],
        UpdateState::Checking => vec![note(UPDATE_CHECKING)],
        UpdateState::UpToDate => vec![action(TrayCommand::CheckForUpdates, CHECK_UP_TO_DATE)],
        UpdateState::Downloading { version } => {
            vec![note(&update_downloading(&one_line_preview(version)))]
        }
        UpdateState::Ready { version, problem } => {
            let mut items = vec![note(&update_ready(&one_line_preview(version)))];
            items.extend(problem.map(note));
            items.push(action(TrayCommand::RestartToUpdate, UPDATE_RESTART));
            items
        }
        UpdateState::Elsewhere { version } => vec![
            note(&update_available(&one_line_preview(version))),
            releases(),
        ],
        UpdateState::Installing { version } => {
            vec![note(&update_installing(&one_line_preview(version)))]
        }
        UpdateState::NewerFormat => vec![note(UPDATE_NEWER_FORMAT), releases(), check()],
        UpdateState::Failed(line) => vec![note(line), releases(), check()],
    }
}

/// What the window's Settings say under the version, and the one thing to do about it now.
pub fn update_line(state: &UpdateState) -> (Option<String>, Option<(TrayCommand, &'static str)>) {
    let check = Some((TrayCommand::CheckForUpdates, UPDATE_CHECK));
    let releases = Some((TrayCommand::OpenReleases, UPDATE_OPEN_RELEASES));
    let (line, action) = match state {
        UpdateState::Idle => return (None, check),
        UpdateState::Checking => (UPDATE_CHECKING.to_owned(), None),
        UpdateState::UpToDate => (UPDATE_UP_TO_DATE.to_owned(), check),
        UpdateState::Downloading { version } => (update_downloading(version), None),
        UpdateState::Ready { version, problem } => (
            problem.map_or_else(|| update_ready(version), str::to_owned),
            Some((TrayCommand::RestartToUpdate, UPDATE_RESTART)),
        ),
        UpdateState::Elsewhere { version } => (update_available(version), releases),
        UpdateState::Installing { version } => (update_installing(version), None),
        UpdateState::NewerFormat => (UPDATE_NEWER_FORMAT.to_owned(), releases),
        UpdateState::Failed(line) => (line.clone(), check),
    };
    (Some(line), action)
}

fn update_available(version: &str) -> String {
    format!("Onset {version} is available.")
}

/// Why a check or a download failed, in a few words for the menu. The log has the rest.
pub fn failure_words(error: &UpdateError) -> &'static str {
    match error {
        UpdateError::InvalidSignature => "the update is not signed by Onset",
        UpdateError::InvalidManifest(_)
        | UpdateError::ChannelMismatch { .. }
        | UpdateError::DisallowedAssetUrl(_)
        | UpdateError::RedirectDisallowed { .. } => "the release information is not valid",
        UpdateError::SizeMismatch { .. }
        | UpdateError::TruncatedDownload { .. }
        | UpdateError::Sha256Mismatch { .. } => "the download is damaged",
        UpdateError::Network(text) => match WebFault::of(text) {
            WebFault::NotTrusted => "a security program or a wrong clock may be in the way",
            WebFault::Refused => "GitHub answered with a fault",
            WebFault::NoAnswer => "no answer from GitHub",
        },
        UpdateError::Io(_) => "the update could not be read or saved",
    }
}

pub fn check_failed(error: &UpdateError) -> UpdateState {
    UpdateState::Failed(update_check_failed(failure_words(error)))
}

/// What the updater goes by when it wakes. Times count from Onset's start.
#[derive(Debug, Clone, Copy)]
pub struct Situation {
    pub now: Duration,
    /// When the next check is due that nobody asks for.
    pub next_automatic: Duration,
    pub settings: UpdateSettings,
    pub dev_build: bool,
    /// The user chose "Check for updates" and no check has answered yet.
    pub asked: bool,
    /// A dictation is recorded, transcribed, rewritten or delivered.
    pub dictating: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Check,
    Sleep(Duration),
}

/// How long after a check the next automatic one is due, when `failures` in a row, that one
/// included, got no answer.
pub fn next_check_after(failures: u32) -> Duration {
    if failures == 0 {
        DAILY_INTERVAL
    } else {
        retry_delay(failures)
    }
}

pub fn next_step(situation: &Situation) -> Step {
    let automatic = situation.settings.auto_check && !situation.dev_build;
    let wait = if situation.asked {
        Duration::ZERO
    } else if automatic {
        situation.next_automatic.saturating_sub(situation.now)
    } else {
        MAX_SLEEP
    };
    if !wait.is_zero() {
        Step::Sleep(wait.min(MAX_SLEEP))
    } else if situation.dictating {
        Step::Sleep(DICTATION_RETRY)
    } else {
        Step::Check
    }
}

/// Whether `exe` is the copy that setup replaces: the one in `<local app data>\Programs\Onset`.
/// Both paths must be in the same form, such as from `fs::canonicalize`.
pub fn is_installed_copy(exe: &Path, local_app_data: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    let installed_to = local_app_data.join("Programs").join("Onset");
    exe.parent()
        .is_some_and(|folder| Path::new(&lower(folder)) == Path::new(&lower(&installed_to)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::UpdateChannel;
    use inflect_core::copy;

    // Failure modes covered:
    // 1. "Restart to update" shows before the download is there, can be chosen during a
    //    dictation, or is missing once the update is ready.
    // 2. A failed or refused install leaves the menu saying nothing, or takes the update away.
    // 3. A copy that setup would not replace offers a restart, not the releases page.
    // 4. A check starts during a dictation, in a dev build, with automatic checks off, or before
    //    it is due; or one the user asked for is dropped instead of waiting for the dictation.
    // 5. The updater spins, or sleeps past the next check after the PC slept.
    // 6. A `&` or a tab in a version or a reason changes the menu.
    // 7. A copy in a folder with a similar name counts as the installed one.

    fn lines(state: &UpdateState, dictating: bool) -> Vec<String> {
        update_menu_items(state, dictating)
            .iter()
            .map(|item| match item {
                TrayMenuItem::Note(text) => format!("({text})"),
                TrayMenuItem::Action {
                    command,
                    label,
                    enabled,
                } => {
                    let expected = match command {
                        TrayCommand::CheckForUpdates => UPDATE_CHECK,
                        TrayCommand::RestartToUpdate => UPDATE_RESTART,
                        TrayCommand::OpenReleases => UPDATE_OPEN_RELEASES,
                        other => panic!("unexpected command {other:?}"),
                    };
                    assert!(label.starts_with(expected), "{command:?} is called {label}");
                    format!("{label}{}", if *enabled { "" } else { " [off]" })
                }
                other => panic!("unexpected item {other:?}"),
            })
            .collect()
    }

    fn version() -> String {
        "0.2.0".to_owned()
    }

    #[test]
    fn each_state_has_its_words_and_only_a_ready_update_offers_the_restart() {
        let ready = |problem| UpdateState::Ready {
            version: version(),
            problem,
        };
        for (state, expected) in [
            (UpdateState::Idle, vec!["Check for updates"]),
            (UpdateState::Checking, vec!["(Checking for updates…)"]),
            (
                UpdateState::UpToDate,
                vec!["Check for updates\tUp to date."],
            ),
            (
                UpdateState::Downloading { version: version() },
                vec!["(Downloading 0.2.0…)"],
            ),
            (
                ready(None),
                vec!["(Update ready: 0.2.0)", "Restart to update"],
            ),
            (
                ready(Some(DICTATION_WAITS)),
                vec![
                    "(Update ready: 0.2.0)",
                    "(Onset is still saving a dictation. Try again in a moment.)",
                    "Restart to update",
                ],
            ),
            (
                UpdateState::Elsewhere { version: version() },
                vec!["(Onset 0.2.0 is available.)", "Open Releases"],
            ),
            (
                UpdateState::Installing { version: version() },
                vec!["(Installing 0.2.0…)"],
            ),
            (
                UpdateState::NewerFormat,
                vec![
                    "(This update uses a newer format. Download it from GitHub Releases.)",
                    "Open Releases",
                    "Check for updates",
                ],
            ),
            (
                check_failed(&UpdateError::Network(copy::net_refused(500))),
                vec![
                    "(Could not check: GitHub answered with a fault)",
                    "Open Releases",
                    "Check for updates",
                ],
            ),
            (
                check_failed(&UpdateError::Network(copy::NET_NOT_TRUSTED.to_owned())),
                vec![
                    "(Could not check: a security program or a wrong clock may be in the way)",
                    "Open Releases",
                    "Check for updates",
                ],
            ),
            (
                check_failed(&UpdateError::Network("timed out".to_owned())),
                vec![
                    "(Could not check: no answer from GitHub)",
                    "Open Releases",
                    "Check for updates",
                ],
            ),
        ] {
            assert_eq!(lines(&state, false), expected, "{state:?}");
        }
        assert!(CHECK_UP_TO_DATE.ends_with(&format!("\t{UPDATE_UP_TO_DATE}")));
    }

    #[test]
    fn during_a_dictation_nothing_that_works_or_restarts_can_be_chosen() {
        assert_eq!(lines(&UpdateState::Idle, true), ["Check for updates [off]"]);
        let ready = UpdateState::Ready {
            version: version(),
            problem: None,
        };
        assert_eq!(
            lines(&ready, true),
            ["(Update ready: 0.2.0)", "Restart to update [off]"]
        );
    }

    #[test]
    fn a_version_cannot_change_the_menu() {
        let state = UpdateState::Downloading {
            version: "1&2\t3\n4".to_owned(),
        };
        assert_eq!(lines(&state, false), ["(Downloading 1&&2 3 4…)"]);
    }

    #[test]
    fn no_failure_shows_an_address_or_a_path() {
        for error in [
            UpdateError::InvalidSignature,
            UpdateError::InvalidManifest("https://x".to_owned()),
            UpdateError::ChannelMismatch {
                expected: UpdateChannel::Stable,
                found: UpdateChannel::Nightly,
            },
            UpdateError::DisallowedAssetUrl("https://x".to_owned()),
            UpdateError::RedirectDisallowed {
                from: "https://x".to_owned(),
                to: "https://y".to_owned(),
            },
            UpdateError::SizeMismatch {
                expected: 1,
                actual: 2,
            },
            UpdateError::TruncatedDownload {
                expected: 1,
                actual: 2,
            },
            UpdateError::Sha256Mismatch {
                expected: "aa".to_owned(),
                actual: "bb".to_owned(),
            },
            UpdateError::Network("https://x".to_owned()),
            UpdateError::Io(r"C:\Users\someone".to_owned()),
        ] {
            let words = failure_words(&error);
            assert!(!words.is_empty(), "{error:?} has no words");
            assert!(!words.contains("://") && !words.contains('\\'), "{words}");
        }
    }

    fn situation() -> Situation {
        Situation {
            now: INITIAL_DELAY,
            next_automatic: INITIAL_DELAY,
            settings: UpdateSettings {
                channel: UpdateChannel::Stable,
                auto_check: true,
            },
            dev_build: false,
            asked: false,
            dictating: false,
        }
    }

    #[test]
    fn a_check_that_is_due_starts_unless_a_dictation_a_dev_build_or_the_setting_holds_it() {
        assert_eq!(next_step(&situation()), Step::Check);
        let early = Situation {
            now: Duration::from_secs(5),
            ..situation()
        };
        assert_eq!(next_step(&early), Step::Sleep(Duration::from_secs(10)));
        let dictating = Situation {
            dictating: true,
            ..situation()
        };
        assert_eq!(next_step(&dictating), Step::Sleep(DICTATION_RETRY));
        let dev = Situation {
            dev_build: true,
            ..situation()
        };
        assert_eq!(next_step(&dev), Step::Sleep(MAX_SLEEP));
        let mut off = situation();
        off.settings.auto_check = false;
        assert_eq!(next_step(&off), Step::Sleep(MAX_SLEEP));
    }

    #[test]
    fn a_check_the_user_asked_for_starts_at_any_time_but_waits_for_a_dictation() {
        let mut asked = Situation {
            now: Duration::ZERO,
            asked: true,
            dev_build: true,
            ..situation()
        };
        asked.settings.auto_check = false;
        assert_eq!(next_step(&asked), Step::Check);
        asked.dictating = true;
        assert_eq!(next_step(&asked), Step::Sleep(DICTATION_RETRY));
    }

    #[test]
    fn no_sleep_is_longer_than_an_hour() {
        let tomorrow = Situation {
            next_automatic: INITIAL_DELAY + DAILY_INTERVAL,
            ..situation()
        };
        assert_eq!(next_step(&tomorrow), Step::Sleep(MAX_SLEEP));
    }

    #[test]
    fn only_the_copy_in_the_install_folder_can_be_replaced() {
        // Forward slashes, so that the paths have the same parts on every platform.
        let local = Path::new("C:/Users/Me/AppData/Local");
        for (exe, installed) in [
            ("C:/Users/Me/AppData/Local/Programs/Onset/Onset.exe", true),
            ("c:/users/me/appdata/local/programs/onset/onset.exe", true),
            ("C:/Users/Me/AppData/Local/Programs/Onset2/Onset.exe", false),
            (
                "C:/Users/Me/AppData/Local/Programs/Onset/old/Onset.exe",
                false,
            ),
            ("C:/Tools/Onset/Onset.exe", false),
        ] {
            assert_eq!(is_installed_copy(Path::new(exe), local), installed, "{exe}");
        }
    }

    #[test]
    fn a_check_without_an_answer_is_not_put_off_for_a_day() {
        let minutes = |failures| next_check_after(failures).as_secs() / 60;
        assert_eq!([1, 2, 3, 4, 50].map(minutes), [1, 5, 15, 60, 60]);
        assert_eq!(next_check_after(0), DAILY_INTERVAL);
    }
}
