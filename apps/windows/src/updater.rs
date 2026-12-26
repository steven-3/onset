//! Checks for updates, downloads them and starts setup, on a thread of its own. The window thread
//! only reads the state and leaves requests, so a slow or dead network never holds up the menu,
//! a dictation or quitting.

use crate::update_model::{
    DICTATION_RETRY, DICTATION_WAITS, DOWNLOAD_CHANGED, SETUP_FAILED, SETUP_NOT_STARTED, Situation,
    Step, UpdateState, check_failed, next_check_after, next_step,
};
use inflect_core::{BuildInfo, UpdateChannel, UpdateSettings};
use inflect_update::{AvailableUpdate, CheckOutcome, StagedUpdate, UpdateError};
use std::io;
use std::process::{Child, ExitStatus};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// How often `wait_for_setup` looks.
const SETUP_POLL: Duration = Duration::from_millis(100);

/// What the updater does outside its own state. Called on its thread, with nothing locked.
pub trait UpdateWork: Send + 'static {
    /// Removes downloads that are of no more use. Called once, before anything else.
    fn clean_up(&self);
    fn check(&self, channel: UpdateChannel) -> Result<CheckOutcome, UpdateError>;
    fn download(&self, update: &AvailableUpdate) -> Result<StagedUpdate, UpdateError>;
    /// Whether setup would replace the copy that runs.
    fn can_install(&self) -> bool;
    /// Starts setup, which closes Onset. Returns only when that did not happen.
    fn install(&self, staged: &StagedUpdate) -> NotInstalled;
    /// `install` returned `why`, and the state says so.
    fn install_ended(&self, why: NotInstalled);
    fn is_dictating(&self) -> bool;
    /// `Updater::state` may say something else now.
    fn changed(&self) {}
    fn log(&self, message: &str);
}

/// Why Onset still runs after `UpdateWork::install`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotInstalled {
    DictationWaits,
    /// The file is not the one that was downloaded.
    DownloadChanged,
    NotStarted,
    SetupFailed,
}

impl NotInstalled {
    /// Whether the shortcut may be off now, so that it has to be turned on again.
    pub fn shortcut_off(self) -> bool {
        matches!(self, Self::NotStarted | Self::SetupFailed)
    }
}

/// Waits for `setup` to end, and ends it after `limit`, unless Onset itself is `closing`: setup
/// asked for that, and is about to replace the files. Nothing is returned when it had to be ended.
pub fn wait_for_setup(
    setup: &mut Child,
    limit: Duration,
    closing: impl Fn() -> bool,
) -> io::Result<Option<ExitStatus>> {
    let started = Instant::now();
    loop {
        if let Some(status) = setup.try_wait()? {
            return Ok(Some(status));
        }
        if started.elapsed() >= limit && !closing() {
            setup.kill()?;
            setup.wait()?;
            return Ok(None);
        }
        thread::sleep(SETUP_POLL);
    }
}

struct Inner {
    state: UpdateState,
    staged: Option<StagedUpdate>,
    settings: UpdateSettings,
    /// "Check for updates" was chosen and no check has answered yet.
    asked: bool,
    /// "Restart to update" was chosen and the thread has not got to it.
    install: bool,
    /// Counts channel changes. What a check of an older channel found is dropped.
    generation: u64,
    quit: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn sleep<'a>(&self, inner: MutexGuard<'a, Inner>, time: Duration) -> MutexGuard<'a, Inner> {
        self.changed
            .wait_timeout(inner, time)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }
}

/// Owns the thread. Dropping it tells the thread to stop and does not wait for it, since it may
/// be waiting for the network.
pub struct Updater {
    shared: Arc<Shared>,
}

