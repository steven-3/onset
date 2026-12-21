#[cfg(windows)]
use std::io::Write as _;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::process::{Child, Command};
#[cfg(windows)]
use std::ptr;
use std::sync::Mutex;
#[cfg(windows)]
use std::sync::Once;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::Diagnostics::Debug::{
    GetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
};
#[cfg(windows)]
use windows_sys::Win32::System::IO::CancelIoEx;
#[cfg(windows)]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, OpenProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE, PROCESS_TERMINATE,
    ProcessPowerThrottling, SetProcessInformation, TerminateProcess,
};

/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION`.
pub(crate) const KILL_ON_CLOSE_LIMIT_FLAGS: u32 = 0x0000_2000 | 0x0000_0400;

/// `SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX`.
pub(crate) const SUPPRESSED_ERROR_MODE_FLAGS: u32 = 0x0001 | 0x0002;

#[cfg(windows)]
const _: () = assert!(
    KILL_ON_CLOSE_LIMIT_FLAGS
        == JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
);

#[cfg(windows)]
const _: () =
    assert!(SUPPRESSED_ERROR_MODE_FLAGS == SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);

pub(crate) const fn merge_error_mode(current: u32) -> u32 {
    current | SUPPRESSED_ERROR_MODE_FLAGS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobOp {
    Create,
    Configure,
    Assign,
}

impl JobOp {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Configure => "configure",
            Self::Assign => "assign",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct JobFailure {
    pub(crate) op: JobOp,
    pub(crate) win32_error: u32,
}

pub(crate) fn format_job_failure(helper: &str, pid: u32, failure: JobFailure) -> String {
    format!(
        "event=windows.job_failed helper={helper} op={} pid={pid} win32_error={}",
        failure.op.as_str(),
        failure.win32_error
    )
}

struct JobSlot<H: Copy> {
    handle: Mutex<Option<H>>,
}

impl<H: Copy> JobSlot<H> {
    const fn new() -> Self {
        Self {
            handle: Mutex::new(None),
        }
    }

    fn get_or_create(
        &self,
        create: impl FnOnce() -> Result<H, JobFailure>,
    ) -> Result<H, JobFailure> {
        let mut guard = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(handle) = *guard {
            return Ok(handle);
        }
        let handle = create()?;
        *guard = Some(handle);
        Ok(handle)
    }
}

fn create_and_configure_job<H: Copy>(
    create: impl FnOnce() -> Result<H, u32>,
    configure: impl FnOnce(H) -> Result<(), u32>,
    close: impl FnOnce(H),
) -> Result<H, JobFailure> {
    let job = create().map_err(|win32_error| JobFailure {
        op: JobOp::Create,
        win32_error,
    })?;
    if let Err(win32_error) = configure(job) {
        close(job);
        return Err(JobFailure {
            op: JobOp::Configure,
            win32_error,
        });
    }
    Ok(job)
}

fn assign_process_with_slot<H: Copy>(
    slot: &JobSlot<H>,
    create_job: impl FnOnce() -> Result<H, JobFailure>,
    assign_job: impl FnOnce(H) -> Result<(), u32>,
) -> Result<(), JobFailure> {
    let job = slot.get_or_create(create_job)?;
    assign_job(job).map_err(|win32_error| JobFailure {
        op: JobOp::Assign,
        win32_error,
    })
}

#[cfg(windows)]
#[derive(Clone, Copy)]
struct JobHandle(HANDLE);

// SAFETY: Windows job object handles are process-wide kernel handles and safe to share.
#[cfg(windows)]
unsafe impl Send for JobHandle {}
#[cfg(windows)]
unsafe impl Sync for JobHandle {}

#[cfg(windows)]
static KILL_ON_CLOSE_JOB: JobSlot<JobHandle> = JobSlot::new();

#[cfg(windows)]
fn create_kill_on_close_job() -> Result<JobHandle, JobFailure> {
    create_and_configure_job(
        || {
            // SAFETY: Null attributes and null name create an unnamed job object.
            let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
            if job.is_null() {
                // SAFETY: `GetLastError` reads the calling thread's last Win32 error code.
                return Err(unsafe { GetLastError() });
            }
            Ok(JobHandle(job))
        },
        |job| {
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = KILL_ON_CLOSE_LIMIT_FLAGS;
            let size = u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                .expect("JOBOBJECT_EXTENDED_LIMIT_INFORMATION fits in u32");
            // SAFETY: `job.0` is valid and `info` matches `JobObjectExtendedLimitInformation`.
            let ok = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    ptr::from_ref(&info).cast(),
                    size,
                )
            };
            if ok == 0 {
                // Capture `GetLastError` before `CloseHandle` can overwrite it.
                // SAFETY: `GetLastError` reads the calling thread's last Win32 error code.
                return Err(unsafe { GetLastError() });
            }
            Ok(())
        },
        |job| {
            // SAFETY: `job.0` is a valid unshared handle created above.
            unsafe {
                CloseHandle(job.0);
            }
        },
    )
}

#[cfg(windows)]
pub fn suppress_error_dialogs() {
    // SAFETY: Process-wide error mode suppresses modal DLL-not-found and crash dialogs.
    unsafe {
        let current = GetErrorMode();
        SetErrorMode(merge_error_mode(current));
    }
}

#[cfg(windows)]
pub(crate) fn ensure_parent_error_mode() {
    static ONCE: Once = Once::new();
    ONCE.call_once(suppress_error_dialogs);
}

#[cfg(windows)]
pub(crate) fn configure_command(cmd: &mut Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(windows)]
pub(crate) fn assign_to_kill_on_close_job(child: &Child) {
    let process = child.as_raw_handle();
    let result = assign_process_with_slot(&KILL_ON_CLOSE_JOB, create_kill_on_close_job, |job| {
        // SAFETY: `job.0` lives for the process lifetime and `process` is borrowed from `child`.
        let ok = unsafe { AssignProcessToJobObject(job.0, process) };
        if ok == 0 {
            // SAFETY: `GetLastError` reads the calling thread's last Win32 error code.
            return Err(unsafe { GetLastError() });
        }
        Ok(())
    });
    if let Err(failure) = result {
        let msg = format_job_failure("llm", child.id(), failure);
        let _ = writeln!(std::io::stderr(), "{msg}");
    }
}

/// Ends process `pid` at once, as SIGKILL does on Unix, and says whether Windows ended it. The
/// caller must still hold the process's `Child`: Windows does not reuse an id while a handle to
/// the process is open.
#[cfg(windows)]
pub(crate) fn terminate_process(pid: u32) -> bool {
    // SAFETY: the handle is checked before use and closed once.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if process.is_null() {
            return false;
        }
        let ended = TerminateProcess(process, 1) != 0;
        CloseHandle(process);
        ended
    }
}

/// Cancels the I/O pending on `handle`, from any thread. The cancelled call returns an error.
#[cfg(windows)]
pub(crate) fn cancel_pending_io(handle: usize) {
    // SAFETY: the caller keeps `handle` open until the cancel returns; a handle with nothing
    // pending is left as it is.
    unsafe {
        CancelIoEx(handle as HANDLE, ptr::null());
    }
}

#[cfg(windows)]
pub fn disable_power_throttling() {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    let size = u32::try_from(std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>())
        .expect("PROCESS_POWER_THROTTLING_STATE fits in u32");
    // SAFETY: `GetCurrentProcess` returns the current process pseudo-handle and `state`
    // matches `ProcessPowerThrottling`.
    unsafe {
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            ptr::from_ref(&state).cast(),
            size,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. A failed job create or configure is cached as None permanently instead of retried on next spawn.
    // 2. A configure failure leaks the created job handle instead of closing it after capturing the error.
    // 3. An assign failure drops the Win32 error code or invalidates the cached job handle.
    // 4. Subsequent spawns create duplicate jobs instead of reusing the cached handle.
    // 5. Limit flags omit KILL_ON_JOB_CLOSE or DIE_ON_UNHANDLED_EXCEPTION.
    // 6. Diagnostic line omits helper name, op, child PID, or Win32 error code.

    #[test]
    fn job_slot_retries_after_create_and_configure_failures_and_caches_success() {
        let slot: JobSlot<u64> = JobSlot::new();
        let mut closed = Vec::new();
        let mut create_calls = 0u32;

        // 1. Create failure is returned with error code and not cached.
        let err = assign_process_with_slot(
            &slot,
            || {
                create_calls += 1;
                create_and_configure_job(|| Err(5), |_| Ok(()), |h| closed.push(h))
            },
            |_| Ok(()),
        )
        .expect_err("create failure must surface");
        assert_eq!(
            err,
            JobFailure {
                op: JobOp::Create,
                win32_error: 5,
            }
        );
        assert!(closed.is_empty());
        assert_eq!(create_calls, 1);

        // 2. Configure failure closes the created handle, returns error, and is not cached.
        let err = assign_process_with_slot(
            &slot,
            || {
                create_calls += 1;
                create_and_configure_job(|| Ok(101), |_| Err(87), |h| closed.push(h))
            },
            |_| Ok(()),
        )
        .expect_err("configure failure must surface");
        assert_eq!(
            err,
            JobFailure {
                op: JobOp::Configure,
                win32_error: 87,
            }
        );
        assert_eq!(closed, vec![101]);
        assert_eq!(create_calls, 2);

        // 3. Next spawn retries, succeeds, and caches the handle; assign failure still surfaces code.
        let mut assigned_to = Vec::new();
        let err = assign_process_with_slot(
            &slot,
            || {
                create_calls += 1;
                create_and_configure_job(|| Ok(202), |_| Ok(()), |h| closed.push(h))
            },
            |h| {
                assigned_to.push(h);
                Err(5)
            },
        )
        .expect_err("assign failure must surface");
        assert_eq!(
            err,
            JobFailure {
                op: JobOp::Assign,
                win32_error: 5,
            }
        );
        assert_eq!(create_calls, 3);
        assert_eq!(assigned_to, vec![202]);

        // 4. Subsequent spawn reuses cached handle without recreating.
        assign_process_with_slot(
            &slot,
            || {
                create_calls += 1;
                create_and_configure_job(|| Ok(303), |_| Ok(()), |h| closed.push(h))
            },
            |h| {
                assigned_to.push(h);
                Ok(())
            },
        )
        .expect("subsequent assign reuses cached job");
        assert_eq!(create_calls, 3);
        assert_eq!(assigned_to, vec![202, 202]);
        assert_eq!(closed, vec![101]);
    }

    #[test]
    fn job_limit_flags_and_failure_diagnostics_include_required_details() {
        assert_eq!(KILL_ON_CLOSE_LIMIT_FLAGS & 0x0000_2000, 0x0000_2000);
        assert_eq!(KILL_ON_CLOSE_LIMIT_FLAGS & 0x0000_0400, 0x0000_0400);

        for (op, expected_op, code) in [
            (JobOp::Create, "create", 8),
            (JobOp::Configure, "configure", 87),
            (JobOp::Assign, "assign", 5),
        ] {
            let line = format_job_failure(
                "llm",
                4242,
                JobFailure {
                    op,
                    win32_error: code,
                },
            );
            assert_eq!(
                line,
                format!(
                    "event=windows.job_failed helper=llm op={expected_op} pid=4242 win32_error={code}"
                )
            );
        }
    }

    // Failure modes covered:
    // 1. merge_error_mode drops existing flags or omits SEM_FAILCRITICALERRORS / SEM_NOGPFAULTERRORBOX.
    #[test]
    fn merge_error_mode_sets_dialog_suppression_flags_and_preserves_existing_bits() {
        assert_eq!(merge_error_mode(0), 0x0003);
        assert_eq!(merge_error_mode(0x8000), 0x8003);
        assert_eq!(merge_error_mode(0x0001), 0x0003);
        assert_eq!(merge_error_mode(0x0002), 0x0003);
    }
}
