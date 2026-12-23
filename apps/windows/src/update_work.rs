//! The updater's Win32 and network side: the shipped feed, the staging folder, and setup.

use crate::observer::{QueuedEvent, UiMailbox};
use crate::presenter::AppEvent;
use crate::process::append_shell_log;
use crate::shutdown::ShutdownController;
use crate::update_model::is_installed_copy;
use crate::updater::{NotInstalled, UpdateWork, wait_for_setup};
use inflect_core::{BuildInfo, FailureKind, FailureReason, UpdateChannel};
use inflect_engine::Engine;
use inflect_update::{
    AvailableUpdate, CheckOutcome, StagedUpdate, UpdateError, check_for_update, download_update,
    remove_stale_staged_files, verify_staged,
};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Threading::{
    DETACHED_PROCESS, GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
    THREAD_MODE_BACKGROUND_END,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath};

/// Setup takes seconds. This is for one that something holds up, while the shortcut is off.
const SETUP_LIMIT: Duration = Duration::from_secs(120);

/// The feed Onset asks and the build that asks it. The shipped app knows only GitHub and the
/// release key.
pub struct UpdateSource {
    pub build: BuildInfo,
    /// How long setup may take until it asks Onset to quit.
    pub setup_limit: Duration,
    #[cfg(feature = "test-updates")]
    pub policy: Option<inflect_update::UpdatePolicy>,
}

impl UpdateSource {
    pub fn shipped() -> Self {
        Self {
            build: BuildInfo::current(),
            setup_limit: SETUP_LIMIT,
            #[cfg(feature = "test-updates")]
            policy: None,
        }
    }

    fn check(&self, channel: UpdateChannel) -> Result<CheckOutcome, UpdateError> {
        #[cfg(feature = "test-updates")]
        if let Some(policy) = &self.policy {
            let platform = inflect_update::current_platform();
            return inflect_update::check_for_update_with_policy(
                channel, self.build, platform, policy,
            );
        }
        check_for_update(channel, self.build)
    }

    fn download(
        &self,
        update: &AvailableUpdate,
        staging: &Path,
    ) -> Result<StagedUpdate, UpdateError> {
        #[cfg(feature = "test-updates")]
        if let Some(policy) = &self.policy {
            return inflect_update::download_update_with_policy(
                update, staging, self.build, policy,
            );
        }
        download_update(update, staging, self.build)
    }
}

pub(crate) struct WindowsUpdateWork {
    pub(crate) source: UpdateSource,
    pub(crate) engine: Engine,
    pub(crate) dictating: Arc<AtomicBool>,
    pub(crate) mailbox: Arc<UiMailbox>,
    pub(crate) shutdown: Arc<ShutdownController>,
    pub(crate) origin: Instant,
}

impl WindowsUpdateWork {
    fn staging(&self) -> PathBuf {
        self.engine.paths().updates_dir().join("staging")
    }
}

impl UpdateWork for WindowsUpdateWork {
    fn clean_up(&self) {
        let _background = BackgroundPriority::begin();
        remove_stale_staged_files(&self.staging(), self.source.build);
    }

    fn check(&self, channel: UpdateChannel) -> Result<CheckOutcome, UpdateError> {
        let _background = BackgroundPriority::begin();
        self.source.check(channel)
    }

    fn download(&self, update: &AvailableUpdate) -> Result<StagedUpdate, UpdateError> {
        let _background = BackgroundPriority::begin();
        self.source.download(update, &self.staging())
    }

    fn can_install(&self) -> bool {
        // In full, so that a short name or a junction does not hide the folder.
        let exe = std::env::current_exe().and_then(fs::canonicalize);
        let local = local_app_data().and_then(fs::canonicalize);
        matches!((exe, local), (Ok(exe), Ok(local)) if is_installed_copy(&exe, &local))
    }