impl Updater {
    /// `first_check` is when the first check nobody asks for is due, counted from now.
    pub fn spawn(
        work: impl UpdateWork,
        build: BuildInfo,
        settings: UpdateSettings,
        first_check: Duration,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                state: UpdateState::Idle,
                staged: None,
                settings,
                asked: false,
                install: false,
                generation: 0,
                quit: false,
            }),
            changed: Condvar::new(),
        });
        let worker = Worker {
            shared: Arc::clone(&shared),
            work,
            dev_build: build.is_dev(),
        };
        thread::Builder::new()
            .name("inflect-update".to_owned())
            .spawn(move || worker.run(first_check))?;
        Ok(Self { shared })
    }

    pub fn state(&self) -> UpdateState {
        self.shared.lock().state.clone()
    }

    /// "Check for updates". A check that already runs answers it.
    pub fn check_now(&self) {
        let mut inner = self.shared.lock();
        if matches!(
            inner.state,
            UpdateState::Downloading { .. }
                | UpdateState::Ready { .. }
                | UpdateState::Installing { .. }
        ) {
            return;
        }
        inner.asked = true;
        inner.state = UpdateState::Checking;
        drop(inner);
        self.shared.changed.notify_all();
    }

    /// "Restart to update". Returns whether an update is being installed now.
    pub fn restart_to_update(&self) -> bool {
        let mut inner = self.shared.lock();
        let UpdateState::Ready { version, .. } = &inner.state else {
            return false;
        };
        inner.state = UpdateState::Installing {
            version: version.clone(),
        };
        inner.install = true;
        drop(inner);
        self.shared.changed.notify_all();
        true
    }

    pub fn settings_changed(&self, settings: UpdateSettings) {
        let mut inner = self.shared.lock();
        if inner.settings == settings {
            return;
        }
        let installing = matches!(inner.state, UpdateState::Installing { .. });
        if inner.settings.channel != settings.channel && !installing {
            inner.generation += 1;
            inner.asked = false;
            inner.staged = None;
            inner.state = UpdateState::Idle;
        }
        inner.settings = settings;
        drop(inner);
        self.shared.changed.notify_all();
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.changed.notify_all();
    }
}

struct Worker<W> {
    shared: Arc<Shared>,
    work: W,
    dev_build: bool,
}

impl<W: UpdateWork> Worker<W> {
    fn run(self, first_check: Duration) {
        self.work.clean_up();
        let started = Instant::now();
        let mut next_automatic = first_check;
        let mut failures = 0;
        while let Some(job) = self.next_job(started, next_automatic) {
            match job {
                Job::Check {
                    channel,
                    generation,
                } => {
                    let answered = self.check(channel, generation);
                    failures = if answered { 0 } else { failures + 1 };
                    next_automatic = started.elapsed() + next_check_after(failures);
                }
                Job::Install(staged) => self.install(&staged),
            }
            self.work.changed();
        }
    }

    /// Sleeps until there is something to do. `None` when quitting.
    fn next_job(&self, started: Instant, next_automatic: Duration) -> Option<Job> {
        let mut inner = self.shared.lock();
        loop {
            if inner.quit {
                return None;
            }
            if std::mem::take(&mut inner.install)
                && let Some(staged) = &inner.staged
            {
                return Some(Job::Install(staged.clone()));
            }
            let step = next_step(&Situation {
                now: started.elapsed(),
                next_automatic,
                settings: inner.settings,
                dev_build: self.dev_build,
                asked: inner.asked,
                dictating: self.work.is_dictating(),
            });
            match step {
                Step::Check => {
                    return Some(Job::Check {
                        channel: inner.settings.channel,
                        generation: inner.generation,
                    });
                }
                Step::Sleep(time) => inner = self.shared.sleep(inner, time),
            }
        }
    }

    /// Whether what a check of `generation` found is still wanted.
    fn is_current(inner: &Inner, generation: u64) -> bool {
        inner.generation == generation && !inner.install && !inner.quit
    }

    /// Checks, and downloads what it found. Returns whether the check got an answer.
    fn check(&self, channel: UpdateChannel, generation: u64) -> bool {
        let outcome = self.work.check(channel);
        let answered = outcome.is_ok();
        self.act_on(outcome, generation);
        answered
    }

