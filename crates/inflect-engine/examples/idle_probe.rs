use inflect_core::{
    AudioLevel, DataPaths, DownloadProgress, EngineObserver, EngineStatus, HistoryEntry,
    HotkeyBinding, HotkeyEvent, HotkeyListener, InflectError, ModeId, PasteBehavior,
    RecordingTrigger, Result, WarmPolicy,
};
use inflect_engine::{Engine, EngineAdapters, HelperPids};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct IdleHotkeyListener;

impl HotkeyListener for IdleHotkeyListener {
    fn start(
        &mut self,
        _binding: &HotkeyBinding,
        _callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        Ok(())
    }

    fn update_binding(&mut self, _binding: &HotkeyBinding) -> Result<()> {
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        Ok(())
    }
}

struct DoneObserver {
    state: Mutex<(bool, Option<String>)>,
    cvar: Condvar,
}

impl DoneObserver {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new((false, None)),
            cvar: Condvar::new(),
        })
    }

    fn wait(&self, timeout: Duration) -> Option<String> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.state.lock().unwrap();
        while !guard.0 {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (next, _) = self.cvar.wait_timeout(guard, deadline - now).unwrap();
            guard = next;
        }
        guard.1.clone()
    }
}

impl EngineObserver for DoneObserver {
    fn on_status_changed(&self, _status: EngineStatus) {}
    fn on_audio_level(&self, _level: AudioLevel) {}
    fn on_partial_text(&self, _text: String) {}
    fn on_dictation_finished(&self, entry: HistoryEntry) {
        let mut guard = self.state.lock().unwrap();
        guard.0 = true;
        guard.1 = Some(entry.final_text);
        self.cvar.notify_all();
    }
    fn on_download_progress(&self, _progress: DownloadProgress) {}
    fn on_error(&self, error: InflectError) {
        eprintln!("idle_probe observer error: {error}");
    }
}

#[cfg(unix)]
fn self_rusage() -> libc::rusage {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    unsafe {
        libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr());
        usage.assume_init()
    }
}

#[cfg(unix)]
fn timeval_us(tv: libc::timeval) -> i64 {
    tv.tv_sec * 1_000_000 + i64::from(tv.tv_usec)
}