    fn install(&self, staged: &StagedUpdate) -> NotInstalled {
        // From here until setup has ended, nobody can write, replace or delete the file. Setup
        // opens it again while it runs, to read what it installs.
        let held = match hold(&staged.asset_path) {
            Ok(held) => held,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                self.log("the downloaded update is gone");
                return NotInstalled::DownloadChanged;
            }
            Err(err) => {
                self.log(&format!("could not open the downloaded update: {err}"));
                return NotInstalled::NotStarted;
            }
        };
        if let Err(err) = verify_staged(staged) {
            self.log(&format!("the downloaded update was refused: {err}"));
            drop(held);
            let _ = fs::remove_file(&staged.asset_path);
            return NotInstalled::DownloadChanged;
        }
        // From here on no dictation can start.
        match self.engine.stop_if_nothing_waits() {
            Ok(true) => {}
            Ok(false) => return NotInstalled::DictationWaits,
            Err(err) => {
                self.log(&format!("could not turn the shortcut off: {err}"));
                return NotInstalled::NotStarted;
            }
        }
        if self.shutdown.is_started() {
            return NotInstalled::NotStarted;
        }
        // Setup unpacks, asks Onset to quit, waits for it, and starts the new one.
        let started = Command::new(&staged.asset_path)
            .arg("/S")
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_PROCESS)
            .spawn();
        let mut setup = match started {
            Ok(setup) => setup,
            Err(err) => {
                self.log(&format!("could not start setup: {err}"));
                return NotInstalled::NotStarted;
            }
        };
        self.log(&format!("started setup of {}", staged.version));
        // Onset ends before setup does, unless setup gives up.
        let ended = wait_for_setup(&mut setup, self.source.setup_limit, || {
            self.shutdown.is_started()
        });
        drop(held);
        self.log(&match ended {
            Ok(None) => "setup took too long and was ended".to_owned(),
            ended => format!("setup ended and Onset still runs: {ended:?}"),
        });
        NotInstalled::SetupFailed
    }

    fn install_ended(&self, why: NotInstalled) {
        self.mailbox.push(QueuedEvent {
            event: AppEvent::UpdateNotInstalled {
                shortcut_off: why.shortcut_off(),
            },
            at: self.origin.elapsed(),
        });
    }

    fn is_dictating(&self) -> bool {
        self.dictating.load(Ordering::Acquire)
    }

    /// The window shows the state too. The event only wakes the thread that tells it.
    fn changed(&self) {
        self.mailbox.push(QueuedEvent {
            event: AppEvent::UpdateChanged,
            at: self.origin.elapsed(),
        });
    }

    fn log(&self, message: &str) {
        let paths = self.engine.paths();
        // Takes home folders and signed addresses out.
        let reason = FailureReason::new_with_homes(
            FailureKind::Other,
            message,
            &[paths.root(), paths.local_root()],
        );
        append_shell_log(Some(&paths.logs_dir()), "update", reason.detail());
    }
}

/// Opens `path` so that others can read and run it and do nothing else with it, also when it is
/// a link, whose target could change.
fn hold(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// The folder setup installs below, from the same place setup asks.
fn local_app_data() -> io::Result<PathBuf> {
    let mut raw: *mut u16 = ptr::null_mut();
    // SAFETY: `raw` receives a NUL-terminated path that this function frees, also on failure.
    unsafe {
        let result = SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, ptr::null_mut(), &mut raw);
        let path = (result >= 0 && !raw.is_null()).then(|| {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
                raw, len,
            )))
        });
        CoTaskMemFree(raw.cast());
        path.ok_or_else(|| io::Error::from_raw_os_error(result))
    }
}

/// Gives this thread's processor, disk and memory use way to everything else while it lives.
pub(crate) struct BackgroundPriority;

impl BackgroundPriority {
    pub(crate) fn begin() -> Self {
        // SAFETY: Changes the calling thread only. A failure leaves the normal priority.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
        }
        Self
    }
}

impl Drop for BackgroundPriority {
    fn drop(&mut self) {
        // SAFETY: Ends what `begin` started on the same thread.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure mode: between the check and the start of setup, another program swaps the file.
    #[test]
    fn nobody_can_change_a_file_that_is_held() {
        let dir = std::env::temp_dir().join(format!("onset-held-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (path, other) = (dir.join("setup.exe"), dir.join("other.exe"));
        fs::write(&path, "checked").unwrap();
        fs::write(&other, "swapped").unwrap();

        let held = hold(&path).unwrap();
        assert!(fs::write(&path, "swapped").is_err());
        assert!(fs::rename(&other, &path).is_err());
        assert!(fs::rename(&path, dir.join("moved.exe")).is_err());
        assert!(fs::remove_file(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"checked");

        drop(held);
        fs::rename(&other, &path).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn windows_names_the_local_app_data_folder() {
        assert!(local_app_data().unwrap().is_absolute());
    }
}