    fn act_on(&self, outcome: Result<CheckOutcome, UpdateError>, generation: u64) {
        let mut inner = self.shared.lock();
        if !Self::is_current(&inner, generation) {
            return;
        }
        // Losing the network tells us nothing about an installer we already have.
        let answer = match outcome {
            Ok(answer) => answer,
            Err(err) => return self.failed(inner, None, "check", &err),
        };
        if let (Some(staged), CheckOutcome::Available(update)) = (&inner.staged, &answer)
            && staged.channel == update.channel
            && staged.build == update.build
            && staged.size == update.asset.size
            && staged.sha256.eq_ignore_ascii_case(&update.asset.sha256)
        {
            inner.asked = false;
            return;
        }
        // A new, verified answer can withdraw or replace a download, even at the same build number.
        if inner.staged.take().is_some() {
            inner.state = UpdateState::Idle;
        }
        let update = match answer {
            CheckOutcome::Available(update) => update,
            CheckOutcome::UpToDate | CheckOutcome::NoAssetForPlatform { .. } => {
                inner.asked = false;
                inner.state = UpdateState::UpToDate;
                return;
            }
            CheckOutcome::UnsupportedSchema { .. } => {
                inner.asked = false;
                inner.state = UpdateState::NewerFormat;
                return;
            }
        };
        drop(inner);

        let can_install = self.work.can_install();
        let mut inner = self.shared.lock();
        if can_install {
            while Self::is_current(&inner, generation) && self.work.is_dictating() {
                inner = self.shared.sleep(inner, DICTATION_RETRY);
            }
        }
        if !Self::is_current(&inner, generation) {
            return;
        }
        if !can_install {
            inner.asked = false;
            inner.state = UpdateState::Elsewhere {
                version: update.version,
            };
            return;
        }
        let downloading = UpdateState::Downloading {
            version: update.version.clone(),
        };
        let before = std::mem::replace(&mut inner.state, downloading);
        drop(inner);
        self.work.changed();

        let downloaded = self.work.download(&update);
        let mut inner = self.shared.lock();
        if !Self::is_current(&inner, generation) {
            return;
        }
        match downloaded {
            Ok(staged) => {
                inner.asked = false;
                inner.state = UpdateState::Ready {
                    version: staged.version.clone(),
                    problem: None,
                };
                inner.staged = Some(staged);
                drop(inner);
                self.work.log("downloaded an update");
            }
            Err(err) => self.failed(inner, Some(before), "download", &err),
        }
    }

    /// Shows a failure the user waits for. One nobody asked for only goes to the log, and the
    /// menu says again what it said `before`.
    fn failed(
        &self,
        mut inner: MutexGuard<'_, Inner>,
        before: Option<UpdateState>,
        what: &str,
        err: &UpdateError,
    ) {
        if std::mem::take(&mut inner.asked) {
            inner.state = check_failed(err);
        } else if let Some(before) = before {
            inner.state = before;
        }
        drop(inner);
        self.work.log(&format!("{what} failed: {err}"));
    }

    fn install(&self, staged: &StagedUpdate) {
        let why = self.work.install(staged);
        let problem = match why {
            NotInstalled::DictationWaits => Some(DICTATION_WAITS),
            NotInstalled::NotStarted => Some(SETUP_NOT_STARTED),
            NotInstalled::SetupFailed => Some(SETUP_FAILED),
            NotInstalled::DownloadChanged => None,
        };
        let mut inner = self.shared.lock();
        inner.state = if problem.is_some() {
            UpdateState::Ready {
                version: staged.version.clone(),
                problem,
            }
        } else {
            inner.staged = None;
            UpdateState::Failed(DOWNLOAD_CHANGED.to_owned())
        };
        drop(inner);
        self.work.install_ended(why);
    }
}

enum Job {
    Check {
        channel: UpdateChannel,
        generation: u64,
    },
    Install(StagedUpdate),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_model::{DAILY_INTERVAL, INITIAL_DELAY, failure_words};
    use inflect_core::BuildChannel;
    use inflect_update::Asset;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    // Failure modes covered:
    // 1. A check that nobody asked for shows its failure, or takes a ready update away; one the
    //    user asked for hides it.
    // 2. A check or a download starts during a dictation, or is dropped instead of waiting.
    // 3. A dev build, or a build with automatic checks off, contacts the feed on its own.
    // 4. What the old channel offered shows, or is installed, after the channel changed.
    // 5. Setup starts without "Restart to update", or twice.
    // 6. An install that did not happen leaves the menu at "Installing…", or takes a good
    //    download away, or keeps a damaged one.
    // 7. Reading the state, asking and quitting wait for a network that does not answer.
    // 8. A copy that setup would not replace downloads the update.

    const PATIENCE: Duration = Duration::from_secs(3);
    const NEVER: Duration = Duration::from_secs(3600);

    #[derive(Default)]
    struct Calls {
        log: Vec<String>,
        checks: VecDeque<Result<CheckOutcome, UpdateError>>,
        downloads: VecDeque<Result<(), UpdateError>>,
        installs: VecDeque<NotInstalled>,
    }