#[cfg(target_os = "macos")]
fn self_footprint_bytes() -> Option<(u64, u64, u64)> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    let rc = unsafe {
        libc::proc_pid_rusage(
            std::process::id() as i32,
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr() as *mut libc::rusage_info_t,
        )
    };
    if rc != 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    Some((
        info.ri_resident_size,
        info.ri_phys_footprint,
        info.ri_lifetime_max_phys_footprint,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HelperExitStatus {
    NotObserved,
    Exited,
    StillRunning,
    Unknown,
}

impl HelperExitStatus {
    const fn as_str(self) -> &'static str {
        match self {
            Self::NotObserved => "not_observed",
            Self::Exited => "exited",
            Self::StillRunning => "still_running",
            Self::Unknown => "unknown",
        }
    }

    const fn is_confirmed_gone(self) -> bool {
        matches!(self, Self::NotObserved | Self::Exited)
    }
}

struct ProbeHome {
    path: PathBuf,
    owned_by_probe: bool,
}

impl ProbeHome {
    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ProbeHome {
    fn drop(&mut self) {
        if self.owned_by_probe {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn prepare_probe_home(
    env_home: Option<OsString>,
    temp_dir: &Path,
    pid: u32,
    nanos: u128,
) -> std::io::Result<ProbeHome> {
    if let Some(raw) =
        env_home.filter(|v| !v.is_empty() && !v.to_str().is_some_and(|s| s.trim().is_empty()))
    {
        let path = PathBuf::from(raw);
        fs::create_dir_all(&path)?;
        return Ok(ProbeHome {
            path,
            owned_by_probe: false,
        });
    }

    fs::create_dir_all(temp_dir)?;
    for attempt in 0..64u32 {
        let name = if attempt == 0 {
            format!("inflect-idle-probe-{pid}-{nanos}")
        } else {
            format!("inflect-idle-probe-{pid}-{nanos}-{attempt}")
        };
        let candidate = temp_dir.join(name);
        match fs::create_dir(&candidate) {
            Ok(()) => {
                return Ok(ProbeHome {
                    path: candidate,
                    owned_by_probe: true,
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate unique temp INFLECT_HOME",
    ))
}

#[cfg(unix)]
fn classify_unix_kill(rc: i32, errno: Option<i32>) -> HelperExitStatus {
    if rc == 0 || errno == Some(libc::EPERM) {
        HelperExitStatus::StillRunning
    } else if errno == Some(libc::ESRCH) {
        HelperExitStatus::Exited
    } else {
        HelperExitStatus::Unknown
    }
}

#[cfg(unix)]
fn check_unix_helper_exit(pid: Option<u32>) -> HelperExitStatus {
    let Some(pid) = pid else {
        return HelperExitStatus::NotObserved;
    };
    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
    let errno = if rc == 0 {
        None
    } else {
        std::io::Error::last_os_error().raw_os_error()
    };
    classify_unix_kill(rc, errno)
}

#[cfg(any(test, windows))]
const WIN32_WAIT_OBJECT_0: u32 = 0x0000_0000;
#[cfg(any(test, windows))]
const WIN32_WAIT_TIMEOUT: u32 = 0x0000_0102;

#[cfg(windows)]
const _: () = {
    assert!(WIN32_WAIT_OBJECT_0 == windows_sys::Win32::Foundation::WAIT_OBJECT_0);
    assert!(WIN32_WAIT_TIMEOUT == windows_sys::Win32::Foundation::WAIT_TIMEOUT);
};

#[cfg(any(test, windows))]
const fn classify_windows_wait(wait_result: u32) -> HelperExitStatus {
    match wait_result {
        WIN32_WAIT_OBJECT_0 => HelperExitStatus::Exited,
        WIN32_WAIT_TIMEOUT => HelperExitStatus::StillRunning,
        _ => HelperExitStatus::Unknown,
    }
}

#[cfg(any(test, windows))]
enum TrackedProcess<H> {
    NotObserved,
    OpenFailed,
    Open(H),
}

#[cfg(any(test, windows))]
impl<H> TrackedProcess<H> {
    fn observe(pid: Option<u32>, open: impl FnOnce(u32) -> Option<H>) -> Self {
        match pid {
            None => Self::NotObserved,
            Some(pid) => match open(pid) {
                Some(handle) => Self::Open(handle),
                None => Self::OpenFailed,
            },
        }
    }

    fn poll_exit(&self, wait_zero: impl FnOnce(&H) -> u32) -> HelperExitStatus {
        match self {
            Self::NotObserved => HelperExitStatus::NotObserved,
            Self::OpenFailed => HelperExitStatus::Unknown,
            Self::Open(handle) => classify_windows_wait(wait_zero(handle)),
        }
    }
}

#[cfg(windows)]
struct WindowsSyncHandle(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl WindowsSyncHandle {
    fn open(pid: u32) -> Option<Self> {
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

        // SAFETY: Opening with SYNCHRONIZE only grants wait rights on the observed process.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        (!handle.is_null()).then_some(Self(handle))
    }

    fn wait_zero(&self) -> u32 {
        use windows_sys::Win32::System::Threading::WaitForSingleObject;

        // SAFETY: `self.0` is a valid SYNCHRONIZE handle owned by `self`.
        unsafe { WaitForSingleObject(self.0, 0) }
    }
}

#[cfg(windows)]
impl Drop for WindowsSyncHandle {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;

        // SAFETY: `self.0` is uniquely owned by `self` and closed once on drop.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn self_process_times_100ns() -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    if ok == 0 {
        return None;
    }
    let kernel_ticks = (u64::from(kernel.dwHighDateTime) << 32) | u64::from(kernel.dwLowDateTime);
    let user_ticks = (u64::from(user.dwHighDateTime) << 32) | u64::from(user.dwLowDateTime);
    Some((user_ticks, kernel_ticks))
}

#[cfg(windows)]
fn self_windows_memory_bytes() -> Option<(u64, u64, u64, &'static str)> {
    use std::mem::size_of;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let process = unsafe { GetCurrentProcess() };
    let mut ex2 = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    if unsafe {
        K32GetProcessMemoryInfo(
            process,
            (&mut ex2 as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>(),
            ex2.cb,
        )
    } != 0
    {
        let (private_bytes, metric) = if ex2.PrivateWorkingSetSize > 0 {
            (ex2.PrivateWorkingSetSize as u64, "private_working_set")
        } else {
            (ex2.PrivateUsage as u64, "private_commit")
        };
        return Some((
            ex2.WorkingSetSize as u64,
            private_bytes,
            ex2.PeakWorkingSetSize as u64,
            metric,
        ));
    }

    let mut ex = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    if unsafe {
        K32GetProcessMemoryInfo(
            process,
            (&mut ex as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
            ex.cb,
        )
    } != 0
    {
        return Some((
            ex.WorkingSetSize as u64,
            ex.PrivateUsage as u64,
            ex.PeakWorkingSetSize as u64,
            "private_commit",
        ));
    }

    None
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut idle_secs: u64 = 10;
    let mut unload_secs: u32 = 2;
    let mut wav_path: Option<PathBuf> = None;
    let mut models_dir: Option<PathBuf> = None;
    let mut mode_id: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--wav" => {
                i += 1;
                wav_path = args.get(i).map(PathBuf::from);
            }
            "--models-dir" => {
                i += 1;
                models_dir = args.get(i).map(PathBuf::from);
            }
            "--mode" => {
                i += 1;
                mode_id = args.get(i).cloned();
            }
            "--unload-secs" => {
                i += 1;
                unload_secs = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(2);
            }
            "--idle-secs" => {
                i += 1;
                idle_secs = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(10);
            }
            positional => {
                if let Ok(parsed) = positional.parse::<u64>() {
                    idle_secs = parsed;
                }
            }
        }
        i += 1;
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let probe_home = prepare_probe_home(
        env::var_os("INFLECT_HOME"),
        &env::temp_dir(),
        std::process::id(),
        nanos,
    )
    .expect("prepare INFLECT_HOME");

    let mut paths = DataPaths::from_root(probe_home.path());
    if let Some(dir) = models_dir.or_else(|| env::var_os("INFLECT_MODELS_DIR").map(PathBuf::from)) {
        paths = paths.with_models_dir(dir);
    }

    let mut adapters = EngineAdapters::default_for_paths(&paths);
    if let Some(wav) = wav_path.as_ref() {
        adapters = adapters.with_audio_wav(wav);
    }
    adapters.hotkey = Box::new(IdleHotkeyListener);
    let engine = Engine::with_adapters(paths, adapters).expect("start engine");
    engine.start().expect("start hotkey");

    if wav_path.is_some() {
        let mut settings = engine.settings();
        settings.warm = WarmPolicy {
            unload_after_idle_secs: Some(unload_secs),
            preroll_ms: settings.warm.preroll_ms,
        };
        settings.paste = PasteBehavior {
            paste_at_cursor: false,
            restore_clipboard: false,
        };
        if let Some(mode) = mode_id {
            settings.mode = ModeId::new(mode);
        }
        engine.update_settings(settings).expect("update settings");

        let obs = DoneObserver::new();
        engine.set_observer(Some(obs.clone()));
        engine
            .begin_dictation(RecordingTrigger::Hold)
            .expect("begin dictation");
        let text = obs
            .wait(Duration::from_secs(60))
            .expect("dictation finished before timeout");
        engine.set_observer(None);

        let seen_helper_pids = engine.helper_pids();
        #[cfg(windows)]
        let stt_watch =
            TrackedProcess::observe(seen_helper_pids.stt_worker, WindowsSyncHandle::open);
        #[cfg(windows)]
        let llm_watch =
            TrackedProcess::observe(seen_helper_pids.llm_worker, WindowsSyncHandle::open);
        println!(
            "post_dictation text={text:?} loaded={} helper_pids={seen_helper_pids:?}",
            engine.is_model_loaded()
        );

        let wait_for_unload = Duration::from_secs(u64::from(unload_secs) + 2);
        let unload_deadline = Instant::now() + wait_for_unload;
        while (engine.is_model_loaded() || engine.helper_pids() != HelperPids::default())
            && Instant::now() < unload_deadline
        {
            thread::sleep(Duration::from_millis(50));
        }

        let after_unload_pids = engine.helper_pids();
        #[cfg(windows)]
        let (stt_status, llm_status) = (
            stt_watch.poll_exit(WindowsSyncHandle::wait_zero),
            llm_watch.poll_exit(WindowsSyncHandle::wait_zero),
        );
        #[cfg(unix)]
        let (stt_status, llm_status) = (
            check_unix_helper_exit(seen_helper_pids.stt_worker),
            check_unix_helper_exit(seen_helper_pids.llm_worker),
        );
        #[cfg(not(any(unix, windows)))]
        let (stt_status, llm_status) = {
            let _ = seen_helper_pids;
            (HelperExitStatus::Unknown, HelperExitStatus::Unknown)
        };
        println!(
            "after_unload loaded={} helper_pids={after_unload_pids:?} old_stt_status={} old_llm_status={}",
            engine.is_model_loaded(),
            stt_status.as_str(),
            llm_status.as_str(),
        );
        assert!(
            !engine.is_model_loaded() && after_unload_pids == HelperPids::default(),
            "expected all models and helpers unloaded after idle period"
        );
        #[cfg(any(unix, windows))]
        assert!(
            stt_status.is_confirmed_gone() && llm_status.is_confirmed_gone(),
            "expected helper processes {seen_helper_pids:?} to have exited (stt={}, llm={})",
            stt_status.as_str(),
            llm_status.as_str(),
        );
    }

    let status = engine.status();
    println!(
        "pid={} status={status:?} idle_window_secs={idle_secs}",
        std::process::id()
    );

    thread::sleep(Duration::from_millis(200));

    #[cfg(unix)]
    let before = self_rusage();
    #[cfg(windows)]
    let before = self_process_times_100ns();
    let started = Instant::now();
    thread::sleep(Duration::from_secs(idle_secs));
    let elapsed = started.elapsed();
    #[cfg(unix)]
    let after = self_rusage();
    #[cfg(windows)]
    let after = self_process_times_100ns();

    #[cfg(unix)]
    {
        let user_us = timeval_us(after.ru_utime) - timeval_us(before.ru_utime);
        let sys_us = timeval_us(after.ru_stime) - timeval_us(before.ru_stime);
        let nvcsw = after.ru_nvcsw - before.ru_nvcsw;
        let nivcsw = after.ru_nivcsw - before.ru_nivcsw;
        println!(
            "rusage_delta elapsed_ms={} user_us={user_us} sys_us={sys_us} voluntary_ctx_switches={nvcsw} involuntary_ctx_switches={nivcsw} maxrss_bytes={}",
            elapsed.as_millis(),
            after.ru_maxrss
        );
    }
    #[cfg(windows)]
    {
        if let (Some((b_user, b_kernel)), Some((a_user, a_kernel))) = (before, after) {
            let user_us = a_user.saturating_sub(b_user) / 10;
            let sys_us = a_kernel.saturating_sub(b_kernel) / 10;
            println!(
                "rusage_delta elapsed_ms={} user_us={user_us} sys_us={sys_us}",
                elapsed.as_millis()
            );
        } else {
            println!("idle_window elapsed_ms={}", elapsed.as_millis());
        }
    }
    #[cfg(not(any(unix, windows)))]
    println!("idle_window elapsed_ms={}", elapsed.as_millis());

    #[cfg(target_os = "macos")]
    if let Some((rss, phys, peak_phys)) = self_footprint_bytes() {
        const MB: f64 = 1024.0 * 1024.0;
        println!(
            "idle_memory rss_bytes={rss} rss_mb={:.2} phys_footprint_bytes={phys} phys_footprint_mb={:.2} peak_phys_footprint_mb={:.2}",
            rss as f64 / MB,
            phys as f64 / MB,
            peak_phys as f64 / MB,
        );
    }

    #[cfg(windows)]
    if let Some((working_set, private_bytes, peak_working_set, metric)) =
        self_windows_memory_bytes()
    {
        const MB: f64 = 1024.0 * 1024.0;
        println!(
            "idle_memory working_set_bytes={working_set} working_set_mb={:.2} private_bytes={private_bytes} private_mb={:.2} private_metric={metric} peak_working_set_mb={:.2}",
            working_set as f64 / MB,
            private_bytes as f64 / MB,
            peak_working_set as f64 / MB,
        );
    }

    engine.shutdown().expect("shutdown engine");
    drop(probe_home);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. Caller-supplied INFLECT_HOME (pre-existing or newly created) is deleted on exit.
    // 2. Probe-created temp directory leaks on exit or collides with an existing folder.
    // 3. Blank INFLECT_HOME is treated as caller-supplied instead of allocating a temp folder.
    // 4. Windows process tracking reports "exited" when OpenProcess fails or WaitForSingleObject
    //    returns WAIT_TIMEOUT / WAIT_FAILED / unexpected codes instead of only WAIT_OBJECT_0.
    // 5. Unix kill(pid, 0) mistakes non-ESRCH errors for proof of exit.

    #[test]
    fn probe_home_deletes_only_directories_created_by_the_probe() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let sandbox = env::temp_dir().join(format!(
            "inflect-idle-probe-unit-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&sandbox).expect("sandbox");

        // 1. Pre-existing caller-supplied INFLECT_HOME with user files is never deleted.
        let caller_dir = sandbox.join("caller-home");
        fs::create_dir_all(&caller_dir).expect("caller dir");
        let sentinel = caller_dir.join("settings.json");
        fs::write(&sentinel, b"{\"keep\":true}").expect("sentinel");
        {
            let home = prepare_probe_home(
                Some(caller_dir.as_os_str().to_os_string()),
                &sandbox,
                1234,
                99,
            )
            .expect("caller home");
            assert_eq!(home.path(), caller_dir.as_path());
            assert!(!home.owned_by_probe);
        }
        assert!(
            sentinel.is_file(),
            "caller-supplied INFLECT_HOME must never be deleted"
        );

        // 2. Nonexistent caller-supplied INFLECT_HOME is created for use and still never deleted.
        let caller_new = sandbox.join("caller-new");
        {
            let home = prepare_probe_home(
                Some(caller_new.as_os_str().to_os_string()),
                &sandbox,
                1234,
                100,
            )
            .expect("caller new home");
            assert_eq!(home.path(), caller_new.as_path());
            assert!(!home.owned_by_probe);
            assert!(caller_new.is_dir());
        }
        assert!(
            caller_new.is_dir(),
            "caller-supplied INFLECT_HOME must stay after drop"
        );

        // 3. Unset or blank INFLECT_HOME creates a unique temp folder and removes it on drop.
        let pre_existing_collision = sandbox.join("inflect-idle-probe-1234-101");
        fs::create_dir_all(&pre_existing_collision).expect("collision");
        let created_path;
        {
            let home =
                prepare_probe_home(Some(OsString::from("   ")), &sandbox, 1234, 101).expect("temp");
            assert!(home.owned_by_probe);
            assert_ne!(home.path(), pre_existing_collision.as_path());
            assert!(home.path().is_dir());
            created_path = home.path().to_path_buf();
        }
        assert!(
            !created_path.exists(),
            "probe-created temp dir must be cleaned up on drop"
        );
        assert!(
            pre_existing_collision.is_dir(),
            "pre-existing colliding dir must stay untouched"
        );

        let _ = fs::remove_dir_all(&sandbox);
    }

    #[test]
    fn windows_helper_tracker_reports_exited_only_on_wait_object_0_and_unknown_on_failure() {
        let none_watch: TrackedProcess<u64> = TrackedProcess::observe(None, |_| Some(1));
        assert_eq!(
            none_watch.poll_exit(|_| WIN32_WAIT_TIMEOUT),
            HelperExitStatus::NotObserved
        );
        assert!(HelperExitStatus::NotObserved.is_confirmed_gone());

        let failed_open: TrackedProcess<u64> = TrackedProcess::observe(Some(42), |_| None);
        let status = failed_open.poll_exit(|_| WIN32_WAIT_OBJECT_0);
        assert_eq!(status, HelperExitStatus::Unknown);
        assert_eq!(status.as_str(), "unknown");
        assert!(!status.is_confirmed_gone());

        let watched: TrackedProcess<u64> = TrackedProcess::observe(Some(42), |pid| {
            assert_eq!(pid, 42);
            Some(999)
        });
        assert_eq!(
            watched.poll_exit(|&h| {
                assert_eq!(h, 999);
                WIN32_WAIT_OBJECT_0
            }),
            HelperExitStatus::Exited
        );
        assert!(HelperExitStatus::Exited.is_confirmed_gone());

        assert_eq!(
            watched.poll_exit(|_| WIN32_WAIT_TIMEOUT),
            HelperExitStatus::StillRunning
        );
        assert!(!HelperExitStatus::StillRunning.is_confirmed_gone());

        assert_eq!(
            watched.poll_exit(|_| u32::MAX), // WAIT_FAILED
            HelperExitStatus::Unknown
        );
        assert_eq!(
            watched.poll_exit(|_| 0x0000_0080), // WAIT_ABANDONED
            HelperExitStatus::Unknown
        );
        assert!(!HelperExitStatus::Unknown.is_confirmed_gone());
    }

    #[cfg(unix)]
    #[test]
    fn unix_kill_classifier_requires_esrch_for_exited_and_reports_other_errors_as_unknown() {
        assert_eq!(classify_unix_kill(0, None), HelperExitStatus::StillRunning);
        assert_eq!(
            classify_unix_kill(-1, Some(libc::EPERM)),
            HelperExitStatus::StillRunning
        );
        assert_eq!(
            classify_unix_kill(-1, Some(libc::ESRCH)),
            HelperExitStatus::Exited
        );
        assert_eq!(
            classify_unix_kill(-1, Some(libc::EINVAL)),
            HelperExitStatus::Unknown
        );
        assert_eq!(classify_unix_kill(-1, None), HelperExitStatus::Unknown);
    }
}