    #[derive(Clone)]
    struct Fake {
        calls: Arc<(Mutex<Calls>, Condvar)>,
        /// Checks wait while this is false.
        network: Arc<(Mutex<bool>, Condvar)>,
        dictating: Arc<AtomicBool>,
        installed: bool,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                calls: Arc::default(),
                network: Arc::new((Mutex::new(true), Condvar::new())),
                dictating: Arc::default(),
                installed: true,
            }
        }

        fn on_check(&self, outcome: Result<CheckOutcome, UpdateError>) {
            self.calls.0.lock().unwrap().checks.push_back(outcome);
        }

        fn note(&self, call: String) {
            self.calls.0.lock().unwrap().log.push(call);
            self.calls.1.notify_all();
        }

        fn log(&self) -> Vec<String> {
            self.calls.0.lock().unwrap().log.clone()
        }

        /// Waits until `call` was made `times` times.
        fn wait_for(&self, call: &str, times: usize) {
            let calls = self.calls.0.lock().unwrap();
            let made = |calls: &Calls| calls.log.iter().filter(|c| c.as_str() == call).count();
            let (calls, waited) = self
                .calls
                .1
                .wait_timeout_while(calls, PATIENCE, |calls| made(calls) < times)
                .unwrap();
            assert!(!waited.timed_out(), "no {call} in {:?}", calls.log);
        }

        fn set_network(&self, answers: bool) {
            *self.network.0.lock().unwrap() = answers;
            self.network.1.notify_all();
        }
    }

    impl UpdateWork for Fake {
        fn clean_up(&self) {
            self.note("clean up".to_owned());
        }

        fn check(&self, channel: UpdateChannel) -> Result<CheckOutcome, UpdateError> {
            self.note(format!("check {channel}"));
            let answers = self.network.0.lock().unwrap();
            drop(self.network.1.wait_while(answers, |answers| !*answers));
            self.calls
                .0
                .lock()
                .unwrap()
                .checks
                .pop_front()
                .unwrap_or(Ok(CheckOutcome::UpToDate))
        }

        fn download(&self, update: &AvailableUpdate) -> Result<StagedUpdate, UpdateError> {
            self.note(format!("download {}", update.version));
            let next = self.calls.0.lock().unwrap().downloads.pop_front();
            next.unwrap_or(Ok(())).map(|()| StagedUpdate {
                channel: update.channel,
                version: update.version.clone(),
                build: update.build,
                commit: update.commit.clone(),
                notes_url: update.notes_url.clone(),
                asset_path: PathBuf::from("setup.exe"),
                size: update.asset.size,
                sha256: update.asset.sha256.clone(),
            })
        }

        fn can_install(&self) -> bool {
            self.installed
        }

        fn install(&self, staged: &StagedUpdate) -> NotInstalled {
            self.note(format!("install {}", staged.version));
            let answers = self.network.0.lock().unwrap();
            drop(self.network.1.wait_while(answers, |answers| !*answers));
            let next = self.calls.0.lock().unwrap().installs.pop_front();
            next.expect("an install was expected")
        }

        fn install_ended(&self, _why: NotInstalled) {
            self.note("install ended".to_owned());
        }

        fn is_dictating(&self) -> bool {
            self.dictating.load(Ordering::SeqCst)
        }

        fn log(&self, _message: &str) {
            self.note("log".to_owned());
        }
    }

    fn update(version: &str, build: u64) -> CheckOutcome {
        CheckOutcome::Available(AvailableUpdate {
            channel: UpdateChannel::Stable,
            version: version.to_owned(),
            build,
            commit: "0".repeat(40),
            published: "2026-12-21T00:00:00Z".to_owned(),
            notes_url: "https://example.invalid".to_owned(),
            asset: Asset {
                url: "https://example.invalid/setup.exe".to_owned(),
                size: 1,
                sha256: "0".repeat(64),
            },
            asset_filename: "setup.exe".to_owned(),
        })
    }

    fn settings(channel: UpdateChannel) -> UpdateSettings {
        UpdateSettings {
            channel,
            auto_check: true,
        }
    }

    fn build(channel: BuildChannel) -> BuildInfo {
        BuildInfo {
            version: "0.1.0",
            build: 1,
            channel,
        }
    }

    fn updater(work: &Fake, first_check: Duration) -> Updater {
        Updater::spawn(
            work.clone(),
            build(BuildChannel::Stable),
            settings(UpdateChannel::Stable),
            first_check,
        )
        .unwrap()
    }

    fn worker(work: Fake) -> Worker<Fake> {
        Worker {
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    state: UpdateState::Idle,
                    staged: None,
                    settings: settings(UpdateChannel::Stable),
                    asked: false,
                    install: false,
                    generation: 0,
                    quit: false,
                }),
                changed: Condvar::new(),
            }),
            work,
            dev_build: false,
        }
    }

    fn wait_for_state(updater: &Updater, expected: &UpdateState) {
        let deadline = Instant::now() + PATIENCE;
        while updater.state() != *expected {
            assert!(
                Instant::now() < deadline,
                "{:?} never became {expected:?}",
                updater.state()
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn ready(version: &str, problem: Option<&'static str>) -> UpdateState {
        UpdateState::Ready {
            version: version.to_owned(),
            problem,
        }
    }

    #[test]
    fn an_update_found_on_its_own_is_downloaded_and_installed_only_when_asked() {
        let work = Fake::new();
        work.on_check(Ok(update("0.2.0", 2)));
        work.calls
            .0
            .lock()
            .unwrap()
            .installs
            .push_back(NotInstalled::SetupFailed);
        let updater = updater(&work, Duration::ZERO);
        work.wait_for("log", 1);
        assert_eq!(updater.state(), ready("0.2.0", None));
        assert_eq!(
            work.log(),
            ["clean up", "check stable", "download 0.2.0", "log"]
        );

        work.set_network(false);
        assert!(updater.restart_to_update());
        assert!(!updater.restart_to_update(), "it installs once");
        work.set_network(true);
        work.wait_for("install ended", 1);
        assert_eq!(updater.state(), ready("0.2.0", Some(SETUP_FAILED)));
        assert_eq!(work.log()[4..], ["install 0.2.0", "install ended"]);
    }

    #[test]
    fn a_recheck_keeps_only_an_update_still_offered_by_the_feed() {
        let newer = CheckOutcome::UnsupportedSchema {
            schema: 99,
            releases_url: String::new(),
        };
        let removed = CheckOutcome::NoAssetForPlatform {
            version: "0.2.0".into(),
            build: 2,
            notes_url: String::new(),
        };
        for (answer, expected) in [
            (CheckOutcome::UpToDate, UpdateState::UpToDate),
            (removed, UpdateState::UpToDate),
            (newer, UpdateState::NewerFormat),
            (update("0.2.0", 2), ready("0.2.0", None)),
        ] {
            let work = Fake::new();
            work.on_check(Ok(update("0.2.0", 2)));
            work.on_check(Err(UpdateError::Network("offline".into())));
            work.on_check(Ok(answer));
            let worker = worker(work);
            assert!(worker.check(UpdateChannel::Stable, 0));
            assert!(!worker.check(UpdateChannel::Stable, 0));
            assert_eq!(worker.shared.lock().state, ready("0.2.0", None));

            worker.shared.lock().asked = true;
            assert!(worker.check(UpdateChannel::Stable, 0));
            let inner = worker.shared.lock();
            assert_eq!(inner.state, expected);
            assert_eq!(
                inner.staged.is_some(),
                matches!(expected, UpdateState::Ready { .. })
            );
            assert!(!inner.asked, "it would check again at once");
        }
    }

    #[test]
    fn a_replaced_installer_cannot_be_started_if_its_replacement_failed() {
        let work = Fake::new();
        let mut changed = update("0.2.0", 2);
        if let CheckOutcome::Available(update) = &mut changed {
            update.asset.sha256 = "1".repeat(64);
        }
        work.on_check(Ok(update("0.2.0", 2)));
        work.on_check(Ok(changed));
        let worker = worker(work.clone());
        worker.check(UpdateChannel::Stable, 0);
        work.calls
            .0
            .lock()
            .unwrap()
            .downloads
            .push_back(Err(UpdateError::Network("offline".into())));
        worker.check(UpdateChannel::Stable, 0);
        let inner = worker.shared.lock();
        assert_eq!(inner.state, UpdateState::Idle);
        assert!(inner.staged.is_none());
    }

    #[test]
    fn each_install_that_did_not_happen_says_why_and_only_a_damaged_download_is_dropped() {
        for (why, state) in [
            (
                NotInstalled::DictationWaits,
                ready("0.2.0", Some(DICTATION_WAITS)),
            ),
            (
                NotInstalled::NotStarted,
                ready("0.2.0", Some(SETUP_NOT_STARTED)),
            ),
            (
                NotInstalled::DownloadChanged,
                UpdateState::Failed(DOWNLOAD_CHANGED.to_owned()),
            ),
        ] {
            let work = Fake::new();
            work.on_check(Ok(update("0.2.0", 2)));
            work.calls.0.lock().unwrap().installs.push_back(why);
            let updater = updater(&work, Duration::ZERO);
            wait_for_state(&updater, &ready("0.2.0", None));
            updater.restart_to_update();
            work.wait_for("install ended", 1);
            assert_eq!(updater.state(), state);
        }
    }

    // Failure mode: something holds setup up for ever, and the shortcut stays off.
    #[test]
    fn a_setup_that_never_ends_is_ended_unless_onset_closes() {
        let program = |secs: &str| {
            let (name, args) = if cfg!(windows) {
                ("ping", vec!["-n", secs, "127.0.0.1"])
            } else {
                ("sleep", vec![secs])
            };
            std::process::Command::new(name)
                .args(args)
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let limit = Duration::from_millis(200);

        let started = Instant::now();
        let mut stuck = program("60");
        assert!(
            wait_for_setup(&mut stuck, limit, || false)
                .unwrap()
                .is_none()
        );
        assert!(started.elapsed() < Duration::from_secs(30));
        assert!(stuck.try_wait().unwrap().is_some(), "it runs no more");

        // `ping -n 1` ends at once, so Windows needs 2.
        let mut slow = program(if cfg!(windows) { "2" } else { "1" });
        let ended = wait_for_setup(&mut slow, limit, || true).unwrap();
        assert!(ended.is_some_and(|status| status.success()));
    }

    #[test]
    fn a_failure_shows_only_when_the_user_asked() {
        let error = || UpdateError::Network("down".to_owned());
        let work = Fake::new();
        work.set_network(false);
        work.on_check(Err(error()));
        let updater = updater(&work, Duration::ZERO);
        work.wait_for("check stable", 1);
        assert_eq!(updater.state(), UpdateState::Idle);
        work.set_network(true);
        work.wait_for("log", 1);
        assert_eq!(updater.state(), UpdateState::Idle);

        work.on_check(Err(error()));
        updater.check_now();
        let failed = check_failed(&error());
        wait_for_state(&updater, &failed);
        assert_eq!(
            failed,
            UpdateState::Failed(format!("Could not check: {}", failure_words(&error())))
        );
    }

    #[test]
    fn asking_during_a_check_makes_its_failure_show() {
        let work = Fake::new();
        work.set_network(false);
        work.on_check(Err(UpdateError::InvalidSignature));
        let updater = updater(&work, Duration::ZERO);
        work.wait_for("check stable", 1);
        updater.check_now();
        assert_eq!(updater.state(), UpdateState::Checking);
        work.set_network(true);
        work.wait_for("log", 1);
        assert_eq!(
            updater.state(),
            check_failed(&UpdateError::InvalidSignature)
        );
        assert_eq!(work.log(), ["clean up", "check stable", "log"]);
    }

    #[test]
    fn a_download_that_fails_on_its_own_is_quiet_and_one_asked_for_is_not() {
        let damaged = || UpdateError::TruncatedDownload {
            expected: 2,
            actual: 1,
        };
        for asked in [false, true] {
            let work = Fake::new();
            work.on_check(Ok(update("0.2.0", 2)));
            work.calls
                .0
                .lock()
                .unwrap()
                .downloads
                .push_back(Err(damaged()));
            let updater = updater(&work, if asked { NEVER } else { Duration::ZERO });
            if asked {
                updater.check_now();
            }
            work.wait_for("log", 1);
            let expected = if asked {
                check_failed(&damaged())
            } else {
                UpdateState::Idle
            };
            assert_eq!(updater.state(), expected);
        }
    }

    #[test]
    fn a_dictation_holds_up_the_check_and_the_download() {
        let work = Fake::new();
        work.dictating.store(true, Ordering::SeqCst);
        work.on_check(Ok(update("0.2.0", 2)));
        let updater = updater(&work, NEVER);
        updater.check_now();
        thread::sleep(Duration::from_millis(50));
        assert_eq!(work.log(), ["clean up"]);
        assert_eq!(updater.state(), UpdateState::Checking);

        work.set_network(false);
        work.dictating.store(false, Ordering::SeqCst);
        updater.shared.changed.notify_all();
        work.wait_for("check stable", 1);
        work.dictating.store(true, Ordering::SeqCst);
        work.set_network(true);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(work.log(), ["clean up", "check stable"]);

        work.dictating.store(false, Ordering::SeqCst);
        updater.shared.changed.notify_all();
        wait_for_state(&updater, &ready("0.2.0", None));
    }

    #[test]
    fn a_dev_build_and_automatic_checks_off_check_only_when_asked() {
        let off = UpdateSettings {
            channel: UpdateChannel::Stable,
            auto_check: false,
        };
        for (channel, settings) in [
            (BuildChannel::Dev, settings(UpdateChannel::Stable)),
            (BuildChannel::Stable, off),
        ] {
            let work = Fake::new();
            let updater =
                Updater::spawn(work.clone(), build(channel), settings, Duration::ZERO).unwrap();
            work.wait_for("clean up", 1);
            thread::sleep(Duration::from_millis(50));
            assert_eq!(work.log(), ["clean up"]);
            updater.check_now();
            wait_for_state(&updater, &UpdateState::UpToDate);
        }
    }

    #[test]
    fn another_channel_drops_what_the_old_one_offered() {
        let work = Fake::new();
        work.on_check(Ok(update("0.2.0", 2)));
        work.on_check(Ok(update("0.3.0", 3)));
        let updater = updater(&work, Duration::ZERO);
        wait_for_state(&updater, &ready("0.2.0", None));
        updater.settings_changed(settings(UpdateChannel::Nightly));
        assert_eq!(updater.state(), UpdateState::Idle);
        assert!(!updater.restart_to_update());

        // A check of the channel left behind, still waiting for its answer.
        work.set_network(false);
        updater.check_now();
        work.wait_for("check nightly", 1);
        updater.settings_changed(settings(UpdateChannel::Stable));
        work.set_network(true);
        updater.check_now();
        wait_for_state(&updater, &UpdateState::UpToDate);
        assert!(!work.log().contains(&"download 0.3.0".to_owned()));
    }

    #[test]
    fn a_copy_setup_would_not_replace_downloads_nothing() {
        let mut work = Fake::new();
        work.installed = false;
        work.on_check(Ok(update("0.2.0", 2)));
        let updater = updater(&work, Duration::ZERO);
        let version = "0.2.0".to_owned();
        wait_for_state(&updater, &UpdateState::Elsewhere { version });
        assert_eq!(work.log(), ["clean up", "check stable"]);
        assert!(!updater.restart_to_update());
    }

    #[test]
    fn a_network_that_does_not_answer_holds_up_neither_the_menu_nor_quitting() {
        let work = Fake::new();
        work.set_network(false);
        let updater = updater(&work, Duration::ZERO);
        work.wait_for("check stable", 1);
        let started = Instant::now();
        updater.check_now();
        let _ = updater.state();
        updater.settings_changed(settings(UpdateChannel::Nightly));
        drop(updater);
        assert!(started.elapsed() < Duration::from_secs(1));
        work.set_network(true);
    }

    #[test]
    fn a_check_says_whether_it_got_an_answer() {
        let work = Fake::new();
        let offline = Err(UpdateError::Network("down".to_owned()));
        work.on_check(offline);
        let worker = worker(work);
        assert!(!worker.check(UpdateChannel::Stable, 0));
        assert!(worker.check(UpdateChannel::Stable, 0));
    }

    #[test]
    fn the_first_check_waits_and_the_next_one_is_a_day_later() {
        assert!(INITIAL_DELAY > Duration::ZERO && DAILY_INTERVAL > INITIAL_DELAY);
        let work = Fake::new();
        let updater = updater(&work, Duration::from_millis(100));
        work.wait_for("clean up", 1);
        assert_eq!(work.log(), ["clean up"]);
        wait_for_state(&updater, &UpdateState::UpToDate);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(work.log(), ["clean up", "check stable"]);
    }
}
